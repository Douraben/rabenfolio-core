//! Markdown AST outline, Tibetan-safe slugging, LF-normalized `section_sha`,
//! and section-level patching (`wasm32`-clean).

pub mod outline;
pub mod patch;

pub use outline::{
    MAX_SECTION_READ_BYTES, OutlineResult, SectionInfo, SectionSlice, lf_normalized_sha256,
    md_get_outline, md_read_section, tibetan_safe_slug,
};
pub use patch::{MdPatchMode, MdPatchRequest, MdPatchResult, md_apply_patch};
