use raben_core::deck_html::{
    HtmlTarget, STRICT_PREVIEW_CSP, html_apply_patch, html_inspect_dom, scan_active_content,
    strip_scripts_for_preview,
};
use raben_core::error::{ErrorCode, WarningCode};
use raben_core::pipeline::{build_minimal_offline_html, export_pdf_phase1_placeholder};
use raben_core::workspace::search::{workspace_list_files, workspace_search};
use raben_core::workspace::trust::TrustStore;
use raben_core::workspace::{OpenMode, Workspace};

#[test]
fn html_sanitize_warns_and_strips_all_active_content() {
    let dirty = r#"<!doctype html><html><head><link rel="stylesheet" href="https://evil.example/a.css"></head><body><section data-raben-block="hero"><p onclick="alert(1)">Hi</p><script>steal()</script><svg><foreignObject><b>x</b></foreignObject></svg></section></body></html>"#;

    let warnings = scan_active_content(dirty);
    assert!(
        warnings
            .iter()
            .any(|w| w.code == WarningCode::W_ACTIVE_CONTENT)
    );

    let clean = strip_scripts_for_preview(dirty);
    assert!(!clean.to_ascii_lowercase().contains("<script"));
    assert!(!clean.to_ascii_lowercase().contains("<foreignobject"));
    assert!(!clean.to_ascii_lowercase().contains("onclick="));
    assert!(!clean.to_ascii_lowercase().contains("https://evil.example"));
    assert!(clean.contains(STRICT_PREVIEW_CSP));
}

#[test]
fn html_inspect_and_patch_by_block_id() {
    let html =
        r#"<html><body><section data-raben-block="kpi-1"><p>Old</p></section></body></html>"#;
    let summary = html_inspect_dom(html, None, 6);
    assert_eq!(summary.block_ids, vec!["kpi-1"]);

    let (patched, warnings) =
        html_apply_patch(html, &HtmlTarget::BlockId("kpi-1".into()), "<p>New</p>").unwrap();
    assert!(warnings.is_empty());
    assert!(patched.contains("<p>New</p>"));
}

#[test]
fn minimal_offline_html_is_self_contained_and_under_30kb() {
    let (html, warnings) = build_minimal_offline_html(
        "# Q4 Summary\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        "lapis-sand",
    )
    .unwrap();
    assert!(warnings.is_empty());
    assert!(html.len() < 30_720, "expected < 30 KB, got {}", html.len());
    assert!(html.contains(STRICT_PREVIEW_CSP));
    assert!(!html.contains("https://"));
    assert!(!html.contains("http://"));
    assert_eq!(
        export_pdf_phase1_placeholder().code,
        ErrorCode::ERR_PDF_BROWSER_NOT_FOUND
    );
}

#[test]
fn workspace_list_and_search_respect_mounts_and_hide_raben_dir() {
    let ws_dir = tempfile::tempdir().unwrap();
    let mount_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        ws_dir.path().join("report.md"),
        "# Growth\nRevenue grew 20%.\n",
    )
    .unwrap();
    std::fs::write(
        mount_dir.path().join("ref.csv"),
        "region,total_rev\nAPAC,99\n",
    )
    .unwrap();

    Workspace::init(ws_dir.path()).unwrap();
    std::fs::write(
        ws_dir.path().join(".raben/workspace.toml"),
        format!(
            "version = 1\n[mounts]\nshared = {:?}\n",
            mount_dir.path().to_string_lossy()
        ),
    )
    .unwrap();

    let trust_dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::load(&trust_dir.path().join("trust.json")).unwrap();
    trust
        .allow_mount(ws_dir.path(), "shared", mount_dir.path())
        .unwrap();

    let (ws, warnings) =
        Workspace::open_with_trust_store(ws_dir.path(), OpenMode::Cli, &trust, &[]).unwrap();
    assert!(warnings.is_empty());

    let listed = workspace_list_files(&ws, None, None, 100).unwrap();
    assert!(
        listed
            .entries
            .iter()
            .any(|e| e.path == "report.md" && !e.is_mount)
    );
    assert!(
        listed
            .entries
            .iter()
            .any(|e| e.path == "@shared/ref.csv" && e.is_mount)
    );
    assert!(listed.entries.iter().all(|e| !e.path.contains(".raben")));

    let hits = workspace_search(&ws, "total_rev", None, 20).unwrap();
    assert_eq!(hits.hits.len(), 1);
    assert!(hits.hits[0].is_header);
    assert_eq!(hits.hits[0].path, "@shared/ref.csv");
}
