//! Pure-Rust Excel A1 formula parser, 21-function authoritative scalar evaluator,
//! cross-CSV dependency DAG / cascade runner (`wasm32`-clean), and Polars pushdown (`full`).

pub mod ast;
pub mod cascade;
pub mod eval_scalar;

#[cfg(feature = "full")]
pub mod pushdown;

pub use ast::{
    BinaryOp, CellRef, Expr, extract_sheet_dependencies, format_a1, parse_a1_formula,
    parse_cell_ref, parse_cell_ref_with_sheet, parse_col_letters, rewrite_sheet_refs,
};
pub use cascade::{
    AnchorDrift, AnchorDriftReason, AnchorRelocation, CellFormulaAnchor, DependencyGraph,
    DriftReport, WorkbookCascade, eval_volatile_cell, relocate_anchors,
};
pub use eval_scalar::{
    CORE_FUNCTIONS_21, CellVal, EXTENDED_FUNCTIONS_47, EvalClock, EvalContext, SheetGrid,
    eval_all_cell_formulas, eval_scalar_formula, eval_scalar_formula_with_context,
    format_number_excel, normalize_15_sig_digits, round_half_away_from_zero,
};
