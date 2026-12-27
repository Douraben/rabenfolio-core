//! Phase 1 minimal offline single-file `MD -> HTML` compiler (Option A).
//!
//! Embeds the SSOT-synced `./generated_tokens.css` directly from this crate directory
//! so `cargo package -p raben-core` remains 100% self-contained.

use comrak::{Options, markdown_to_html};

use crate::deck_html::sanitize::{
    STRICT_PREVIEW_CSP, scan_active_content, strip_scripts_for_preview,
};
use crate::error::{ErrorCode, RabenError, Warning};

const EMBEDDED_TOKENS_CSS: &str = include_str!("./generated_tokens.css");

/// Compile Markdown into a self-contained offline HTML document (`< 30 KB` overhead)
/// with `default-src 'none'` CSP and zero external URLs.
pub fn build_minimal_offline_html(
    md: &str,
    theme_id: &str,
) -> Result<(String, Vec<Warning>), RabenError> {
    let mut opts = Options::default();
    opts.extension.strikethrough = true;
    opts.extension.table = true;
    opts.extension.tasklist = true;
    opts.extension.footnotes = true;
    opts.extension.autolink = true;
    opts.render.r#unsafe = false;

    let body_html = markdown_to_html(md, &opts);
    let warnings = scan_active_content(&body_html);
    let safe_body = strip_scripts_for_preview(&body_html).replace(
        &format!(r#"<meta http-equiv="Content-Security-Policy" content="{STRICT_PREVIEW_CSP}">"#),
        "",
    );

    let theme_attr = if theme_id.trim().is_empty() {
        "lapis-sand"
    } else {
        theme_id.trim()
    };

    let doc = format!(
        r#"<!doctype html>
<html lang="en" data-rf-theme="{theme_attr}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="{STRICT_PREVIEW_CSP}">
<title>RabenFolio Document</title>
<style>
{EMBEDDED_TOKENS_CSS}
body {{
  margin: 0 auto;
  max-width: 780px;
  padding: 2rem 1.5rem;
  background: var(--rf-bg-canvas);
  color: var(--rf-text-primary);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans Tibetan", sans-serif;
  line-height: 1.7;
}}
table {{ border-collapse: collapse; width: 100%; margin: 1rem 0; }}
th, td {{ border: 1px solid var(--rf-border-subtle); padding: 0.45rem 0.65rem; text-align: start; }}
</style>
</head>
<body>
<main class="rf-doc">
{safe_body}
</main>
</body>
</html>
"#
    );

    Ok((doc, warnings))
}

/// Phase 1 PDF export placeholder reusing stable `ERR_PDF_BROWSER_NOT_FOUND` (no new error code).
pub fn export_pdf_phase1_placeholder() -> RabenError {
    RabenError::new(
        ErrorCode::ERR_PDF_BROWSER_NOT_FOUND,
        "PDF export pipeline (Typst Doc/Sheet and offline Chromium Deck) is scheduled for Phase 1.5",
    )
    .with_detail("phase", "1.5")
}
