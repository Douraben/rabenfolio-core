//! Spike S4: Excel 21-function authoritative scalar evaluator, Polars pushdown,
//! row-key anchoring, cross-CSV cascade recalculation, and volatile freeze (ADR-0005).

pub mod cascade;
pub mod eval_scalar;
pub mod parser;
pub mod pushdown;

pub use eval_scalar::{
    CellValue, EvalClock, EvalContext, FormulaError, SheetGrid, eval_cell_formula, eval_formula,
    eval_formula_with_context, format_number_excel, round_decimal_half_away,
};
pub use parser::{BinaryOp, CellRef, Expr, RangeRef, UnaryOp, parse_formula};
