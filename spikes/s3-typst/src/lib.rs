//! Spike S3: Embedded Typst PDF engine, `TypstWorld` workspace path sandbox,
//! `LaTeX -> Typst math` converter, and Tibetan (`bo`) typesetting verification (ADR-0004, ADR-0012).

pub mod md_to_typst;
pub mod world;

pub use md_to_typst::{
    ConvertOptions, ConvertOutput, WarningCode, convert_markdown_to_typst, latex_to_typst_math,
    tibetan_safe_slug,
};
pub use world::{
    ERR_TYPST_SANDBOX_VIOLATION, SandboxError, SandboxLimits, SandboxedTypstWorld,
    compile_typst_to_pdf,
};
