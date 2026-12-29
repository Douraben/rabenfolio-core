use raben_core::deck_html::STRICT_PREVIEW_CSP;
use raben_core::error::ErrorCode;
use raben_core::workspace::config::WritePolicy;
use raben_core::workspace::trust::TrustStore;
use raben_core::workspace::{OpenMode, Workspace};
use raben_mcp::McpServer;
use raben_mcp::transport_http::{HttpBindConfig, bind_loopback, validate_http_headers};
use serde_json::json;

fn make_server(policy: WritePolicy, trust_auto: bool) -> (tempfile::TempDir, McpServer) {
    let dir = tempfile::tempdir().unwrap();
    Workspace::init(dir.path()).unwrap();
    let trust_dir = tempfile::tempdir().unwrap();
    let mut trust = TrustStore::load(&trust_dir.path().join("trust.json")).unwrap();
    if trust_auto {
        trust.add(dir.path(), true).unwrap();
    }
    let (ws, warnings) = Workspace::open_with_trust_store(
        dir.path(),
        OpenMode::Mcp {
            cli_write_mode: Some(policy),
        },
        &trust,
        &[],
    )
    .unwrap();
    (dir, McpServer::new(ws, warnings))
}

#[test]
fn exposes_17_tools_2_static_resources_3_templates_and_omits_writes_in_readonly() {
    let (_d1, mut srv) = make_server(WritePolicy::Review, false);
    let init = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": { "elicitation": {} }
            }
        }))
        .unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");

    let tools = srv
        .handle_json_rpc(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .unwrap();
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 17);

    // Verify 17th read-only tool `deck_render_preview` renders SVG via typst-svg for .md and sanitized SVG for .html.
    std::fs::write(
        _d1.path().join("report.md"),
        "# Q4 Summary\n\nRevenue 142,800.\n",
    )
    .unwrap();
    std::fs::write(
        _d1.path().join("deck.html"),
        "<section data-raben-layout=\"cover\"><h1>Board Deck</h1><script>alert(1)</script></section>",
    )
    .unwrap();
    let preview = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": {
                "name": "deck_render_preview",
                "arguments": { "path": "report.md", "page_index": 0 }
            }
        }))
        .unwrap();
    let preview_text = preview["result"]["content"][0]["text"].as_str().unwrap();
    let preview_json: serde_json::Value = serde_json::from_str(preview_text).unwrap();
    assert_eq!(preview_json["ok"], true);
    assert_eq!(preview_json["renderer"], "typst-svg");
    assert!(preview_json["svg"].as_str().unwrap().contains("<svg"));

    let deck_preview = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "tools/call",
            "params": {
                "name": "deck_render_preview",
                "arguments": { "path": "deck.html", "page_index": 0 }
            }
        }))
        .unwrap();
    let deck_text = deck_preview["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    let deck_json: serde_json::Value = serde_json::from_str(deck_text).unwrap();
    assert_eq!(deck_json["ok"], true);
    assert_eq!(deck_json["renderer"], "deck-sanitized-svg");
    assert!(!deck_json["svg"].as_str().unwrap().contains("<script"));

    let res_list = srv
        .handle_json_rpc(json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }))
        .unwrap();
    assert_eq!(res_list["result"]["resources"].as_array().unwrap().len(), 2);

    let tpl_list = srv
        .handle_json_rpc(json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/templates/list" }))
        .unwrap();
    assert_eq!(
        tpl_list["result"]["resourceTemplates"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let (_d2, mut ro_srv) = make_server(WritePolicy::Readonly, false);
    let ro_tools = ro_srv
        .handle_json_rpc(json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/list" }))
        .unwrap();
    let arr = ro_tools["result"]["tools"].as_array().unwrap();
    assert_eq!(arr.len(), 10);
    assert!(arr.iter().all(|t| t["annotations"]["readOnlyHint"] == true));
}

#[test]
fn chained_workflow_builds_sanitized_preview_and_pdf_returns_phase1_error() {
    let (dir, mut srv) = make_server(WritePolicy::Review, false);
    std::fs::write(dir.path().join("sales.csv"), "region,rev\nAPAC,100\n").unwrap();
    std::fs::write(dir.path().join("report.md"), "# Q4\n\nSummary.\n").unwrap();

    srv.handle_json_rpc(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18" }
    }));

    let csv_res = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "csv_propose_transform",
                "arguments": {
                    "path": "sales.csv",
                    "transform": { "content": "region,rev\nAPAC,120\n" },
                    "changeset_id": "cs_chain"
                }
            }
        }))
        .unwrap();
    assert_eq!(csv_res["result"]["isError"], false);

    let md_res = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {
                "name": "md_propose_patch",
                "arguments": {
                    "path": "report.md",
                    "section_id": "h1:q4#0",
                    "mode": "replace",
                    "content": "# Q4\n\nUpdated <script>alert(1)</script>\n",
                    "changeset_id": "cs_chain"
                }
            }
        }))
        .unwrap();
    assert_eq!(md_res["result"]["isError"], false);

    let deck_res = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {
                "name": "deck_build_and_export",
                "arguments": {
                    "input_path": "report.md",
                    "output_path": "deck.html",
                    "format": "html",
                    "changeset_id": "cs_chain"
                }
            }
        }))
        .unwrap();
    let op_id = deck_res["result"]["structuredContent"]["op_id"]
        .as_str()
        .unwrap();

    let preview = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 5, "method": "resources/read",
            "params": { "uri": format!("raben://changeset/cs_chain/preview/{op_id}") }
        }))
        .unwrap();
    let html = preview["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(html.contains(STRICT_PREVIEW_CSP));
    assert!(!html.to_ascii_lowercase().contains("<script"));
    assert!(html.contains("Updated"));

    // Overwrite=false on existing file must return ERR_FILE_EXISTS.
    let exists_err = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 55, "method": "tools/call",
            "params": {
                "name": "workspace_propose_file",
                "arguments": { "path": "report.md", "content": "x", "overwrite": false }
            }
        }))
        .unwrap();
    assert_eq!(exists_err["result"]["isError"], true);
    assert_eq!(
        exists_err["result"]["structuredContent"]["error"]["code"],
        ErrorCode::ERR_FILE_EXISTS.as_str()
    );

    // Chained staged overlay read sees the newly patched heading/content.
    let staged_slice = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 56, "method": "tools/call",
            "params": {
                "name": "md_read_section",
                "arguments": {
                    "path": "report.md",
                    "section_id": "h1:q4#0",
                    "changeset_id": "cs_chain"
                }
            }
        }))
        .unwrap();
    assert!(
        staged_slice["result"]["structuredContent"]["slice"]["content"]
            .as_str()
            .unwrap()
            .contains("Updated")
    );

    let pdf_res = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": {
                "name": "deck_build_and_export",
                "arguments": {
                    "input_path": "report.md",
                    "output_path": "deck.pdf",
                    "format": "pdf"
                }
            }
        }))
        .unwrap();
    assert_eq!(pdf_res["result"]["isError"], false);
    assert!(
        pdf_res["result"]["structuredContent"]["page_count"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    // Review mode MUST stage the PDF blob under .raben/changesets/ and leave workspace root clean.
    assert!(
        !dir.path().join("deck.pdf").exists(),
        "review mode must not write deck.pdf directly before Accept"
    );
    let pdf_cs = pdf_res["result"]["structuredContent"]["changeset_id"]
        .as_str()
        .unwrap();
    let pdf_op = pdf_res["result"]["structuredContent"]["op_id"]
        .as_str()
        .unwrap();
    let blob_bytes = std::fs::read(
        dir.path()
            .join(".raben/changesets")
            .join(pdf_cs)
            .join("blobs")
            .join(pdf_op),
    )
    .unwrap();
    assert!(blob_bytes.starts_with(b"%PDF-"));
}

#[test]
fn elicitation_required_in_2025_06_18_and_rejected_in_2025_03_26() {
    let (dir, mut srv) = make_server(WritePolicy::Auto, true);
    std::fs::write(dir.path().join("big.md"), "existing").unwrap();
    let huge = "x".repeat(1024 * 1024 + 10);

    // 2025-06-18 with elicitation capability -> returns elicitation_required.
    srv.handle_json_rpc(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18", "capabilities": { "elicitation": {} } }
    }));
    let r1 = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "workspace_propose_file",
                "arguments": { "path": "big.md", "content": huge, "overwrite": true }
            }
        }))
        .unwrap();
    assert_eq!(
        r1["result"]["structuredContent"]["status"],
        "elicitation_required"
    );

    // Downgraded to 2025-03-26 -> rejected directly.
    let init2 = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 3, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26" }
        }))
        .unwrap();
    assert_eq!(init2["result"]["protocolVersion"], "2025-03-26");
    let r2 = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {
                "name": "workspace_propose_file",
                "arguments": { "path": "big.md", "content": huge, "overwrite": true }
            }
        }))
        .unwrap();
    assert_eq!(r2["result"]["isError"], true);
}

#[test]
fn http_transport_rejects_non_loopback_and_bad_auth_origin_host() {
    let bad_bind = HttpBindConfig {
        host: "0.0.0.0".into(),
        port: 9090,
        bearer_token: "secret".into(),
        allowed_origins: vec!["http://localhost:3000".into()],
    };
    assert_eq!(
        bind_loopback(&bad_bind).unwrap_err().code,
        ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN
    );

    let cfg = HttpBindConfig {
        host: "127.0.0.1".into(),
        port: 9090,
        bearer_token: "secret".into(),
        allowed_origins: vec!["http://localhost:3000".into()],
    };
    assert_eq!(
        validate_http_headers(
            None,
            Some("http://localhost:3000"),
            Some("127.0.0.1:9090"),
            &cfg
        )
        .unwrap_err()
        .0,
        401
    );
    assert_eq!(
        validate_http_headers(Some("Bearer secret"), None, Some("127.0.0.1:9090"), &cfg)
            .unwrap_err()
            .0,
        403
    );
    assert_eq!(
        validate_http_headers(
            Some("Bearer secret"),
            Some("http://localhost:3000"),
            Some("evil.example:9090"),
            &cfg
        )
        .unwrap_err()
        .1
        .code,
        ErrorCode::ERR_HTTP_ORIGIN_FORBIDDEN
    );
    assert!(
        validate_http_headers(
            Some("Bearer secret"),
            Some("http://localhost:3000"),
            Some("127.0.0.1:9090"),
            &cfg
        )
        .is_ok()
    );
}

#[test]
fn office_convert_review_mode_stages_multisheet_xlsx_and_sidecars_until_accept() {
    use raben_core::changeset::{ChangeSetManager, accept_with_journal};
    use raben_core::error::WarningCode;
    use raben_core::sheet_csv::SheetSidecar;
    use rust_xlsxwriter::{Formula, Workbook};

    let (dir, mut srv) = make_server(WritePolicy::Review, false);
    let xlsx_path = dir.path().join("book.xlsx");
    let mut wb = Workbook::new();
    let s1 = wb.add_worksheet().set_name("Summary").unwrap();
    s1.write_string(0, 0, "metric").unwrap();
    s1.write_string(0, 1, "value").unwrap();
    s1.write_string(1, 0, "total").unwrap();
    s1.write_formula(1, 1, Formula::new("=APAC!B2*2").set_result("200"))
        .unwrap();
    s1.write_formula(
        2,
        1,
        Formula::new("=WEBSERVICE(\"https://evil.test\")").set_result("0"),
    )
    .unwrap();
    let s2 = wb.add_worksheet().set_name("APAC").unwrap();
    s2.write_string(0, 0, "region").unwrap();
    s2.write_string(0, 1, "sales").unwrap();
    s2.write_string(1, 0, "Tokyo").unwrap();
    s2.write_number(1, 1, 100.0).unwrap();
    wb.save(&xlsx_path).unwrap();

    srv.handle_json_rpc(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-06-18" }
    }));

    let conv = srv
        .handle_json_rpc(json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {
                "name": "office_convert",
                "arguments": {
                    "input_path": "book.xlsx",
                    "output_path": "book.csv"
                }
            }
        }))
        .unwrap();
    assert_eq!(conv["result"]["isError"], false);
    let structured = &conv["result"]["structuredContent"];
    let warnings = structured["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w["code"] == WarningCode::W_ACTIVE_CONTENT.as_str()),
        "expected W_ACTIVE_CONTENT warning, got {warnings:?}"
    );
    let cs_id = structured["changeset_id"].as_str().unwrap();

    // Nothing must be written to the workspace tree or `.raben/meta/` before Accept.
    assert!(!dir.path().join("book.sheets").exists());
    assert!(!dir.path().join("book.workbook.json").exists());
    assert!(
        !dir.path()
            .join(".raben/meta/sheets/book.sheets/01_Summary.csv.meta.json")
            .exists()
    );

    // Accept commits all sheets, workbook manifest, and paired sidecars atomically.
    let (ws, _) = Workspace::open(dir.path(), OpenMode::Cli).unwrap();
    let mgr = ChangeSetManager::open(dir.path());
    accept_with_journal(&mgr, &ws, cs_id, None).unwrap();

    let summary_csv = dir.path().join("book.sheets/01_Summary.csv");
    let apac_csv = dir.path().join("book.sheets/02_APAC.csv");
    let manifest = dir.path().join("book.workbook.json");
    let meta = dir
        .path()
        .join(".raben/meta/sheets/book.sheets/01_Summary.csv.meta.json");

    assert!(summary_csv.exists());
    assert!(apac_csv.exists());
    assert!(manifest.exists());
    assert!(meta.exists());

    let (sc, _) = SheetSidecar::load(&meta).unwrap();
    assert_eq!(
        sc.cell_formulas.get("B2").map(String::as_str),
        Some("='02_APAC.csv'!B2 * 2")
    );
    assert!(sc.disabled_formulas.contains_key("B3"));
}
