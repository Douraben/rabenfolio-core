//! Dispatch implementation for all 16 RabenFolio MCP tools (Contract 02 §2.1).

use std::collections::BTreeMap;
use std::path::PathBuf;

use raben_core::changeset::ChangeOp;
use raben_core::compat_io::{csv_to_xlsx, xlsx_to_csv_with_formulas};
use raben_core::deck_html::{HtmlTarget, html_apply_patch, html_inspect_dom, scan_active_content};
use raben_core::doc_md::{
    MdPatchMode, MdPatchRequest, md_apply_patch, md_get_outline, md_read_section,
};
use raben_core::error::{ErrorCode, RabenError};
use raben_core::pipeline::{
    DeliveryHtmlOptions, TypstExportOptions, build_delivery_html, csv_to_typst_pdf,
    deck_html_to_pdf_sandboxed, md_to_typst_pdf,
};
use raben_core::sheet_csv::{AnalysisEngine, PolarsAnalysisEngine, ScalarParam};
use raben_core::tools::{ToolRegistry, ToolSpec};
use raben_core::workspace::config::WritePolicy;
use raben_core::workspace::search::{workspace_list_files, workspace_search};
use raben_ipc::{IpcEvent, try_notify_workspace};
use serde_json::{Value, json};

use crate::server::McpServer;

pub const ELICITATION_OVERWRITE_THRESHOLD_BYTES: usize = 1024 * 1024;

pub enum ToolCallError {
    InvalidParams(String),
    Domain(RabenError),
}

impl From<RabenError> for ToolCallError {
    fn from(value: RabenError) -> Self {
        Self::Domain(value)
    }
}

pub fn list_tools(ws: &raben_core::workspace::Workspace) -> Vec<ToolSpec> {
    let reg = ToolRegistry::builtin();
    let policy = ws.effective_write_policy();
    reg.tools_for_policy(policy == WritePolicy::Readonly, policy == WritePolicy::Auto)
}

fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolCallError> {
    args.get(key).and_then(Value::as_str).ok_or_else(|| {
        ToolCallError::InvalidParams(format!("missing required string param '{key}'"))
    })
}

fn next_cs_id(args: &Value) -> String {
    if let Some(id) = args.get("changeset_id").and_then(Value::as_str)
        && !id.is_empty()
    {
        return id.to_string();
    }
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("cs_{ms:x}")
}

fn next_op_id(prefix: &str) -> String {
    let ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}_{ns:x}")
}

pub fn call_tool(server: &mut McpServer, name: &str, args: &Value) -> Result<Value, ToolCallError> {
    let reg = ToolRegistry::builtin();
    let spec = reg
        .get(name)
        .ok_or_else(|| ToolCallError::InvalidParams(format!("unknown tool: {name}")))?;

    if spec.is_write && server.ws.effective_write_policy() == WritePolicy::Readonly {
        return Err(RabenError::new(
            ErrorCode::ERR_WRITE_MODE_READONLY,
            format!("write tool '{name}' is disabled in readonly mode"),
        )
        .into());
    }

    match name {
        "workspace_list_files" => {
            let subpath = args.get("subpath").and_then(Value::as_str);
            let max_entries = args
                .get("max_entries")
                .and_then(Value::as_u64)
                .unwrap_or(200) as usize;
            let exts_owned: Vec<String> = args
                .get("extensions")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(ToString::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let ext_refs: Vec<&str> = exts_owned.iter().map(String::as_str).collect();
            let res = workspace_list_files(
                &server.ws,
                subpath,
                if ext_refs.is_empty() {
                    None
                } else {
                    Some(&ext_refs)
                },
                max_entries,
            )?;
            Ok(json!({ "ok": true, "entries": res.entries, "truncated": res.truncated }))
        }
        "workspace_search" => {
            let query = require_str(args, "query")?;
            let scope = args.get("scope").and_then(Value::as_str);
            let max_hits = args.get("max_hits").and_then(Value::as_u64).unwrap_or(20) as usize;
            let res = workspace_search(&server.ws, query, scope, max_hits)?;
            Ok(json!({ "ok": true, "hits": res.hits, "truncated": res.truncated }))
        }
        "workspace_list_snapshots" => {
            let path = args.get("path").and_then(Value::as_str);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
            let entries = server.snapshots.list(path, limit);
            Ok(json!({ "ok": true, "snapshots": entries }))
        }
        "workspace_propose_file" => {
            let path = require_str(args, "path")?;
            let content = require_str(args, "content")?;
            let overwrite = args
                .get("overwrite")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let target_abs = server.ws.resolve_write(path)?;
            if !overwrite && target_abs.exists() {
                return Err(RabenError::new(
                    ErrorCode::ERR_FILE_EXISTS,
                    format!("target file already exists: {path}"),
                )
                .with_detail("path", path)
                .into());
            }

            // Enforce elicitation guardrail in trusted auto mode for overwrites > 1 MB.
            if server.ws.effective_write_policy() == WritePolicy::Auto
                && target_abs.exists()
                && content.len() > ELICITATION_OVERWRITE_THRESHOLD_BYTES
            {
                if server.supports_elicitation {
                    return Ok(json!({
                        "ok": true,
                        "status": "elicitation_required",
                        "elicitation": {
                            "method": "elicitation/create",
                            "message": format!("Confirm overwriting >1 MB file '{path}' in auto mode."),
                        }
                    }));
                }
                return Err(RabenError::new(
                    ErrorCode::ERR_WRITE_MODE_READONLY,
                    "destructive overwrite >1 MB blocked under MCP 2025-03-26 without elicitation; switch to review mode",
                )
                .into());
            }

            let warnings = scan_active_content(content);
            let cs_id = next_cs_id(args);
            let op_id = next_op_id("file");
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("Propose file write");
            let cs = server.changesets.create_or_append(
                server.ws.root(),
                &cs_id,
                &server.actor,
                summary,
                None,
                ChangeOp {
                    op_id: op_id.clone(),
                    path: path.to_string(),
                    kind: "file_write".to_string(),
                    is_delete: false,
                    content: Some(content.to_string()),
                    blob_rel_path: None,
                    meta_path: None,
                    meta_content: None,
                    section_id: None,
                    expected_section_sha: None,
                    patch_content: None,
                    depends_on: Vec::new(),
                    invalidated: false,
                },
            )?;
            Ok(json!({
                "ok": true,
                "changeset_id": cs.id,
                "op_id": op_id,
                "status": cs.status,
                "warnings": warnings,
            }))
        }
        "md_get_outline" => {
            let path = require_str(args, "path")?;
            let cs_id = args.get("changeset_id").and_then(Value::as_str);
            let text = read_text_with_overlay(server, path, cs_id)?;
            let outline = md_get_outline(&text);
            Ok(
                json!({ "ok": true, "sections": outline.sections, "total_lines": outline.total_lines }),
            )
        }
        "md_read_section" => {
            let path = require_str(args, "path")?;
            let section_id = require_str(args, "section_id")?;
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let max_bytes = args
                .get("max_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(32_768) as usize;
            let cs_id = args.get("changeset_id").and_then(Value::as_str);
            let text = read_text_with_overlay(server, path, cs_id)?;
            let slice = md_read_section(&text, section_id, offset, max_bytes)?;
            Ok(json!({ "ok": true, "slice": slice }))
        }
        "md_propose_patch" => {
            let path = require_str(args, "path")?;
            let section_id = require_str(args, "section_id")?;
            let mode_str = require_str(args, "mode")?;
            let mode = match mode_str {
                "replace" => MdPatchMode::Replace,
                "insert_before" => MdPatchMode::InsertBefore,
                "insert_after" => MdPatchMode::InsertAfter,
                "delete" => MdPatchMode::Delete,
                other => {
                    return Err(ToolCallError::InvalidParams(format!(
                        "invalid md patch mode: {other}"
                    )));
                }
            };
            let content = args
                .get("content")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let expected_sha = args
                .get("expected_section_sha")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let _ = server.ws.resolve_write(path)?;
            let cs_opt = args.get("changeset_id").and_then(Value::as_str);
            let orig = read_text_with_overlay(server, path, cs_opt)?;
            let patched = md_apply_patch(
                &orig,
                &MdPatchRequest {
                    section_id: section_id.to_string(),
                    mode,
                    content: content.clone(),
                    expected_section_sha: expected_sha.clone(),
                },
            )?;
            let cs_id = next_cs_id(args);
            let op_id = next_op_id("md");
            let cs = server.changesets.create_or_append(
                server.ws.root(),
                &cs_id,
                &server.actor,
                args.get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("Propose MD patch"),
                None,
                ChangeOp {
                    op_id: op_id.clone(),
                    path: path.to_string(),
                    kind: "md_patch".to_string(),
                    is_delete: false,
                    content: Some(patched.updated_content),
                    blob_rel_path: None,
                    meta_path: None,
                    meta_content: None,
                    section_id: Some(section_id.to_string()),
                    expected_section_sha: expected_sha,
                    patch_content: content,
                    depends_on: Vec::new(),
                    invalidated: false,
                },
            )?;
            Ok(json!({
                "ok": true,
                "changeset_id": cs.id,
                "op_id": op_id,
                "status": cs.status,
                "outline_delta": patched.outline_delta,
            }))
        }
        "csv_profile" => {
            let path = require_str(args, "path")?;
            let sample_rows = args.get("sample_rows").and_then(Value::as_u64).unwrap_or(5) as usize;
            let resolved = server.ws.resolve_read(path)?;
            let profile = PolarsAnalysisEngine.profile(
                resolved.as_path(),
                &server.ws.config().locale,
                sample_rows,
                &server.ws.config().privacy,
            )?;
            Ok(json!({ "ok": true, "profile": profile }))
        }
        "csv_query_sql" => {
            let path = require_str(args, "path")?;
            let sql = require_str(args, "sql")?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
            let self_resolved = server.ws.resolve_read(path)?;
            let mut extra_tables: BTreeMap<String, PathBuf> = BTreeMap::new();
            if let Some(obj) = args.get("tables").and_then(Value::as_object) {
                for (alias, p_val) in obj {
                    if let Some(p_str) = p_val.as_str() {
                        let r = server.ws.resolve_read(p_str)?;
                        extra_tables.insert(alias.clone(), r.as_path().to_path_buf());
                    }
                }
            }
            let params: BTreeMap<String, ScalarParam> = args
                .get("params")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let res = PolarsAnalysisEngine.query_sql(
                self_resolved.as_path(),
                &extra_tables,
                sql,
                &params,
                limit,
                server.ws.config().pipeline.sql_timeout_ms,
            )?;
            Ok(json!({ "ok": true, "result": res }))
        }
        "csv_propose_transform" => {
            let path = require_str(args, "path")?;
            let output_path = args
                .get("output_path")
                .and_then(Value::as_str)
                .unwrap_or(path);
            let _ = server.ws.resolve_write(output_path)?;
            let content = args
                .get("transform")
                .and_then(|t| t.get("content"))
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    read_text_file(&server.ws.root().join(path)).unwrap_or_default()
                });
            let cs_id = next_cs_id(args);
            let op_id = next_op_id("csv");
            let cs = server.changesets.create_or_append(
                server.ws.root(),
                &cs_id,
                &server.actor,
                args.get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("Propose CSV transform"),
                None,
                ChangeOp {
                    op_id: op_id.clone(),
                    path: output_path.to_string(),
                    kind: "csv_transform".to_string(),
                    is_delete: false,
                    content: Some(content),
                    blob_rel_path: None,
                    meta_path: None,
                    meta_content: None,
                    section_id: None,
                    expected_section_sha: None,
                    patch_content: None,
                    depends_on: if output_path != path {
                        vec![path.to_string()]
                    } else {
                        Vec::new()
                    },
                    invalidated: false,
                },
            )?;
            Ok(json!({
                "ok": true,
                "changeset_id": cs.id,
                "op_id": op_id,
                "status": cs.status,
            }))
        }
        "office_convert" => {
            let input_path = require_str(args, "input_path")?;
            let output_path = require_str(args, "output_path")?;
            let in_lower = input_path.to_ascii_lowercase();
            let out_lower = output_path.to_ascii_lowercase();
            let in_resolved = server.ws.resolve_read(input_path)?;
            let out_abs = server.ws.resolve_write(output_path)?;
            let is_review = server.ws.effective_write_policy() == WritePolicy::Review;
            if in_lower.ends_with(".xlsx") && out_lower.ends_with(".csv") {
                let sheet = args.get("sheet").and_then(Value::as_str);
                let bom = args.get("bom").and_then(Value::as_bool).unwrap_or(false);
                if is_review {
                    struct StageDirGuard(PathBuf);
                    impl Drop for StageDirGuard {
                        fn drop(&mut self) {
                            let _ = std::fs::remove_dir_all(&self.0);
                        }
                    }

                    let cs_id = next_cs_id(args);
                    let op_id = next_op_id("conv");
                    let stage_root = server
                        .ws
                        .root()
                        .join(".raben")
                        .join("cache")
                        .join(format!("convert_stage_{op_id}"));
                    std::fs::create_dir_all(&stage_root).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_PATH_ESCAPE,
                            format!("failed to create staging dir: {e}"),
                        )
                    })?;
                    let _guard = StageDirGuard(stage_root.clone());

                    let tmp_out = stage_root.join(output_path);
                    if let Some(parent) = tmp_out.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            RabenError::new(
                                ErrorCode::ERR_PATH_ESCAPE,
                                format!("failed to create staging output dir: {e}"),
                            )
                        })?;
                    }
                    let res = xlsx_to_csv_with_formulas(
                        in_resolved.as_path(),
                        &tmp_out,
                        sheet,
                        bom,
                        Some(&stage_root),
                    )?;

                    let blob_dir = server
                        .ws
                        .root()
                        .join(".raben")
                        .join("changesets")
                        .join(&cs_id)
                        .join("blobs");
                    std::fs::create_dir_all(&blob_dir).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_PATH_ESCAPE,
                            format!("failed to create blob dir: {e}"),
                        )
                    })?;

                    let mut last_cs = None;
                    let mut op_ids = Vec::new();
                    for (idx, exported_abs) in res.exported_files.iter().enumerate() {
                        let rel_csv = exported_abs
                            .strip_prefix(&stage_root)
                            .map_err(|_| {
                                RabenError::new(
                                    ErrorCode::ERR_PATH_ESCAPE,
                                    "exported CSV escaped staging root",
                                )
                            })?
                            .to_string_lossy()
                            .replace('\\', "/");
                        let _ = server.ws.resolve_write(&rel_csv)?;
                        let sub_op_id = format!("{op_id}_{idx}");
                        std::fs::copy(exported_abs, blob_dir.join(&sub_op_id)).map_err(|e| {
                            RabenError::new(
                                ErrorCode::ERR_PATH_ESCAPE,
                                format!("failed to stage converted blob: {e}"),
                            )
                        })?;

                        let staged_meta = stage_root
                            .join(".raben")
                            .join("meta")
                            .join("sheets")
                            .join(format!("{rel_csv}.meta.json"));
                        let (meta_path, meta_content) = if staged_meta.exists() {
                            let raw_meta = std::fs::read_to_string(&staged_meta).map_err(|e| {
                                RabenError::new(
                                    ErrorCode::ERR_FILE_NOT_FOUND,
                                    format!("failed to read staged sidecar: {e}"),
                                )
                            })?;
                            (
                                Some(format!(".raben/meta/sheets/{rel_csv}.meta.json")),
                                Some(raw_meta),
                            )
                        } else {
                            (None, None)
                        };

                        let cs = server.changesets.create_or_append(
                            server.ws.root(),
                            &cs_id,
                            &server.actor,
                            "Stage xlsx -> csv conversion",
                            None,
                            ChangeOp {
                                op_id: sub_op_id.clone(),
                                path: rel_csv,
                                kind: "blob_output".to_string(),
                                is_delete: false,
                                content: None,
                                blob_rel_path: Some(format!("blobs/{sub_op_id}")),
                                meta_path,
                                meta_content,
                                section_id: None,
                                expected_section_sha: None,
                                patch_content: None,
                                depends_on: vec![input_path.to_string()],
                                invalidated: false,
                            },
                        )?;
                        op_ids.push(sub_op_id);
                        last_cs = Some(cs);
                    }

                    if let Some(manifest_abs) = &res.workbook_manifest {
                        let rel_manifest = manifest_abs
                            .strip_prefix(&stage_root)
                            .map_err(|_| {
                                RabenError::new(
                                    ErrorCode::ERR_PATH_ESCAPE,
                                    "workbook manifest escaped staging root",
                                )
                            })?
                            .to_string_lossy()
                            .replace('\\', "/");
                        let _ = server.ws.resolve_write(&rel_manifest)?;
                        let manifest_op_id = format!("{op_id}_manifest");
                        std::fs::copy(manifest_abs, blob_dir.join(&manifest_op_id)).map_err(
                            |e| {
                                RabenError::new(
                                    ErrorCode::ERR_PATH_ESCAPE,
                                    format!("failed to stage workbook manifest: {e}"),
                                )
                            },
                        )?;
                        let cs = server.changesets.create_or_append(
                            server.ws.root(),
                            &cs_id,
                            &server.actor,
                            "Stage xlsx -> csv workbook manifest",
                            None,
                            ChangeOp {
                                op_id: manifest_op_id.clone(),
                                path: rel_manifest,
                                kind: "blob_output".to_string(),
                                is_delete: false,
                                content: None,
                                blob_rel_path: Some(format!("blobs/{manifest_op_id}")),
                                meta_path: None,
                                meta_content: None,
                                section_id: None,
                                expected_section_sha: None,
                                patch_content: None,
                                depends_on: vec![input_path.to_string()],
                                invalidated: false,
                            },
                        )?;
                        op_ids.push(manifest_op_id);
                        last_cs = Some(cs);
                    }

                    let cs = last_cs.ok_or_else(|| {
                        RabenError::new(
                            ErrorCode::ERR_FILE_NOT_FOUND,
                            "xlsx conversion produced no worksheets",
                        )
                    })?;
                    let _ = try_notify_workspace(
                        server.ws.root(),
                        &IpcEvent::ChangesetUpdated {
                            changeset_id: cs.id.clone(),
                            op_count: cs.operations.len(),
                            rev: cs.rev,
                        },
                    );
                    Ok(json!({
                        "ok": true,
                        "changeset_id": cs.id,
                        "op_id": op_ids.first().cloned().unwrap_or(op_id),
                        "op_ids": op_ids,
                        "status": cs.status,
                        "converted": res,
                        "warnings": res.warnings,
                    }))
                } else {
                    let res = xlsx_to_csv_with_formulas(
                        in_resolved.as_path(),
                        &out_abs,
                        sheet,
                        bom,
                        Some(server.ws.root()),
                    )?;
                    Ok(json!({ "ok": true, "converted": res, "warnings": res.warnings }))
                }
            } else if (in_lower.ends_with(".csv") || in_lower.ends_with(".workbook.json"))
                && out_lower.ends_with(".xlsx")
            {
                if is_review {
                    let cs_id = next_cs_id(args);
                    let op_id = next_op_id("conv");
                    let blob_dir = server
                        .ws
                        .root()
                        .join(".raben")
                        .join("changesets")
                        .join(&cs_id)
                        .join("blobs");
                    std::fs::create_dir_all(&blob_dir).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_PATH_ESCAPE,
                            format!("failed to create blob dir: {e}"),
                        )
                    })?;
                    let blob_abs = blob_dir.join(&op_id);
                    let res =
                        csv_to_xlsx(in_resolved.as_path(), &blob_abs, Some(server.ws.root()))?;
                    let cs = server.changesets.create_or_append(
                        server.ws.root(),
                        &cs_id,
                        &server.actor,
                        "Stage csv -> xlsx conversion",
                        None,
                        ChangeOp {
                            op_id: op_id.clone(),
                            path: output_path.to_string(),
                            kind: "blob_output".to_string(),
                            is_delete: false,
                            content: None,
                            blob_rel_path: Some(format!("blobs/{op_id}")),
                            meta_path: None,
                            meta_content: None,
                            section_id: None,
                            expected_section_sha: None,
                            patch_content: None,
                            depends_on: vec![input_path.to_string()],
                            invalidated: false,
                        },
                    )?;
                    let _ = try_notify_workspace(
                        server.ws.root(),
                        &IpcEvent::ChangesetUpdated {
                            changeset_id: cs.id.clone(),
                            op_count: cs.operations.len(),
                            rev: cs.rev,
                        },
                    );
                    Ok(json!({
                        "ok": true,
                        "changeset_id": cs.id,
                        "op_id": op_id,
                        "status": cs.status,
                        "converted": res,
                    }))
                } else {
                    let res = csv_to_xlsx(in_resolved.as_path(), &out_abs, Some(server.ws.root()))?;
                    Ok(json!({ "ok": true, "converted": res }))
                }
            } else {
                Err(ToolCallError::InvalidParams(
                    "office_convert supports .xlsx <-> .csv (and .workbook.json -> .xlsx)"
                        .to_string(),
                ))
            }
        }
        "html_inspect_dom" => {
            let path = require_str(args, "path")?;
            let selector = args.get("selector").and_then(Value::as_str);
            let max_depth = args.get("max_depth").and_then(Value::as_u64).unwrap_or(4) as usize;
            let cs_opt = args.get("changeset_id").and_then(Value::as_str);
            let html = read_text_with_overlay(server, path, cs_opt)?;
            let summary = html_inspect_dom(&html, selector, max_depth);
            Ok(json!({ "ok": true, "dom": summary }))
        }
        "html_propose_patch" => {
            let path = require_str(args, "path")?;
            let html_frag = require_str(args, "html")?;
            let target_val = args
                .get("target")
                .ok_or_else(|| ToolCallError::InvalidParams("missing 'target'".to_string()))?;
            let target = if let Some(bid) = target_val.get("block_id").and_then(Value::as_str) {
                HtmlTarget::BlockId(bid.to_string())
            } else if let Some(sel) = target_val.get("css_selector").and_then(Value::as_str) {
                HtmlTarget::CssSelector(sel.to_string())
            } else {
                return Err(ToolCallError::InvalidParams(
                    "target must specify block_id or css_selector".to_string(),
                ));
            };
            let _ = server.ws.resolve_write(path)?;
            let cs_opt = args.get("changeset_id").and_then(Value::as_str);
            let orig = read_text_with_overlay(server, path, cs_opt)?;
            let (updated, warnings) = html_apply_patch(&orig, &target, html_frag)?;
            let cs_id = next_cs_id(args);
            let op_id = next_op_id("html");
            let cs = server.changesets.create_or_append(
                server.ws.root(),
                &cs_id,
                &server.actor,
                args.get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("Propose HTML patch"),
                None,
                ChangeOp {
                    op_id: op_id.clone(),
                    path: path.to_string(),
                    kind: "html_patch".to_string(),
                    is_delete: false,
                    content: Some(updated),
                    blob_rel_path: None,
                    meta_path: None,
                    meta_content: None,
                    section_id: None,
                    expected_section_sha: None,
                    patch_content: None,
                    depends_on: Vec::new(),
                    invalidated: false,
                },
            )?;
            Ok(json!({
                "ok": true,
                "changeset_id": cs.id,
                "op_id": op_id,
                "status": cs.status,
                "warnings": warnings,
            }))
        }
        "deck_build_and_export" => {
            let input_path = require_str(args, "input_path")?;
            let output_path = require_str(args, "output_path")?;
            let format = require_str(args, "format")?;
            let theme = args
                .get("theme")
                .and_then(Value::as_str)
                .unwrap_or("lapis-sand");
            let reproducible = args
                .get("reproducible")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let strict = args
                .get("strict")
                .and_then(Value::as_bool)
                .unwrap_or(server.ws.config().pipeline.strict_mode);
            let params: BTreeMap<String, ScalarParam> = if let Some(v) = args.get("params") {
                serde_json::from_value(v.clone()).map_err(|e| {
                    ToolCallError::InvalidParams(format!("invalid 'params' object: {e}"))
                })?
            } else {
                BTreeMap::new()
            };
            let cs_opt = args.get("changeset_id").and_then(Value::as_str);
            let out_abs = server.ws.resolve_write(output_path)?;
            let is_review = server.ws.effective_write_policy() == WritePolicy::Review;

            if format == "pdf" {
                let lower = input_path.to_ascii_lowercase();
                if lower.ends_with(".html") {
                    if is_review {
                        let cs_id = next_cs_id(args);
                        let op_id = next_op_id("pdf");
                        let blob_dir = server
                            .ws
                            .root()
                            .join(".raben")
                            .join("changesets")
                            .join(&cs_id)
                            .join("blobs");
                        std::fs::create_dir_all(&blob_dir).map_err(|e| {
                            RabenError::new(
                                ErrorCode::ERR_PATH_ESCAPE,
                                format!("failed to create blob dir: {e}"),
                            )
                        })?;
                        let blob_abs = blob_dir.join(&op_id);
                        let (warnings, _) = deck_html_to_pdf_sandboxed(
                            &server.ws, input_path, &blob_abs, None, false,
                        )?;
                        let cs = server.changesets.create_or_append(
                            server.ws.root(),
                            &cs_id,
                            &server.actor,
                            "Stage Deck PDF export",
                            None,
                            ChangeOp {
                                op_id: op_id.clone(),
                                path: output_path.to_string(),
                                kind: "blob_output".to_string(),
                                is_delete: false,
                                content: None,
                                blob_rel_path: Some(format!("blobs/{op_id}")),
                                meta_path: None,
                                meta_content: None,
                                section_id: None,
                                expected_section_sha: None,
                                patch_content: None,
                                depends_on: vec![input_path.to_string()],
                                invalidated: false,
                            },
                        )?;
                        return Ok(json!({
                            "ok": true,
                            "changeset_id": cs.id,
                            "op_id": op_id,
                            "status": cs.status,
                            "warnings": warnings,
                        }));
                    }
                    let (warnings, written) =
                        deck_html_to_pdf_sandboxed(&server.ws, input_path, &out_abs, None, false)?;
                    return Ok(json!({
                        "ok": true,
                        "output": written,
                        "warnings": warnings,
                    }));
                }
                let typst_opts = TypstExportOptions {
                    strict,
                    reproducible,
                    params,
                    ..Default::default()
                };
                let pdf = if lower.ends_with(".csv") {
                    csv_to_typst_pdf(&server.ws, input_path, &typst_opts)?
                } else {
                    let md = read_text_with_overlay(server, input_path, cs_opt)?;
                    md_to_typst_pdf(&server.ws, &md, &typst_opts)?
                };
                if is_review {
                    let cs_id = next_cs_id(args);
                    let op_id = next_op_id("pdf");
                    let blob_dir = server
                        .ws
                        .root()
                        .join(".raben")
                        .join("changesets")
                        .join(&cs_id)
                        .join("blobs");
                    std::fs::create_dir_all(&blob_dir).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_PATH_ESCAPE,
                            format!("failed to create blob dir: {e}"),
                        )
                    })?;
                    std::fs::write(blob_dir.join(&op_id), &pdf.pdf_bytes).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_PATH_ESCAPE,
                            format!("failed to stage PDF blob: {e}"),
                        )
                    })?;
                    let cs = server.changesets.create_or_append(
                        server.ws.root(),
                        &cs_id,
                        &server.actor,
                        "Stage Typst PDF export",
                        None,
                        ChangeOp {
                            op_id: op_id.clone(),
                            path: output_path.to_string(),
                            kind: "blob_output".to_string(),
                            is_delete: false,
                            content: None,
                            blob_rel_path: Some(format!("blobs/{op_id}")),
                            meta_path: None,
                            meta_content: None,
                            section_id: None,
                            expected_section_sha: None,
                            patch_content: None,
                            depends_on: vec![input_path.to_string()],
                            invalidated: false,
                        },
                    )?;
                    return Ok(json!({
                        "ok": true,
                        "changeset_id": cs.id,
                        "op_id": op_id,
                        "status": cs.status,
                        "page_count": pdf.page_count,
                        "bytes": pdf.pdf_bytes.len(),
                        "citations": pdf.citations.len(),
                        "warnings": pdf.warnings,
                    }));
                }
                if let Some(parent) = out_abs.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&out_abs, &pdf.pdf_bytes).map_err(|e| {
                    RabenError::new(
                        ErrorCode::ERR_PATH_ESCAPE,
                        format!("failed to write PDF {output_path}: {e}"),
                    )
                })?;
                return Ok(json!({
                    "ok": true,
                    "output": output_path,
                    "page_count": pdf.page_count,
                    "bytes": pdf.pdf_bytes.len(),
                    "citations": pdf.citations.len(),
                    "warnings": pdf.warnings,
                }));
            }
            if format != "html" {
                return Err(ToolCallError::InvalidParams(format!(
                    "unsupported format: {format}"
                )));
            }
            let md = read_text_with_overlay(server, input_path, cs_opt)?;
            let res = build_delivery_html(
                &server.ws,
                &md,
                &DeliveryHtmlOptions {
                    theme_id: theme.to_string(),
                    params,
                    reproducible,
                    strict,
                    slides_mode: None,
                },
            )?;
            let cs_id = next_cs_id(args);
            let op_id = next_op_id("deck");
            let cs = server.changesets.create_or_append(
                server.ws.root(),
                &cs_id,
                &server.actor,
                "Build offline HTML deck",
                None,
                ChangeOp {
                    op_id: op_id.clone(),
                    path: output_path.to_string(),
                    kind: "blob_output".to_string(),
                    is_delete: false,
                    content: Some(res.html),
                    blob_rel_path: None,
                    meta_path: None,
                    meta_content: None,
                    section_id: None,
                    expected_section_sha: None,
                    patch_content: None,
                    depends_on: vec![input_path.to_string()],
                    invalidated: false,
                },
            )?;
            let _ = try_notify_workspace(
                server.ws.root(),
                &IpcEvent::ChangesetUpdated {
                    changeset_id: cs.id.clone(),
                    op_count: cs.operations.len(),
                    rev: cs.rev,
                },
            );
            Ok(json!({
                "ok": true,
                "changeset_id": cs.id,
                "op_id": op_id,
                "status": cs.status,
                "csp_nonce": res.csp_nonce,
                "reproducible": res.reproducible,
                "citations": res.citations.len(),
                "warnings": res.warnings,
            }))
        }
        "deck_render_preview" => {
            let path = require_str(args, "path")?;
            let page_index = args.get("page_index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let theme = args
                .get("theme")
                .and_then(Value::as_str)
                .unwrap_or("lapis-sand");
            let preview = raben_core::pipeline::render_workspace_preview_svg(
                &server.ws, path, page_index, theme,
            )?;
            Ok(json!({
                "ok": true,
                "path": path,
                "page_index": preview.page_index,
                "page_count": preview.page_count,
                "renderer": preview.renderer,
                "elapsed_ms": preview.elapsed_ms,
                "svg": preview.svg,
            }))
        }
        "changeset_get_status" => {
            let cs_id = require_str(args, "changeset_id")?;
            let cs = server.changesets.get_status(cs_id)?;
            Ok(json!({ "ok": true, "changeset": cs }))
        }
        "changeset_discard" => {
            let cs_id = require_str(args, "changeset_id")?;
            let cs = server.changesets.discard(cs_id, &server.actor)?;
            let _ = try_notify_workspace(
                server.ws.root(),
                &IpcEvent::ChangesetResolved {
                    changeset_id: cs.id.clone(),
                    status: "rejected".to_string(),
                    rev: cs.rev,
                    resolved_by: server.actor.clone(),
                },
            );
            Ok(json!({ "ok": true, "changeset_id": cs.id, "status": cs.status }))
        }
        other => Err(ToolCallError::InvalidParams(format!(
            "unknown tool: {other}"
        ))),
    }
}

fn read_text_with_overlay(
    server: &McpServer,
    virtual_path: &str,
    changeset_id: Option<&str>,
) -> Result<String, RabenError> {
    if let Some(cs_id) = changeset_id
        && !cs_id.is_empty()
        && let Ok(cs) = server.changesets.get_status(cs_id)
        && let Some(op) = cs
            .operations
            .iter()
            .rev()
            .find(|o| o.path == virtual_path && !o.is_delete)
        && let Some(staged) = &op.content
    {
        return Ok(staged.clone());
    }
    let resolved = server.ws.resolve_read(virtual_path)?;
    read_text_file(resolved.as_path())
}

fn read_text_file(path: &std::path::Path) -> Result<String, RabenError> {
    std::fs::read_to_string(path).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {}: {e}", path.display()),
        )
    })
}
