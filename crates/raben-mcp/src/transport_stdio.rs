//! Line-delimited JSON-RPC 2.0 stdio transport for `raben mcp`.

use std::io::{BufRead, Write};

use serde_json::Value;

use crate::server::McpServer;

pub fn run_stdio_loop<R: BufRead, W: Write>(
    server: &mut McpServer,
    reader: R,
    mut writer: W,
) -> std::io::Result<()> {
    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(resp) = server.handle_json_rpc(req) {
            let encoded = serde_json::to_string(&resp).unwrap_or_default();
            writeln!(writer, "{encoded}")?;
            writer.flush()?;
        }
    }
    Ok(())
}
