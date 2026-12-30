use std::fs;
use std::io::Cursor;

use raben_core::workspace::{OpenMode, Workspace};
use raben_mcp::server::McpServer;
use raben_mcp::transport_stdio::run_stdio_loop;
use serde_json::{Value, json};
use tempfile::TempDir;

fn setup_server() -> (TempDir, McpServer) {
    let tmp = TempDir::new().expect("tempdir");
    fs::create_dir_all(tmp.path().join(".raben")).unwrap();
    fs::write(
        tmp.path().join(".raben/workspace.toml"),
        "[workspace]\nname = \"notif-test\"\n[policy]\nwrite_mode = \"review\"\n",
    )
    .unwrap();
    fs::write(tmp.path().join("README.md"), "# Hello\n").unwrap();
    let (ws, warnings) = Workspace::open(tmp.path(), OpenMode::Cli).expect("open ws");
    (tmp, McpServer::new(ws, warnings))
}

#[test]
fn cancelled_notification_aborts_string_and_numeric_requests() {
    let (_tmp, mut server) = setup_server();

    // Cancel string id before calling tools/call.
    assert!(
        server
            .handle_json_rpc(json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": { "requestId": "req-str-1", "reason": "user abort" }
            }))
            .is_none()
    );

    let resp = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": "req-str-1",
            "method": "tools/call",
            "params": { "name": "workspace_list_files", "arguments": {} }
        }))
        .expect("response");
    assert_eq!(resp["error"]["code"], -32800);
    assert_eq!(resp["error"]["data"]["code"], "ERR_REQUEST_CANCELLED");

    // Cancel numeric id before calling resources/read.
    assert!(
        server
            .handle_json_rpc(json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": { "requestId": 42 }
            }))
            .is_none()
    );
    let resp_num = server
        .handle_json_rpc(json!({
            "jsonrpc": "2.0",
            "id": 42,
            "method": "resources/read",
            "params": { "uri": "raben://workspace/manifest" }
        }))
        .expect("response");
    assert_eq!(resp_num["error"]["code"], -32800);
    assert_eq!(resp_num["error"]["data"]["code"], "ERR_REQUEST_CANCELLED");
}

#[test]
fn stdio_emits_progress_notifications_before_response() {
    let (_tmp, mut server) = setup_server();
    let req = json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "workspace_list_files",
            "arguments": {},
            "_meta": { "progressToken": "tok-abc" }
        }
    });
    let input = format!("{}\n", serde_json::to_string(&req).unwrap());
    let mut output = Vec::new();
    run_stdio_loop(&mut server, Cursor::new(input), &mut output).expect("stdio ok");

    let text = String::from_utf8(output).expect("utf8");
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).expect("valid json line"))
        .collect();
    assert_eq!(
        lines.len(),
        3,
        "expected start progress, end progress, response"
    );
    assert_eq!(lines[0]["method"], "notifications/progress");
    assert_eq!(lines[0]["params"]["progressToken"], "tok-abc");
    assert_eq!(lines[0]["params"]["progress"], 0);
    assert_eq!(lines[0]["params"]["total"], 100);
    assert_eq!(lines[1]["method"], "notifications/progress");
    assert_eq!(lines[1]["params"]["progress"], 100);
    assert_eq!(lines[2]["id"], 7);
    assert_eq!(lines[2]["result"]["isError"], false);
}
