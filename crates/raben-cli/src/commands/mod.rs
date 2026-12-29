//! Implementations of all 13 Phase 1 `raben` CLI command groups.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use raben_core::changeset::{
    ChangeSetManager, accept_with_journal, acquire_workspace_lock, build_diff_view,
    rebase_changeset, split_changeset,
};
use raben_core::compat_io::{csv_to_xlsx, xlsx_to_csv_with_formulas};
use raben_core::deck_html::html_inspect_dom;
use raben_core::doc_md::{
    MdPatchMode, MdPatchRequest, md_apply_patch, md_get_outline, md_read_section,
};
use raben_core::error::{ErrorCode, RabenError};
use raben_core::formula::cascade::fs_index::recalc_csv_cascade;
use raben_core::pipeline::{
    DeliveryHtmlOptions, TypstExportOptions, build_delivery_html, check_workspace,
    csv_to_typst_pdf, deck_html_to_pdf_sandboxed, md_to_typst_pdf,
};
use raben_core::sheet_csv::{AnalysisEngine, PolarsAnalysisEngine, ScalarParam};
use raben_core::snapshot::SnapshotStore;
use raben_core::tools::ToolRegistry;
use raben_core::workspace::config::WritePolicy;
use raben_core::workspace::trust::TrustStore;
use raben_core::workspace::{OpenMode, Workspace};
use raben_ipc::{IpcEvent, try_notify_workspace, try_notify_workspace_in_dir};
use raben_mcp::McpServer;
use raben_mcp::transport_http::{HttpBindConfig, run_http};
use raben_mcp::transport_stdio::run_stdio_loop;
use serde_json::json;

fn load_trust_store() -> TrustStore {
    if let Ok(custom) = std::env::var("RABEN_TRUST_STORE") {
        let p = PathBuf::from(custom);
        return TrustStore::load(&p).unwrap_or_else(|_| TrustStore::empty(p));
    }
    TrustStore::load_default()
}

fn open_ws_cli(root: &Path) -> Result<Workspace, RabenError> {
    let trust = load_trust_store();
    let (ws, _) = Workspace::open_with_trust_store(root, OpenMode::Cli, &trust, &[])?;
    Ok(ws)
}

fn print_json(val: &impl serde::Serialize) {
    println!(
        "{}",
        serde_json::to_string_pretty(val).expect("JSON serialization")
    );
}

fn notify_workspace_with_env(ws_root: &Path, event: &IpcEvent) -> bool {
    if let Some(custom_dir) = std::env::var_os("RABEN_IPC_RUNTIME_DIR") {
        return try_notify_workspace_in_dir(ws_root, Path::new(&custom_dir), event);
    }
    try_notify_workspace(ws_root, event)
}

pub fn run_open(target: &Path) -> Result<(), RabenError> {
    let canonical = std::fs::canonicalize(target).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("cannot open {}: {e}", target.display()),
        )
    })?;
    let (ws_root, focus_path) = if canonical.is_dir() {
        (canonical, String::new())
    } else {
        let mut cursor = canonical.parent();
        let mut found_ws = None;
        while let Some(dir) = cursor {
            if dir.join(".raben").is_dir() {
                found_ws = Some(dir.to_path_buf());
                break;
            }
            cursor = dir.parent();
        }
        let ws = found_ws.unwrap_or_else(|| {
            canonical
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| canonical.clone())
        });
        let rel = canonical
            .strip_prefix(&ws)
            .ok()
            .map(|p| {
                p.components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_default();
        (ws, rel)
    };
    let notified = notify_workspace_with_env(
        &ws_root,
        &IpcEvent::WorkspaceFocusFile {
            path: focus_path.clone(),
        },
    );
    print_json(&json!({
        "ok": true,
        "workspace": ws_root,
        "focus_path": focus_path,
        "notified_live_desktop": notified,
    }));
    Ok(())
}

pub fn run_schema(filter: Option<&str>) {
    let reg = ToolRegistry::builtin();
    print_json(&reg.export_cli_schema(filter));
}

pub fn run_init(workspace: &Path, agent_skill: bool) -> Result<(), RabenError> {
    let canonical = Workspace::init(workspace)?;
    let mcp_json_written = if agent_skill {
        let mcp_path = canonical.join(".mcp.json");
        let payload = json!({
            "mcpServers": {
                "rabenfolio": {
                    "command": "raben",
                    "args": ["mcp", "--workspace", ".", "--write-mode", "review"]
                }
            }
        });
        std::fs::write(
            &mcp_path,
            format!("{}\n", serde_json::to_string_pretty(&payload).unwrap()),
        )
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write .mcp.json: {e}"),
            )
        })?;
        true
    } else {
        false
    };
    print_json(&json!({
        "ok": true,
        "workspace": canonical,
        "agent_skill": mcp_json_written,
    }));
    Ok(())
}

pub fn run_trust_add(dir: &Path, allow_mounts: &[String]) -> Result<(), RabenError> {
    let mut store = load_trust_store();
    let entry = store.add(dir, true)?;
    for spec in allow_mounts {
        if let Some((alias, path)) = spec.split_once('=') {
            store.allow_mount(dir, alias.trim(), Path::new(path.trim()))?;
        }
    }
    print_json(&json!({
        "ok": true,
        "trust_store": store.path(),
        "entry": entry,
    }));
    Ok(())
}

pub fn run_trust_list() -> Result<(), RabenError> {
    let store = load_trust_store();
    print_json(&json!({
        "ok": true,
        "trust_store": store.path(),
        "workspaces": store.list(),
    }));
    Ok(())
}

pub fn run_trust_remove(dir: &Path) -> Result<(), RabenError> {
    let mut store = load_trust_store();
    let removed = store.remove(dir)?;
    print_json(&json!({ "ok": true, "removed": removed }));
    Ok(())
}

pub fn run_md_outline(workspace: &Path, path: &str) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let resolved = ws.resolve_read(path)?;
    let text = std::fs::read_to_string(resolved.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {path}: {e}"),
        )
    })?;
    print_json(&md_get_outline(&text));
    Ok(())
}

pub fn run_md_read(
    workspace: &Path,
    path: &str,
    section: &str,
    offset: usize,
    max_bytes: usize,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let resolved = ws.resolve_read(path)?;
    let text = std::fs::read_to_string(resolved.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {path}: {e}"),
        )
    })?;
    print_json(&md_read_section(&text, section, offset, max_bytes)?);
    Ok(())
}

pub fn run_md_patch(
    workspace: &Path,
    path: &str,
    section: &str,
    mode: &str,
    content: Option<String>,
    expected_section_sha: Option<String>,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let target = ws.resolve_write(path)?;
    let mode = match mode {
        "replace" => MdPatchMode::Replace,
        "insert_before" => MdPatchMode::InsertBefore,
        "insert_after" => MdPatchMode::InsertAfter,
        "delete" => MdPatchMode::Delete,
        other => {
            return Err(RabenError::new(
                ErrorCode::ERR_SECTION_NOT_FOUND,
                format!("invalid patch mode: {other}"),
            ));
        }
    };
    let orig = std::fs::read_to_string(&target).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {path}: {e}"),
        )
    })?;
    let res = md_apply_patch(
        &orig,
        &MdPatchRequest {
            section_id: section.to_string(),
            mode,
            content,
            expected_section_sha,
        },
    )?;
    std::fs::write(&target, &res.updated_content).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("failed to write {path}: {e}"),
        )
    })?;
    print_json(&json!({
        "ok": true,
        "path": path,
        "outline_delta": res.outline_delta,
        "added_lines": res.added_lines,
        "removed_lines": res.removed_lines,
    }));
    Ok(())
}

pub fn run_csv_profile(workspace: &Path, path: &str, sample_rows: usize) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let resolved = ws.resolve_read(path)?;
    let profile = PolarsAnalysisEngine.profile(
        resolved.as_path(),
        &ws.config().locale,
        sample_rows,
        &ws.config().privacy,
    )?;
    print_json(&profile);
    Ok(())
}

pub fn run_csv_query(
    workspace: &Path,
    path: &str,
    sql: &str,
    limit: usize,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let resolved = ws.resolve_read(path)?;
    let res = PolarsAnalysisEngine.query_sql(
        resolved.as_path(),
        &BTreeMap::new(),
        sql,
        &BTreeMap::new(),
        limit,
        ws.config().pipeline.sql_timeout_ms,
    )?;
    print_json(&res);
    Ok(())
}

fn parse_cli_params(raw_params: &[String]) -> BTreeMap<String, ScalarParam> {
    let mut map = BTreeMap::new();
    for entry in raw_params {
        if let Some((k, v)) = entry.split_once('=') {
            let val = if let Ok(i) = v.parse::<i64>() {
                ScalarParam::Int(i)
            } else if let Ok(f) = v.parse::<f64>() {
                ScalarParam::Float(f)
            } else if v.eq_ignore_ascii_case("true") {
                ScalarParam::Bool(true)
            } else if v.eq_ignore_ascii_case("false") {
                ScalarParam::Bool(false)
            } else {
                ScalarParam::String(v.to_string())
            };
            map.insert(k.trim().to_string(), val);
        }
    }
    map
}

pub fn run_csv_recalc(workspace: &Path, path: &str, volatile: bool) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let _ = ws.resolve_write(path)?;
    let updated = recalc_csv_cascade(ws.root(), path, volatile)?;
    print_json(&json!({
        "ok": true,
        "updated": updated,
        "volatile": volatile,
    }));
    Ok(())
}

pub fn run_check(workspace: &Path, strict: bool, _json: bool) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let report = check_workspace(&ws)?;
    print_json(&json!({
        "ok": report.is_clean(),
        "report": report,
    }));
    if strict && !report.is_clean() {
        return Err(RabenError::new(
            ErrorCode::ERR_CHANGESET_DEPENDENT_STALE,
            format!("workspace check found {} issue(s)", report.issues.len()),
        )
        .with_detail("issues", report.issues.len()));
    }
    Ok(())
}

pub fn run_convert(
    input: &Path,
    output: &Path,
    workspace: Option<&Path>,
    sheet: Option<&str>,
    bom: bool,
) -> Result<(), RabenError> {
    let resolved_in = match workspace {
        Some(ws) if input.is_relative() => ws.join(input),
        _ => input.to_path_buf(),
    };
    let resolved_out = match workspace {
        Some(ws) if output.is_relative() => ws.join(output),
        _ => output.to_path_buf(),
    };
    if let Some(parent) = resolved_out.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let in_lower = resolved_in.to_string_lossy().to_ascii_lowercase();
    let out_lower = resolved_out.to_string_lossy().to_ascii_lowercase();
    if in_lower.ends_with(".xlsx") && out_lower.ends_with(".csv") {
        let res = xlsx_to_csv_with_formulas(&resolved_in, &resolved_out, sheet, bom, workspace)?;
        print_json(&res);
        Ok(())
    } else if (in_lower.ends_with(".csv") || in_lower.ends_with(".workbook.json"))
        && out_lower.ends_with(".xlsx")
    {
        let res = csv_to_xlsx(&resolved_in, &resolved_out, workspace)?;
        print_json(&res);
        Ok(())
    } else if in_lower.ends_with(".docx") && out_lower.ends_with(".md") {
        let res = raben_core::compat_io::docx_to_markdown(&resolved_in, &resolved_out)?;
        print_json(&res);
        Ok(())
    } else if in_lower.ends_with(".md") && out_lower.ends_with(".docx") {
        let res = raben_core::compat_io::markdown_to_docx(&resolved_in, &resolved_out)?;
        print_json(&res);
        Ok(())
    } else {
        Err(RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            "convert supports .xlsx <-> .csv (.workbook.json -> .xlsx) and .docx <-> .md",
        ))
    }
}

pub fn run_html_tree(
    workspace: &Path,
    path: &str,
    selector: Option<&str>,
    max_depth: usize,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let resolved = ws.resolve_read(path)?;
    let html = std::fs::read_to_string(resolved.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {path}: {e}"),
        )
    })?;
    print_json(&html_inspect_dom(&html, selector, max_depth));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn run_deck_build(
    workspace: &Path,
    input: &str,
    output: &str,
    theme: &str,
    format: &str,
    raw_params: &[String],
    reproducible: bool,
    strict: bool,
    slides: bool,
) -> Result<(), RabenError> {
    if format == "pdf" {
        return run_deck_export_pdf(
            workspace,
            input,
            output,
            raw_params,
            reproducible,
            strict,
            false,
            None,
        );
    }
    let ws = open_ws_cli(workspace)?;
    let in_res = ws.resolve_read(input)?;
    let out_abs = ws.resolve_write(output)?;
    let md = std::fs::read_to_string(in_res.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {input}: {e}"),
        )
    })?;
    let res = build_delivery_html(
        &ws,
        &md,
        &DeliveryHtmlOptions {
            theme_id: theme.to_string(),
            params: parse_cli_params(raw_params),
            reproducible,
            strict,
            slides_mode: if slides { Some(true) } else { None },
        },
    )?;
    if let Some(parent) = out_abs.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&out_abs, &res.html).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("failed to write {output}: {e}"),
        )
    })?;
    print_json(&json!({
        "ok": true,
        "output": output,
        "bytes": res.html.len(),
        "csp_nonce": res.csp_nonce,
        "reproducible": res.reproducible,
        "citations": res.citations.len(),
        "warnings": res.warnings,
    }));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn run_deck_export_pdf(
    workspace: &Path,
    input: &str,
    output: &str,
    raw_params: &[String],
    reproducible: bool,
    strict: bool,
    allow_scripts: bool,
    browser_path: Option<&Path>,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let out_abs = ws.resolve_write(output)?;
    let lower = input.to_ascii_lowercase();
    if lower.ends_with(".html") {
        let (warnings, written) =
            deck_html_to_pdf_sandboxed(&ws, input, &out_abs, browser_path, allow_scripts)?;
        print_json(&json!({
            "ok": true,
            "output": written,
            "warnings": warnings,
        }));
        return Ok(());
    }
    let opts = TypstExportOptions {
        strict,
        reproducible,
        params: parse_cli_params(raw_params),
        ..Default::default()
    };
    let pdf = if lower.ends_with(".csv") {
        csv_to_typst_pdf(&ws, input, &opts)?
    } else {
        let in_res = ws.resolve_read(input)?;
        let md = std::fs::read_to_string(in_res.as_path()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read {input}: {e}"),
            )
        })?;
        md_to_typst_pdf(&ws, &md, &opts)?
    };
    if let Some(parent) = out_abs.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&out_abs, &pdf.pdf_bytes).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("failed to write {output}: {e}"),
        )
    })?;
    print_json(&json!({
        "ok": true,
        "output": output,
        "page_count": pdf.page_count,
        "bytes": pdf.pdf_bytes.len(),
        "citations": pdf.citations.len(),
        "warnings": pdf.warnings,
    }));
    Ok(())
}

pub fn run_changeset_list(workspace: &Path) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let mgr = ChangeSetManager::open(ws.root());
    print_json(&json!({ "ok": true, "pending": mgr.list_pending() }));
    Ok(())
}

pub fn run_changeset_show(workspace: &Path, id: &str) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let mgr = ChangeSetManager::open(ws.root());
    let cs = mgr.get_status(id)?;
    let diff = build_diff_view(&ws, &cs);
    print_json(&json!({ "ok": true, "changeset": cs, "diff": diff }));
    Ok(())
}

pub fn run_changeset_accept(workspace: &Path, id: &str) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let mgr = ChangeSetManager::open(ws.root());
    let (cs, warnings) = accept_with_journal(&mgr, &ws, id, None)?;
    let _ = try_notify_workspace(
        ws.root(),
        &IpcEvent::ChangesetResolved {
            changeset_id: cs.id.clone(),
            status: "accepted".to_string(),
            rev: cs.rev,
            resolved_by: "cli".to_string(),
        },
    );
    print_json(&json!({ "ok": true, "changeset": cs, "warnings": warnings }));
    Ok(())
}

pub fn run_changeset_reject(workspace: &Path, id: &str) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let mgr = ChangeSetManager::open(ws.root());
    let cs = mgr.reject(id)?;
    let _ = try_notify_workspace(
        ws.root(),
        &IpcEvent::ChangesetResolved {
            changeset_id: cs.id.clone(),
            status: "rejected".to_string(),
            rev: cs.rev,
            resolved_by: "cli".to_string(),
        },
    );
    print_json(&json!({ "ok": true, "changeset": cs }));
    Ok(())
}

pub fn run_changeset_rebase(workspace: &Path, id: &str) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let mgr = ChangeSetManager::open(ws.root());
    let cs = rebase_changeset(&mgr, &ws, id)?;
    print_json(&json!({ "ok": true, "changeset": cs }));
    Ok(())
}

pub fn run_changeset_split(
    workspace: &Path,
    id: &str,
    exclude: &[String],
    strict: bool,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let mgr = ChangeSetManager::open(ws.root());
    let refs: Vec<&str> = exclude.iter().map(String::as_str).collect();
    let (parent, child, warnings) = split_changeset(&mgr, id, &refs, strict)?;
    print_json(&json!({
        "ok": true,
        "parent": parent,
        "child": child,
        "warnings": warnings,
    }));
    Ok(())
}

pub fn run_snapshot_list(
    workspace: &Path,
    path: Option<&str>,
    limit: usize,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let store = SnapshotStore::open(ws.root());
    print_json(&json!({ "ok": true, "snapshots": store.list(path, limit) }));
    Ok(())
}

pub fn run_snapshot_restore(
    workspace: &Path,
    snapshot_id: &str,
    cascade_recalc: bool,
) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let _lock = acquire_workspace_lock(ws.root(), ws.config().locking.maintenance_lock_timeout_ms)?;
    let store = SnapshotStore::open(ws.root());
    let restored = store.restore(&ws, snapshot_id)?;

    let mut notified = false;
    if let Ok(bytes) = std::fs::read(ws.root().join(&restored.path)) {
        let sha256 = raben_core::snapshot::blake3_hex(&bytes);
        notified = notify_workspace_with_env(
            ws.root(),
            &IpcEvent::FileExternalChanged {
                path: restored.path.clone(),
                sha256,
            },
        );
    }

    let cascaded = if cascade_recalc && restored.path.ends_with(".csv") {
        let updated = recalc_csv_cascade(ws.root(), &restored.path, false)?;
        for dep_rel in &updated {
            if let Ok(bytes) = std::fs::read(ws.root().join(dep_rel)) {
                let sha256 = raben_core::snapshot::blake3_hex(&bytes);
                let _ = notify_workspace_with_env(
                    ws.root(),
                    &IpcEvent::FileExternalChanged {
                        path: dep_rel.clone(),
                        sha256,
                    },
                );
            }
        }
        updated
    } else {
        Vec::new()
    };

    print_json(&json!({
        "ok": true,
        "restored": restored,
        "cascaded": cascaded,
        "notified_live_desktop": notified,
    }));
    Ok(())
}

pub fn run_meta_export(workspace: &Path, portable_rel: &str) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let src_meta = ws
        .root()
        .join(".raben/meta/sheets")
        .join(format!("{portable_rel}.meta.json"));
    let raw = std::fs::read_to_string(&src_meta).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("sidecar not found for {portable_rel}: {e}"),
        )
    })?;
    let dest = ws.root().join(format!("{portable_rel}.raben.json"));
    std::fs::write(&dest, raw).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("failed to export portable sidecar: {e}"),
        )
    })?;
    print_json(&json!({ "ok": true, "exported": dest }));
    Ok(())
}

pub fn run_meta_relink(workspace: &Path, dry_run: bool) -> Result<(), RabenError> {
    let ws = open_ws_cli(workspace)?;
    let meta_sheets = ws.root().join(".raben/meta/sheets");
    let mut orphans = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&meta_sheets) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(rel) = name.strip_suffix(".meta.json")
                && !ws.root().join(rel).exists()
            {
                orphans.push(rel.to_string());
            }
        }
    }
    print_json(&json!({
        "ok": true,
        "dry_run": dry_run,
        "orphan_sidecars": orphans,
        "retention_days": 30,
    }));
    Ok(())
}

pub fn run_mcp(workspace: &Path, write_mode: &str, http: Option<&str>) -> Result<(), RabenError> {
    let mode = match write_mode {
        "review" => WritePolicy::Review,
        "auto" => WritePolicy::Auto,
        "readonly" => WritePolicy::Readonly,
        other => {
            return Err(RabenError::new(
                ErrorCode::ERR_WRITE_MODE_READONLY,
                format!("invalid --write-mode: {other}"),
            ));
        }
    };
    let trust = load_trust_store();
    let (ws, warnings) = Workspace::open_with_trust_store(
        workspace,
        OpenMode::Mcp {
            cli_write_mode: Some(mode),
        },
        &trust,
        &[],
    )?;
    let mut server = McpServer::new(ws, warnings);

    if let Some(addr) = http {
        let (host, port_str) = addr.rsplit_once(':').ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN,
                "expected --http <loopback-host>:<port>",
            )
        })?;
        let port: u16 = port_str.parse().map_err(|_| {
            RabenError::new(ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN, "invalid HTTP port")
        })?;
        let cfg = HttpBindConfig {
            host: host.to_string(),
            port,
            bearer_token: std::env::var("RABEN_HTTP_TOKEN").unwrap_or_else(|_| "dev-token".into()),
            allowed_origins: Vec::new(),
        };
        return run_http(&mut server, &cfg);
    }

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    run_stdio_loop(&mut server, stdin.lock(), stdout.lock()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_IPC_UNAUTHORIZED,
            format!("MCP stdio error: {e}"),
        )
    })
}

pub fn run_doctor(workspace: &Path, bundle: Option<&Path>) -> Result<(), RabenError> {
    let ws_exists = workspace.exists();
    let report = json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "workspace_exists": ws_exists,
        "has_raben_dir": workspace.join(".raben").exists(),
        "telemetry": false,
        "redacted": true,
    });
    if let Some(out_path) = bundle {
        std::fs::write(
            out_path,
            format!("{}\n", serde_json::to_string_pretty(&report).unwrap()),
        )
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write diagnostic bundle: {e}"),
            )
        })?;
    }
    print_json(&report);
    Ok(())
}
