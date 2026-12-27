//! Headless, zero-GUI Rust core engine for RabenFolio.
//!
//! Public APIs stay synchronous and FFI-friendly; `doc_md` and `formula` modules
//! compile cleanly under `wasm32-unknown-unknown --no-default-features --features doc_md,formula`.

pub mod error;
pub mod schema;
pub mod tools;

#[cfg(feature = "doc_md")]
pub mod doc_md;

#[cfg(feature = "formula")]
pub mod formula;

#[cfg(feature = "full")]
pub mod changeset;
#[cfg(feature = "full")]
pub mod compat_io;
#[cfg(feature = "deck_html")]
pub mod deck_html;
#[cfg(feature = "full")]
pub mod pipeline;
#[cfg(any(feature = "full", feature = "csv_sniffer"))]
pub mod sheet_csv;
#[cfg(feature = "full")]
pub mod snapshot;
#[cfg(feature = "full")]
pub mod workspace;

/// Context passed to optional host-injected extension traits.
///
/// `raben-core` contains zero license checks and zero watermark logic.
#[derive(Debug, Clone, Default)]
pub struct ExportContext {
    pub theme_id: String,
    pub format: String,
}

/// Extension point for desktop/commercial theme packages (injected by `apps/desktop`).
pub trait ThemeProvider: Send + Sync {
    fn resolve_theme_css(&self, _theme_id: &str) -> Option<String> {
        None
    }
}

/// Extension point for commercial Brand Kit resolution (ADR-0011).
pub trait BrandProvider: Send + Sync {
    fn resolve_brand_json(&self, _ctx: &ExportContext) -> Option<serde_json::Value> {
        None
    }
}

/// Extension point for post-export delivery pipelines (injected by `apps/desktop`).
pub trait DeliveryHook: Send + Sync {
    fn after_export(&self, _ctx: &ExportContext, _output_path: &str) {}
}

/// Default open-source no-op provider implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopProvider;

impl ThemeProvider for NoopProvider {}
impl BrandProvider for NoopProvider {}
impl DeliveryHook for NoopProvider {}
