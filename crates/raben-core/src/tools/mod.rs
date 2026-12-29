//! Unified `ToolRegistry` shared between `raben-mcp` (`tools/list`) and
//! `raben-cli` (`raben --schema`), guaranteeing zero drift (Contract 02 §2).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{ErrorCode, WarningCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAnnotations {
    #[serde(rename = "readOnlyHint")]
    pub read_only_hint: bool,
    #[serde(rename = "destructiveHint")]
    pub destructive_hint: bool,
    #[serde(rename = "openWorldHint")]
    pub open_world_hint: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub is_write: bool,
    pub annotations: ToolAnnotations,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    #[serde(rename = "outputSchema")]
    pub output_schema: Value,
}

impl ToolSpec {
    fn readonly(name: &'static str, description: &'static str, input_schema: Value) -> Self {
        Self {
            name,
            description,
            is_write: false,
            annotations: ToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                open_world_hint: false,
            },
            input_schema,
            output_schema: json!({
                "type": "object",
                "properties": {
                    "ok": { "type": "boolean" },
                    "warnings": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["ok"]
            }),
        }
    }

    fn write(name: &'static str, description: &'static str, input_schema: Value) -> Self {
        Self {
            name,
            description,
            is_write: true,
            annotations: ToolAnnotations {
                read_only_hint: false,
                destructive_hint: false,
                open_world_hint: false,
            },
            input_schema,
            output_schema: json!({
                "type": "object",
                "properties": {
                    "ok": { "type": "boolean" },
                    "changeset_id": { "type": "string" },
                    "op_id": { "type": "string" },
                    "status": { "type": "string" },
                    "warnings": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["ok"]
            }),
        }
    }
}

/// Canonical registry of all 16 RabenFolio MCP tools.
#[derive(Debug, Clone)]
pub struct ToolRegistry {
    tools: Vec<ToolSpec>,
}

impl ToolRegistry {
    pub fn builtin() -> Self {
        let tools = vec![
            ToolSpec::readonly(
                "workspace_list_files",
                "List workspace files and authorized read-only @mount paths (max 500 entries).",
                json!({
                    "type": "object",
                    "properties": {
                        "subpath": { "type": "string" },
                        "extensions": { "type": "array", "items": { "type": "string" } },
                        "max_entries": { "type": "integer", "default": 200, "maximum": 500 }
                    }
                }),
            ),
            ToolSpec::readonly(
                "workspace_search",
                "Search text content and CSV column names (max 50 hits / 16 KB).",
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "scope": { "type": "string" },
                        "max_hits": { "type": "integer", "default": 20, "maximum": 50 }
                    },
                    "required": ["query"]
                }),
            ),
            ToolSpec::readonly(
                "workspace_list_snapshots",
                "List local content-addressed snapshots with paired meta_blake3 digests (max 100).",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "limit": { "type": "integer", "default": 20, "maximum": 100 }
                    }
                }),
            ),
            ToolSpec::write(
                "workspace_propose_file",
                "Propose creating or replacing a .md/.csv/.html file (protected control paths blocked).",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" },
                        "overwrite": { "type": "boolean", "default": false },
                        "changeset_id": { "type": "string" },
                        "summary": { "type": "string" }
                    },
                    "required": ["path", "content"]
                }),
            ),
            ToolSpec::readonly(
                "md_get_outline",
                "Return Markdown section tree with LF-normalized section_sha digests.",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["path"]
                }),
            ),
            ToolSpec::readonly(
                "md_read_section",
                "Read a Markdown section slice (hard cap 64 KB).",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "section_id": { "type": "string" },
                        "offset": { "type": "integer", "default": 0 },
                        "max_bytes": { "type": "integer", "default": 32768, "maximum": 65536 },
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["path", "section_id"]
                }),
            ),
            ToolSpec::write(
                "md_propose_patch",
                "Propose a section-level Markdown patch with expected_section_sha conflict check.",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "section_id": { "type": "string" },
                        "mode": { "type": "string", "enum": ["replace", "insert_before", "insert_after", "delete"] },
                        "content": { "type": "string" },
                        "expected_section_sha": { "type": "string" },
                        "changeset_id": { "type": "string" },
                        "summary": { "type": "string" }
                    },
                    "required": ["path", "section_id", "mode"]
                }),
            ),
            ToolSpec::readonly(
                "csv_profile",
                "Profile CSV schema, null rates, quantiles, and sidecar formulas (Zero-PII aware).",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "sample_rows": { "type": "integer", "default": 5, "maximum": 20 },
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["path"]
                }),
            ),
            ToolSpec::readonly(
                "csv_query_sql",
                "Run a sandboxed read-only SQL query with typed $param binding (max 1000 rows / 64 KB).",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "sql": { "type": "string" },
                        "tables": { "type": "object" },
                        "params": { "type": "object" },
                        "limit": { "type": "integer", "default": 100, "maximum": 1000 },
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["path", "sql"]
                }),
            ),
            ToolSpec::write(
                "csv_propose_transform",
                "Propose a CSV transform via sql, cell_formulas, or column_formula.",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "transform": { "type": "object" },
                        "output_path": { "type": "string" },
                        "recalculate_volatile": { "type": "boolean", "default": false },
                        "changeset_id": { "type": "string" },
                        "summary": { "type": "string" }
                    },
                    "required": ["path", "transform"]
                }),
            ),
            ToolSpec::write(
                "office_convert",
                "Convert .xlsx to .csv (Phase 1 values-only; formula round-trip in Phase 1.5).",
                json!({
                    "type": "object",
                    "properties": {
                        "input_path": { "type": "string" },
                        "output_path": { "type": "string" },
                        "sheet": { "type": "string" },
                        "bom": { "type": "boolean", "default": false },
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["input_path", "output_path"]
                }),
            ),
            ToolSpec::readonly(
                "html_inspect_dom",
                "Inspect semantic HTML DOM tree and data-raben-block nodes (max depth 6 / 400 nodes).",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "selector": { "type": "string" },
                        "max_depth": { "type": "integer", "default": 4, "maximum": 6 },
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["path"]
                }),
            ),
            ToolSpec::write(
                "html_propose_patch",
                "Propose a targeted HTML patch by data-raben-block or CSS selector.",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "target": { "type": "object" },
                        "html": { "type": "string" },
                        "changeset_id": { "type": "string" },
                        "summary": { "type": "string" }
                    },
                    "required": ["path", "target", "html"]
                }),
            ),
            ToolSpec::write(
                "deck_build_and_export",
                "Build offline single-file HTML (Phase 1) or PDF (Phase 1.5) from MD+CSV sources.",
                json!({
                    "type": "object",
                    "properties": {
                        "input_path": { "type": "string" },
                        "output_path": { "type": "string" },
                        "format": { "type": "string", "enum": ["html", "pdf"] },
                        "theme": { "type": "string" },
                        "paper": { "type": "string" },
                        "params": { "type": "object" },
                        "reproducible": { "type": "boolean", "default": false },
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["input_path", "output_path", "format"]
                }),
            ),
            ToolSpec::readonly(
                "deck_render_preview",
                "Render a read-only SVG page/slide preview for Doc (.md), Sheet (.csv), or Deck (.html) via typst-svg or sanitized deck SVG.",
                json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "page_index": { "type": "integer", "minimum": 0, "default": 0 },
                        "theme": { "type": "string", "default": "lapis-sand" }
                    },
                    "required": ["path"]
                }),
            ),
            ToolSpec::readonly(
                "changeset_get_status",
                "Return ChangeSet status, rev, conflicts, invalidated blobs, and operation summaries.",
                json!({
                    "type": "object",
                    "properties": {
                        "changeset_id": { "type": "string" }
                    },
                    "required": ["changeset_id"]
                }),
            ),
            ToolSpec::write(
                "changeset_discard",
                "Discard a pending ChangeSet created by the same actor.",
                json!({
                    "type": "object",
                    "properties": {
                        "changeset_id": { "type": "string" },
                        "reason": { "type": "string" }
                    },
                    "required": ["changeset_id"]
                }),
            ),
        ];

        Self { tools }
    }

    pub fn all(&self) -> &[ToolSpec] {
        &self.tools
    }

    pub fn get(&self, name: &str) -> Option<&ToolSpec> {
        self.tools.iter().find(|t| t.name == name)
    }

    /// Return tools exposed under the given write policy.
    ///
    /// In `readonly` mode write tools are omitted entirely; in trusted `auto` mode
    /// write tools carry `destructiveHint: true` (Contract 02 §2.1.1).
    pub fn tools_for_policy(&self, readonly: bool, auto_mode: bool) -> Vec<ToolSpec> {
        self.tools
            .iter()
            .filter(|t| !readonly || !t.is_write)
            .cloned()
            .map(|mut t| {
                if t.is_write && auto_mode {
                    t.annotations.destructive_hint = true;
                }
                t
            })
            .collect()
    }

    /// Export machine-introspection JSON for `raben --schema [subcommand]`.
    pub fn export_cli_schema(&self, filter: Option<&str>) -> Value {
        let tools: Vec<&ToolSpec> = match filter {
            Some(name) => self.tools.iter().filter(|t| t.name == name).collect(),
            None => self.tools.iter().collect(),
        };
        let error_codes: Vec<Value> = ErrorCode::ALL
            .iter()
            .map(|c| {
                json!({
                    "code": c.as_str(),
                    "retryable": c.retryable(),
                    "i18n_key": c.i18n_key(),
                })
            })
            .collect();
        let warning_codes: Vec<&'static str> =
            WarningCode::ALL.iter().map(|w| w.as_str()).collect();

        json!({
            "schema_version": 1,
            "mcp_contract_version": "1.0.0",
            "supported_mcp_protocols": ["2025-06-18", "2025-03-26"],
            "tools": tools,
            "error_codes": error_codes,
            "warning_codes": warning_codes,
        })
    }
}
