//! Stable machine error codes (27), warning codes (7), and unified error envelope
//! defined in Contract 02 §2.2 and §3.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

/// All 27 stable English error codes shared across `raben-core`, `raben-cli`, and `raben-mcp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(non_camel_case_types)]
pub enum ErrorCode {
    ERR_PATH_ESCAPE,
    ERR_FILE_NOT_FOUND,
    ERR_FILE_TOO_LARGE,
    ERR_WRITE_MODE_READONLY,
    ERR_SECTION_NOT_FOUND,
    ERR_SQL_READONLY_VIOLATION,
    ERR_SQL_TIMEOUT,
    ERR_SQL_SYNTAX,
    ERR_FORMULA_CYCLE,
    ERR_FORMULA_SYNTAX,
    ERR_CHANGESET_NOT_FOUND,
    ERR_CHANGESET_STALE,
    ERR_CHANGESET_NOT_PENDING,
    ERR_IPC_UNAUTHORIZED,
    ERR_PDF_BROWSER_NOT_FOUND,
    ERR_ENCODING_DECODE_FAILED,
    ERR_SQL_FORBIDDEN_CONSTRUCT,
    ERR_SECTION_CONFLICT,
    ERR_FILE_EXISTS,
    ERR_WORKSPACE_LOCKED,
    ERR_CHANGESET_REV_CONFLICT,
    ERR_CHANGESET_BLOB_INVALIDATED,
    ERR_CHANGESET_ACTOR_MISMATCH,
    ERR_HTTP_ORIGIN_FORBIDDEN,
    ERR_MERMAID_RENDERER_UNAVAILABLE,
    ERR_CHANGESET_DEPENDENT_STALE,
    ERR_TYPST_SANDBOX_VIOLATION,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 27] = [
        Self::ERR_PATH_ESCAPE,
        Self::ERR_FILE_NOT_FOUND,
        Self::ERR_FILE_TOO_LARGE,
        Self::ERR_WRITE_MODE_READONLY,
        Self::ERR_SECTION_NOT_FOUND,
        Self::ERR_SQL_READONLY_VIOLATION,
        Self::ERR_SQL_TIMEOUT,
        Self::ERR_SQL_SYNTAX,
        Self::ERR_FORMULA_CYCLE,
        Self::ERR_FORMULA_SYNTAX,
        Self::ERR_CHANGESET_NOT_FOUND,
        Self::ERR_CHANGESET_STALE,
        Self::ERR_CHANGESET_NOT_PENDING,
        Self::ERR_IPC_UNAUTHORIZED,
        Self::ERR_PDF_BROWSER_NOT_FOUND,
        Self::ERR_ENCODING_DECODE_FAILED,
        Self::ERR_SQL_FORBIDDEN_CONSTRUCT,
        Self::ERR_SECTION_CONFLICT,
        Self::ERR_FILE_EXISTS,
        Self::ERR_WORKSPACE_LOCKED,
        Self::ERR_CHANGESET_REV_CONFLICT,
        Self::ERR_CHANGESET_BLOB_INVALIDATED,
        Self::ERR_CHANGESET_ACTOR_MISMATCH,
        Self::ERR_HTTP_ORIGIN_FORBIDDEN,
        Self::ERR_MERMAID_RENDERER_UNAVAILABLE,
        Self::ERR_CHANGESET_DEPENDENT_STALE,
        Self::ERR_TYPST_SANDBOX_VIOLATION,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ERR_PATH_ESCAPE => "ERR_PATH_ESCAPE",
            Self::ERR_FILE_NOT_FOUND => "ERR_FILE_NOT_FOUND",
            Self::ERR_FILE_TOO_LARGE => "ERR_FILE_TOO_LARGE",
            Self::ERR_WRITE_MODE_READONLY => "ERR_WRITE_MODE_READONLY",
            Self::ERR_SECTION_NOT_FOUND => "ERR_SECTION_NOT_FOUND",
            Self::ERR_SQL_READONLY_VIOLATION => "ERR_SQL_READONLY_VIOLATION",
            Self::ERR_SQL_TIMEOUT => "ERR_SQL_TIMEOUT",
            Self::ERR_SQL_SYNTAX => "ERR_SQL_SYNTAX",
            Self::ERR_FORMULA_CYCLE => "ERR_FORMULA_CYCLE",
            Self::ERR_FORMULA_SYNTAX => "ERR_FORMULA_SYNTAX",
            Self::ERR_CHANGESET_NOT_FOUND => "ERR_CHANGESET_NOT_FOUND",
            Self::ERR_CHANGESET_STALE => "ERR_CHANGESET_STALE",
            Self::ERR_CHANGESET_NOT_PENDING => "ERR_CHANGESET_NOT_PENDING",
            Self::ERR_IPC_UNAUTHORIZED => "ERR_IPC_UNAUTHORIZED",
            Self::ERR_PDF_BROWSER_NOT_FOUND => "ERR_PDF_BROWSER_NOT_FOUND",
            Self::ERR_ENCODING_DECODE_FAILED => "ERR_ENCODING_DECODE_FAILED",
            Self::ERR_SQL_FORBIDDEN_CONSTRUCT => "ERR_SQL_FORBIDDEN_CONSTRUCT",
            Self::ERR_SECTION_CONFLICT => "ERR_SECTION_CONFLICT",
            Self::ERR_FILE_EXISTS => "ERR_FILE_EXISTS",
            Self::ERR_WORKSPACE_LOCKED => "ERR_WORKSPACE_LOCKED",
            Self::ERR_CHANGESET_REV_CONFLICT => "ERR_CHANGESET_REV_CONFLICT",
            Self::ERR_CHANGESET_BLOB_INVALIDATED => "ERR_CHANGESET_BLOB_INVALIDATED",
            Self::ERR_CHANGESET_ACTOR_MISMATCH => "ERR_CHANGESET_ACTOR_MISMATCH",
            Self::ERR_HTTP_ORIGIN_FORBIDDEN => "ERR_HTTP_ORIGIN_FORBIDDEN",
            Self::ERR_MERMAID_RENDERER_UNAVAILABLE => "ERR_MERMAID_RENDERER_UNAVAILABLE",
            Self::ERR_CHANGESET_DEPENDENT_STALE => "ERR_CHANGESET_DEPENDENT_STALE",
            Self::ERR_TYPST_SANDBOX_VIOLATION => "ERR_TYPST_SANDBOX_VIOLATION",
        }
    }

    pub const fn retryable(self) -> bool {
        matches!(
            self,
            Self::ERR_SQL_TIMEOUT | Self::ERR_WORKSPACE_LOCKED | Self::ERR_CHANGESET_REV_CONFLICT
        )
    }

    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::ERR_PATH_ESCAPE => "err.path_escape",
            Self::ERR_FILE_NOT_FOUND => "err.file_not_found",
            Self::ERR_FILE_TOO_LARGE => "err.file_too_large",
            Self::ERR_WRITE_MODE_READONLY => "err.readonly",
            Self::ERR_SECTION_NOT_FOUND => "err.section_not_found",
            Self::ERR_SQL_READONLY_VIOLATION => "err.sql_readonly",
            Self::ERR_SQL_TIMEOUT => "err.sql_timeout",
            Self::ERR_SQL_SYNTAX => "err.sql_syntax",
            Self::ERR_FORMULA_CYCLE => "err.formula_cycle",
            Self::ERR_FORMULA_SYNTAX => "err.formula_syntax",
            Self::ERR_CHANGESET_NOT_FOUND => "err.changeset_not_found",
            Self::ERR_CHANGESET_STALE => "err.changeset_stale",
            Self::ERR_CHANGESET_NOT_PENDING => "err.changeset_not_pending",
            Self::ERR_IPC_UNAUTHORIZED => "err.ipc_unauthorized",
            Self::ERR_PDF_BROWSER_NOT_FOUND => "err.pdf_browser_missing",
            Self::ERR_ENCODING_DECODE_FAILED => "err.encoding_decode",
            Self::ERR_SQL_FORBIDDEN_CONSTRUCT => "err.sql_forbidden",
            Self::ERR_SECTION_CONFLICT => "err.section_conflict",
            Self::ERR_FILE_EXISTS => "err.file_exists",
            Self::ERR_WORKSPACE_LOCKED => "err.workspace_locked",
            Self::ERR_CHANGESET_REV_CONFLICT => "err.changeset_rev_conflict",
            Self::ERR_CHANGESET_BLOB_INVALIDATED => "err.changeset_blob_invalidated",
            Self::ERR_CHANGESET_ACTOR_MISMATCH => "err.changeset_actor_mismatch",
            Self::ERR_HTTP_ORIGIN_FORBIDDEN => "err.http_origin",
            Self::ERR_MERMAID_RENDERER_UNAVAILABLE => "err.mermaid_renderer",
            Self::ERR_CHANGESET_DEPENDENT_STALE => "err.changeset_dependent_stale",
            Self::ERR_TYPST_SANDBOX_VIOLATION => "err.typst_sandbox",
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// All 7 non-fatal warning codes returned in `warnings[]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(non_camel_case_types)]
pub enum WarningCode {
    W_ACTIVE_CONTENT,
    W_MERMAID_NOT_RENDERED,
    W_FORMULA_FALLBACK_SVG,
    W_FORMULA_DEPENDENT_STALE,
    W_RAW_HTML_DEGRADED,
    W_UNTRUSTED_AUTO_POLICY_DOWNGRADED,
    W_UNTRUSTED_MOUNT_IGNORED,
}

impl WarningCode {
    pub const ALL: [WarningCode; 7] = [
        Self::W_ACTIVE_CONTENT,
        Self::W_MERMAID_NOT_RENDERED,
        Self::W_FORMULA_FALLBACK_SVG,
        Self::W_FORMULA_DEPENDENT_STALE,
        Self::W_RAW_HTML_DEGRADED,
        Self::W_UNTRUSTED_AUTO_POLICY_DOWNGRADED,
        Self::W_UNTRUSTED_MOUNT_IGNORED,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::W_ACTIVE_CONTENT => "W_ACTIVE_CONTENT",
            Self::W_MERMAID_NOT_RENDERED => "W_MERMAID_NOT_RENDERED",
            Self::W_FORMULA_FALLBACK_SVG => "W_FORMULA_FALLBACK_SVG",
            Self::W_FORMULA_DEPENDENT_STALE => "W_FORMULA_DEPENDENT_STALE",
            Self::W_RAW_HTML_DEGRADED => "W_RAW_HTML_DEGRADED",
            Self::W_UNTRUSTED_AUTO_POLICY_DOWNGRADED => "W_UNTRUSTED_AUTO_POLICY_DOWNGRADED",
            Self::W_UNTRUSTED_MOUNT_IGNORED => "W_UNTRUSTED_MOUNT_IGNORED",
        }
    }
}

impl std::fmt::Display for WarningCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Core domain error carrying a stable code, English message, and structured details.
#[derive(Debug, Clone, Error)]
#[error("{code}: {message}")]
pub struct RabenError {
    pub code: ErrorCode,
    pub message: String,
    pub details: Map<String, Value>,
}

impl RabenError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: Map::new(),
        }
    }

    pub fn with_detail(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.details.insert(key.into(), value.into());
        self
    }

    pub fn to_envelope(&self) -> ErrorEnvelope {
        ErrorEnvelope {
            ok: false,
            error: ErrorBody {
                code: self.code,
                message: self.message.clone(),
                retryable: self.code.retryable(),
                details: self.details.clone(),
            },
        }
    }
}

/// Non-fatal warning entry attached to successful responses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    pub code: WarningCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub details: Map<String, Value>,
}

impl Warning {
    pub fn new(code: WarningCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: Map::new(),
        }
    }

    pub fn with_detail(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.details.insert(key.into(), value.into());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: ErrorCode,
    pub message: String,
    pub retryable: bool,
    pub details: Map<String, Value>,
}

/// Unified JSON error response envelope (Contract 02 §2.2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorEnvelope {
    pub ok: bool,
    pub error: ErrorBody,
}
