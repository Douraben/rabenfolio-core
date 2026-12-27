//! Declarative Sheet sidecar (`.raben/meta/sheets/<path>.meta.json`) with
//! deterministic key ordering and forward-compatible schema migration (Contract 01 §2).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{ErrorCode, RabenError};
use crate::schema::{
    CURRENT_SHEET_SIDECAR_VERSION, SchemaStatus, VersionedJsonDoc, migrate_sheet_sidecar_in_memory,
    serialize_deterministic_json,
};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PrintPageConfig {
    #[serde(default)]
    pub landscape: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_to_pages_wide: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_to_pages_tall: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_header_rows: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetSidecar {
    pub version: u32,
    pub source_path: String,
    #[serde(default = "default_utf8")]
    pub encoding: String,
    #[serde(default)]
    pub has_bom: bool,
    #[serde(default = "default_lf")]
    pub line_ending: String,
    #[serde(default = "default_comma")]
    pub delimiter: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_key: Option<String>,
    #[serde(default)]
    pub cell_formulas: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cell_formula_anchors: BTreeMap<String, Value>,
    #[serde(default)]
    pub column_formulas: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub disabled_formulas: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_page: Option<PrintPageConfig>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_utf8() -> String {
    "utf-8".to_string()
}
fn default_lf() -> String {
    "lf".to_string()
}
fn default_comma() -> String {
    ",".to_string()
}

impl SheetSidecar {
    pub fn new(source_path: impl Into<String>) -> Self {
        Self {
            version: CURRENT_SHEET_SIDECAR_VERSION,
            source_path: source_path.into(),
            encoding: default_utf8(),
            has_bom: false,
            line_ending: default_lf(),
            delimiter: default_comma(),
            row_key: None,
            cell_formulas: BTreeMap::new(),
            cell_formula_anchors: BTreeMap::new(),
            column_formulas: BTreeMap::new(),
            disabled_formulas: BTreeMap::new(),
            print_page: None,
            extra: BTreeMap::new(),
        }
    }

    pub fn load(path: &Path) -> Result<(Self, SchemaStatus), RabenError> {
        let raw = std::fs::read_to_string(path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read sidecar {}: {e}", path.display()),
            )
        })?;
        Self::parse_str(&raw)
    }

    pub fn parse_str(raw: &str) -> Result<(Self, SchemaStatus), RabenError> {
        let mut doc: VersionedJsonDoc = serde_json::from_str(raw).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("invalid sidecar JSON: {e}"),
            )
        })?;
        let status = migrate_sheet_sidecar_in_memory(&mut doc);
        let value = serde_json::to_value(&doc).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("sidecar conversion failed: {e}"),
            )
        })?;
        let sidecar: Self = serde_json::from_value(value).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("sidecar deserialization failed: {e}"),
            )
        })?;
        Ok((sidecar, status))
    }

    pub fn to_deterministic_json(&self) -> Result<String, RabenError> {
        serialize_deterministic_json(self)
    }
}
