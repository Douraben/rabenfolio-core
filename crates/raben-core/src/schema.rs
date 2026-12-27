//! Schema versioning, forward-compatible unknown-field preservation, in-memory
//! migration, and deterministic JSON serialization (Contract 04 §4).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{ErrorCode, RabenError};

pub const CURRENT_SHEET_SIDECAR_VERSION: u32 = 1;
pub const CURRENT_COMMENT_DOC_VERSION: u32 = 1;
pub const CURRENT_WORKSPACE_CONFIG_VERSION: u32 = 1;

/// Outcome of inspecting a persisted document's integer `version` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaStatus {
    Current,
    MigratedInMemory { from: u32, to: u32 },
    ReadOnlyHigherVersion { found: u32, supported: u32 },
}

impl SchemaStatus {
    pub const fn is_read_only(self) -> bool {
        matches!(self, Self::ReadOnlyHigherVersion { .. })
    }
}

pub struct SchemaGuard;

impl SchemaGuard {
    pub const fn check(found_version: u32, supported_version: u32) -> SchemaStatus {
        if found_version == supported_version {
            SchemaStatus::Current
        } else if found_version < supported_version {
            SchemaStatus::MigratedInMemory {
                from: found_version,
                to: supported_version,
            }
        } else {
            SchemaStatus::ReadOnlyHigherVersion {
                found: found_version,
                supported: supported_version,
            }
        }
    }
}

/// Generic versioned JSON container that preserves all unknown fields with deterministic key order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionedJsonDoc {
    pub version: u32,
    #[serde(flatten)]
    pub fields: BTreeMap<String, Value>,
}

/// Recursively sort all JSON object keys so committed sidecars produce minimal Git diffs.
pub fn canonicalize_json_value(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in map {
                sorted.insert(k, canonicalize_json_value(v));
            }
            let mut out = Map::with_capacity(sorted.len());
            for (k, v) in sorted {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        Value::Array(items) => {
            Value::Array(items.into_iter().map(canonicalize_json_value).collect())
        }
        other => other,
    }
}

/// Serialize any value as deterministic, 2-space indented JSON with a trailing newline.
pub fn serialize_deterministic_json<T: Serialize>(value: &T) -> Result<String, RabenError> {
    let raw = serde_json::to_value(value).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_TOO_LARGE,
            format!("failed to serialize JSON: {e}"),
        )
    })?;
    let sorted = canonicalize_json_value(raw);
    let mut rendered = serde_json::to_string_pretty(&sorted).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_TOO_LARGE,
            format!("failed to format JSON: {e}"),
        )
    })?;
    rendered.push('\n');
    Ok(rendered)
}

/// Migrate a Sheet sidecar document forward in memory without touching disk.
///
/// Legacy `v0` `derived_columns[].expr_sql` fields are renamed to `legacy_expr_sql`
/// while all unknown fields are preserved intact.
pub fn migrate_sheet_sidecar_in_memory(doc: &mut VersionedJsonDoc) -> SchemaStatus {
    let status = SchemaGuard::check(doc.version, CURRENT_SHEET_SIDECAR_VERSION);
    if let SchemaStatus::MigratedInMemory { .. } = status {
        if let Some(Value::Array(cols)) = doc.fields.get_mut("derived_columns") {
            for col in cols.iter_mut() {
                if let Value::Object(obj) = col
                    && let Some(expr) = obj.remove("expr_sql")
                {
                    obj.entry("legacy_expr_sql".to_string()).or_insert(expr);
                }
            }
        }
        doc.version = CURRENT_SHEET_SIDECAR_VERSION;
    }
    status
}

/// Migrate a Markdown comments document forward in memory without touching disk.
///
/// Legacy `v0` `comments[].anchor.quote` fields are mapped to W3C `anchor.exact`
/// (`TextQuoteSelector`) while preserving all unknown fields.
pub fn migrate_comment_doc_in_memory(doc: &mut VersionedJsonDoc) -> SchemaStatus {
    let status = SchemaGuard::check(doc.version, CURRENT_COMMENT_DOC_VERSION);
    if let SchemaStatus::MigratedInMemory { .. } = status {
        if let Some(Value::Array(comments)) = doc.fields.get_mut("comments") {
            for comment in comments.iter_mut() {
                if let Value::Object(obj) = comment
                    && let Some(Value::Object(anchor)) = obj.get_mut("anchor")
                    && let Some(quote) = anchor.remove("quote")
                {
                    anchor.entry("exact".to_string()).or_insert(quote);
                    anchor
                        .entry("type".to_string())
                        .or_insert_with(|| Value::String("TextQuoteSelector".to_string()));
                }
            }
        }
        doc.version = CURRENT_COMMENT_DOC_VERSION;
    }
    status
}
