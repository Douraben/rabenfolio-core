use std::process::Command;

use raben_core::tools::ToolRegistry;
use serde_json::Value;

fn raben_bin() -> &'static str {
    env!("CARGO_BIN_EXE_raben")
}

#[test]
fn cli_schema_matches_tool_registry_ssot() {
    let out = Command::new(raben_bin()).arg("--schema").output().unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    let expected = ToolRegistry::builtin().export_cli_schema(None);
    assert_eq!(json, expected);
    assert_eq!(json["tools"].as_array().unwrap().len(), 17);
    assert_eq!(json["error_codes"].as_array().unwrap().len(), 27);
    assert_eq!(json["warning_codes"].as_array().unwrap().len(), 7);
}

#[test]
fn cli_init_trust_md_csv_convert_deck_snapshot_and_doctor_flows() {
    let ws_dir = tempfile::tempdir().unwrap();
    let trust_dir = tempfile::tempdir().unwrap();
    let trust_path = trust_dir.path().join("trusted_workspaces.json");

    // 1. init --agent-skill writes .mcp.json with --write-mode review.
    let init = Command::new(raben_bin())
        .args([
            "init",
            "--workspace",
            ws_dir.path().to_str().unwrap(),
            "--agent-skill",
        ])
        .output()
        .unwrap();
    assert!(init.status.success());
    let mcp_json = std::fs::read_to_string(ws_dir.path().join(".mcp.json")).unwrap();
    assert!(mcp_json.contains("\"--write-mode\""));
    assert!(mcp_json.contains("\"review\""));

    // 2. trust add creates 0600 trust store.
    let trust_add = Command::new(raben_bin())
        .env("RABEN_TRUST_STORE", &trust_path)
        .args(["trust", "add", ws_dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(trust_add.status.success());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&trust_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // 3. md outline / read & deck build.
    let md_path = ws_dir.path().join("report.md");
    std::fs::write(&md_path, "# Secret Heading\n\nCONFIDENTIAL_BODY_TOKEN\n").unwrap();
    let outline = Command::new(raben_bin())
        .args([
            "md",
            "--workspace",
            ws_dir.path().to_str().unwrap(),
            "outline",
            "report.md",
        ])
        .output()
        .unwrap();
    assert!(outline.status.success());
    assert!(String::from_utf8_lossy(&outline.stdout).contains("h1:secret-heading#0"));

    let deck = Command::new(raben_bin())
        .args([
            "deck",
            "--workspace",
            ws_dir.path().to_str().unwrap(),
            "build",
            "report.md",
            "report.html",
        ])
        .output()
        .unwrap();
    assert!(deck.status.success());
    assert!(ws_dir.path().join("report.html").exists());

    // 4. convert .xlsx -> .csv.
    let xlsx = ws_dir.path().join("in.xlsx");
    let out_csv = ws_dir.path().join("out.csv");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet();
    s.write_string(0, 0, "k").unwrap();
    s.write_string(1, 0, "v").unwrap();
    wb.save(&xlsx).unwrap();
    let conv = Command::new(raben_bin())
        .args(["convert", xlsx.to_str().unwrap(), out_csv.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(conv.status.success());
    assert!(out_csv.exists());

    // 5. doctor --bundle must never leak document body content.
    let bundle = ws_dir.path().join("diag.json");
    let doc = Command::new(raben_bin())
        .args([
            "doctor",
            "--workspace",
            ws_dir.path().to_str().unwrap(),
            "--bundle",
            bundle.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(doc.status.success());
    let diag_text = std::fs::read_to_string(&bundle).unwrap();
    assert!(!diag_text.contains("CONFIDENTIAL_BODY_TOKEN"));
}
