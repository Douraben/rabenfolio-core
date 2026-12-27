//! MCP static resources (2) and RFC 6570 dynamic resource templates (3)
//! including unconditional zero-script `preview/{op_id}` (Contract 02 §2.1).

use raben_core::deck_html::strip_scripts_for_preview;
use raben_core::doc_md::md_get_outline;
use raben_core::error::{ErrorCode, RabenError};
use raben_core::sheet_csv::{AnalysisEngine, PolarsAnalysisEngine};
use raben_core::workspace::search::{MAX_LIST_ENTRIES, workspace_list_files};
use serde_json::{Value, json};

use crate::server::McpServer;

pub fn list_static_resources() -> Vec<Value> {
    vec![
        json!({
            "uri": "raben://workspace/tree",
            "name": "Workspace File Tree",
            "mimeType": "application/json",
        }),
        json!({
            "uri": "raben://changesets/pending",
            "name": "Pending ChangeSets",
            "mimeType": "application/json",
        }),
    ]
}

pub fn list_resource_templates() -> Vec<Value> {
    vec![
        json!({
            "uriTemplate": "raben://doc/{+path}/outline",
            "name": "Markdown Outline",
            "mimeType": "application/json",
        }),
        json!({
            "uriTemplate": "raben://sheet/{+path}/profile",
            "name": "CSV Profile (Zero-PII aware)",
            "mimeType": "application/json",
        }),
        json!({
            "uriTemplate": "raben://changeset/{id}/preview/{op_id}",
            "name": "Sanitized Staged HTML Preview",
            "mimeType": "text/html",
        }),
    ]
}

pub fn read_resource(server: &McpServer, uri: &str) -> Result<Value, RabenError> {
    if uri == "raben://workspace/tree" {
        let tree = workspace_list_files(&server.ws, None, None, MAX_LIST_ENTRIES)?;
        let text = serde_json::to_string(&tree).unwrap_or_default();
        return Ok(json!({
            "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }]
        }));
    }
    if uri == "raben://changesets/pending" {
        let pending = server.changesets.list_pending();
        let text = serde_json::to_string(&pending).unwrap_or_default();
        return Ok(json!({
            "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }]
        }));
    }
    if let Some(rest) = uri.strip_prefix("raben://doc/")
        && let Some(path) = rest.strip_suffix("/outline")
    {
        let resolved = server.ws.resolve_read(path)?;
        let md = std::fs::read_to_string(resolved.as_path()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("cannot read doc {path}: {e}"),
            )
        })?;
        let outline = md_get_outline(&md);
        let text = serde_json::to_string(&outline).unwrap_or_default();
        return Ok(json!({
            "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }]
        }));
    }
    if let Some(rest) = uri.strip_prefix("raben://sheet/")
        && let Some(path) = rest.strip_suffix("/profile")
    {
        let resolved = server.ws.resolve_read(path)?;
        let profile = PolarsAnalysisEngine.profile(
            resolved.as_path(),
            &server.ws.config().locale,
            5,
            &server.ws.config().privacy,
        )?;
        let text = serde_json::to_string(&profile).unwrap_or_default();
        return Ok(json!({
            "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }]
        }));
    }
    if let Some(rest) = uri.strip_prefix("raben://changeset/")
        && let Some((cs_id, op_id)) = rest.split_once("/preview/")
    {
        let cs = server.changesets.get_status(cs_id)?;
        let op = cs
            .operations
            .iter()
            .find(|o| o.op_id == op_id)
            .ok_or_else(|| {
                RabenError::new(
                    ErrorCode::ERR_FILE_NOT_FOUND,
                    format!("operation {op_id} not found in changeset {cs_id}"),
                )
            })?;
        let raw_html = op.content.as_deref().unwrap_or("");
        // Unconditionally strip scripts and enforce `default-src 'none'` CSP.
        let safe_html = strip_scripts_for_preview(raw_html);
        return Ok(json!({
            "contents": [{ "uri": uri, "mimeType": "text/html", "text": safe_html }]
        }));
    }

    Err(RabenError::new(
        ErrorCode::ERR_FILE_NOT_FOUND,
        format!("unknown resource URI: {uri}"),
    ))
}
