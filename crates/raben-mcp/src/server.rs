//! MCP JSON-RPC 2.0 server with protocol negotiation (`2025-06-18` / `2025-03-26`),
//! tool annotations, `outputSchema`/`structuredContent`, and `elicitation` guardrails.

use std::collections::HashSet;

use raben_core::changeset::ChangeSetManager;
use raben_core::error::Warning;
use raben_core::snapshot::SnapshotStore;
use raben_core::workspace::Workspace;
use serde_json::{Value, json};

use crate::{MCP_FALLBACK_PROTOCOL_VERSION, MCP_PROTOCOL_VERSION, resources, tools};

pub struct McpServer {
    pub ws: Workspace,
    pub changesets: ChangeSetManager,
    pub snapshots: SnapshotStore,
    pub startup_warnings: Vec<Warning>,
    pub negotiated_protocol: String,
    pub supports_elicitation: bool,
    pub subscribed_resources: Vec<String>,
    pub cancelled_ids: HashSet<String>,
    pub pending_notifications: Vec<Value>,
    pub actor: String,
}

fn normalize_request_id(val: &Value) -> Option<String> {
    match val {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

impl McpServer {
    pub fn new(ws: Workspace, startup_warnings: Vec<Warning>) -> Self {
        let changesets = ChangeSetManager::open(ws.root());
        let snapshots = SnapshotStore::open(ws.root());
        Self {
            ws,
            changesets,
            snapshots,
            startup_warnings,
            negotiated_protocol: MCP_PROTOCOL_VERSION.to_string(),
            supports_elicitation: false,
            subscribed_resources: Vec::new(),
            cancelled_ids: HashSet::new(),
            pending_notifications: Vec::new(),
            actor: "mcp-agent".to_string(),
        }
    }

    /// Drains queued outbound JSON-RPC notifications (e.g. `notifications/progress`).
    pub fn drain_notifications(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.pending_notifications)
    }

    /// Returns true if the given JSON-RPC request id was cancelled.
    pub fn is_cancelled(&self, id: &Value) -> bool {
        normalize_request_id(id)
            .map(|k| self.cancelled_ids.contains(&k))
            .unwrap_or(false)
    }

    /// Queues an MCP `notifications/progress` message for the given progress token.
    pub fn emit_progress(
        &mut self,
        token: &Value,
        progress: u64,
        total: Option<u64>,
        message: Option<&str>,
    ) {
        if token.is_null() {
            return;
        }
        let mut params = json!({
            "progressToken": token,
            "progress": progress,
        });
        if let Some(t) = total {
            params["total"] = json!(t);
        }
        if let Some(m) = message {
            params["message"] = json!(m);
        }
        self.pending_notifications.push(json!({
            "jsonrpc": "2.0",
            "method": "notifications/progress",
            "params": params,
        }));
    }

    /// Dispatch a single JSON-RPC 2.0 message. Returns `None` for notifications.
    pub fn handle_json_rpc(&mut self, req: Value) -> Option<Value> {
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let id = req.get("id").cloned();
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // Notifications carry no `id` and never emit a response.
        if method == "notifications/cancelled" {
            if let Some(req_id) = params.get("requestId").and_then(normalize_request_id) {
                self.cancelled_ids.insert(req_id);
            }
            return None;
        }
        if method.starts_with("notifications/") {
            return None;
        }
        let id = id.unwrap_or(Value::Null);

        let progress_token = params
            .get("_meta")
            .and_then(|m| m.get("progressToken"))
            .filter(|v| !v.is_null())
            .cloned();

        // Honor pre-queued `notifications/cancelled` before executing tool/resource calls.
        if matches!(method, "tools/call" | "resources/read")
            && let Some(id_key) = normalize_request_id(&id)
            && self.cancelled_ids.remove(&id_key)
        {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32800,
                    "message": "Request cancelled",
                    "data": { "code": "ERR_REQUEST_CANCELLED" }
                }
            }));
        }

        if let Some(token) = &progress_token {
            self.emit_progress(token, 0, Some(100), Some("started"));
        }

        let result = match method {
            "initialize" => self.handle_initialize(&params),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools::list_tools(&self.ws) })),
            "tools/call" => self.handle_tools_call(&params),
            "resources/list" => Ok(json!({ "resources": resources::list_static_resources() })),
            "resources/templates/list" => {
                Ok(json!({ "resourceTemplates": resources::list_resource_templates() }))
            }
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                resources::read_resource(self, uri)
                    .map_err(|e| (-32002, e.to_string(), Some(json!(e.to_envelope()))))
            }
            "resources/subscribe" => {
                if let Some(uri) = params.get("uri").and_then(Value::as_str)
                    && !self.subscribed_resources.iter().any(|u| u == uri)
                {
                    self.subscribed_resources.push(uri.to_string());
                }
                Ok(json!({}))
            }
            other => Err((-32601, format!("Method not found: {other}"), None)),
        };

        if let Some(token) = &progress_token {
            self.emit_progress(token, 100, Some(100), Some("completed"));
        }

        Some(match result {
            Ok(res) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": res,
            }),
            Err((code, message, data)) => {
                let mut err_obj = json!({ "code": code, "message": message });
                if let Some(d) = data {
                    err_obj["data"] = d;
                }
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": err_obj,
                })
            }
        })
    }

    fn handle_initialize(&mut self, params: &Value) -> Result<Value, (i32, String, Option<Value>)> {
        let req_proto = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(MCP_PROTOCOL_VERSION);

        if req_proto == MCP_PROTOCOL_VERSION || req_proto >= MCP_PROTOCOL_VERSION {
            self.negotiated_protocol = MCP_PROTOCOL_VERSION.to_string();
            self.supports_elicitation = params
                .get("capabilities")
                .and_then(|c| c.get("elicitation"))
                .is_some();
        } else {
            self.negotiated_protocol = MCP_FALLBACK_PROTOCOL_VERSION.to_string();
            self.supports_elicitation = false;
        }

        Ok(json!({
            "protocolVersion": self.negotiated_protocol,
            "serverInfo": {
                "name": "raben-mcp",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "subscribe": true, "listChanged": false },
            },
            "warnings": self.startup_warnings,
        }))
    }

    fn handle_tools_call(&mut self, params: &Value) -> Result<Value, (i32, String, Option<Value>)> {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        match tools::call_tool(self, name, &args) {
            Ok(payload) => {
                let text = serde_json::to_string(&payload).unwrap_or_default();
                let mut res = json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false,
                });
                if self.negotiated_protocol == MCP_PROTOCOL_VERSION {
                    res["structuredContent"] = payload;
                }
                Ok(res)
            }
            Err(tools::ToolCallError::InvalidParams(msg)) => Err((-32602, msg, None)),
            Err(tools::ToolCallError::Domain(err)) => {
                let env = serde_json::to_value(err.to_envelope()).unwrap_or_default();
                let text = serde_json::to_string(&env).unwrap_or_default();
                let mut res = json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": true,
                });
                if self.negotiated_protocol == MCP_PROTOCOL_VERSION {
                    res["structuredContent"] = env;
                }
                Ok(res)
            }
        }
    }
}
