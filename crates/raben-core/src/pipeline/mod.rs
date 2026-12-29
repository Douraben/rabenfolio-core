//! Offline document compilation pipeline: minimal HTML, full `raben-view` delivery HTML
//! with `data-raben-cite` lineage, and embedded sandboxed Typst PDF engine (Phase 1.5).

pub mod delivery;
pub mod html_minimal;
pub mod lineage;
pub mod raben_view;
pub mod typst_pdf;

pub use delivery::{
    DeliveryHtmlOptions, DeliveryHtmlResult, PageBand, PageChrome, build_delivery_html,
    build_delivery_html_with_providers, compute_csp_nonce, is_reproducible_mode, parse_page_chrome,
};
pub use html_minimal::{build_minimal_offline_html, export_pdf_phase1_placeholder};
pub use lineage::{
    CheckIssue, ParsedCitation, WorkspaceCheckReport, check_workspace, compute_lf_sha12_from_text,
    compute_lf_source_sha12, extract_html_citations, format_data_raben_cite, parse_data_raben_cite,
};
pub use raben_view::{
    CitationEntry, ExpandedMarkdown, ExpandedViewFragment, RabenViewSpec,
    expand_raben_views_in_markdown, expand_raben_views_with_fragments, parse_frontmatter_params,
    parse_raben_view_spec, render_view_html,
};
pub use typst_pdf::{
    DEFAULT_TYPST_MAX_PAGES, DEFAULT_TYPST_TIMEOUT_MS, SandboxedTypstWorld, TypstExportOptions,
    TypstPdfResult, TypstSvgPreviewResult, compile_typst_to_pdf, csv_to_typst_pdf,
    csv_to_typst_pdf_with_providers, deck_html_to_pdf_sandboxed, escape_typst_text,
    find_headless_chromium, latex_to_typst_math, md_to_typst_pdf, md_to_typst_pdf_with_providers,
    render_workspace_preview_svg,
};
