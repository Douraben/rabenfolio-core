//! Authoritative pure-Rust Excel 21-function scalar evaluator (`wasm32`-clean, ADR-0005).
//!
//! Covers all 21 Phase 1.5 core functions:
//! `SUM`, `AVERAGE`, `COUNT`, `COUNTA`, `MIN`, `MAX`, `ROUND`, `ABS`, `IF`, `AND`, `OR`, `NOT`,
//! `IFERROR`, `SUMIF`, `COUNTIF`, `VLOOKUP`, `INDEX`, `MATCH`, `CONCAT`, `LEN`, `TRIM`.
//! Also supports `TODAY()`/`NOW()` freeze semantics (Contract 01 §6.7) when called via
//! `EvalContext` / `eval_volatile_cell`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RabenError};
use crate::formula::ast::{BinaryOp, CellRef, Expr, format_a1, parse_a1_formula, parse_cell_ref};

/// All 21 Phase 1.5 core formula function names (Contract 01 §6.5).
pub const CORE_FUNCTIONS_21: [&str; 21] = [
    "SUM", "AVERAGE", "COUNT", "COUNTA", "MIN", "MAX", "ROUND", "ABS", "IF", "AND", "OR", "NOT",
    "IFERROR", "SUMIF", "COUNTIF", "VLOOKUP", "INDEX", "MATCH", "CONCAT", "LEN", "TRIM",
];

/// All 47 Phase 2.1 scalar Excel functions (`CORE_FUNCTIONS_21` + 26 extended functions).
pub const EXTENDED_FUNCTIONS_47: [&str; 47] = [
    "SUM",
    "AVERAGE",
    "COUNT",
    "COUNTA",
    "MIN",
    "MAX",
    "ROUND",
    "ABS",
    "IF",
    "AND",
    "OR",
    "NOT",
    "IFERROR",
    "SUMIF",
    "COUNTIF",
    "VLOOKUP",
    "INDEX",
    "MATCH",
    "CONCAT",
    "LEN",
    "TRIM",
    "ROUNDUP",
    "ROUNDDOWN",
    "INT",
    "MOD",
    "POWER",
    "SQRT",
    "SIGN",
    "PRODUCT",
    "IFS",
    "IFNA",
    "XOR",
    "ISBLANK",
    "ISNUMBER",
    "ISERROR",
    "SUMIFS",
    "COUNTIFS",
    "AVERAGEIF",
    "LEFT",
    "RIGHT",
    "MID",
    "LOWER",
    "UPPER",
    "SUBSTITUTE",
    "FIND",
    "TEXTJOIN",
    "XLOOKUP",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CellVal {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(String),
}

impl CellVal {
    pub fn num(n: f64) -> Self {
        if !n.is_finite() {
            Self::Error("#NUM!".to_string())
        } else if n == 0.0 {
            Self::Number(0.0)
        } else {
            Self::Number(n)
        }
    }

    pub fn to_display_string(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Number(n) => format_number_excel(*n),
            Self::Text(s) => s.clone(),
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            Self::Error(e) => e.clone(),
        }
    }

    fn as_number(&self) -> Result<f64, String> {
        match self {
            Self::Empty => Ok(0.0),
            Self::Number(n) => {
                if n.is_finite() {
                    Ok(*n)
                } else {
                    Err("#NUM!".to_string())
                }
            }
            Self::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            Self::Text(s) => is_ascii_number_text(s).ok_or_else(|| "#VALUE!".to_string()),
            Self::Error(e) => Err(e.clone()),
        }
    }

    fn as_bool(&self) -> Result<bool, String> {
        match self {
            Self::Empty => Ok(false),
            Self::Bool(b) => Ok(*b),
            Self::Number(n) => Ok(*n != 0.0),
            Self::Text(s) => match s.trim().to_ascii_uppercase().as_str() {
                "TRUE" => Ok(true),
                "FALSE" => Ok(false),
                _ => Err("#VALUE!".to_string()),
            },
            Self::Error(e) => Err(e.clone()),
        }
    }
}

/// Clock & volatile-freeze control for `TODAY()` and `NOW()` (Contract 01 §6.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalClock {
    pub today_iso: String,
    pub now_iso: String,
    /// When false (open / cache rebuild), `TODAY()`/`NOW()` return the persisted disk value.
    pub recalculate_volatile: bool,
}

impl EvalClock {
    /// Build a clock from the current system UTC time (never hardcoded).
    pub fn from_system_utc(recalculate_volatile: bool) -> Self {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let hour = rem / 3600;
        let min = (rem % 3600) / 60;
        let sec = rem % 60;
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = if m <= 2 { y + 1 } else { y };
        let today_iso = format!("{year:04}-{m:02}-{d:02}");
        let now_iso = format!("{today_iso}T{hour:02}:{min:02}:{sec:02}");
        Self {
            today_iso,
            now_iso,
            recalculate_volatile,
        }
    }
}

impl Default for EvalClock {
    fn default() -> Self {
        Self::from_system_utc(false)
    }
}

#[derive(Debug, Clone, Default)]
pub struct EvalContext {
    pub clock: EvalClock,
    pub frozen_cell_value: Option<CellVal>,
}

/// In-memory sheet representation supporting cross-sheet references (`'Summary.csv'!B2`).
#[derive(Debug, Clone, Default)]
pub struct SheetGrid {
    pub cells: Vec<Vec<CellVal>>,
    pub cell_formulas: BTreeMap<String, String>,
    pub external_sheets: BTreeMap<String, SheetGrid>,
}

impl SheetGrid {
    pub fn from_cells(cells: Vec<Vec<CellVal>>) -> Self {
        Self {
            cells,
            cell_formulas: BTreeMap::new(),
            external_sheets: BTreeMap::new(),
        }
    }

    pub fn with_formulas(mut self, formulas: BTreeMap<String, String>) -> Self {
        self.cell_formulas = formulas;
        self
    }

    pub fn attach_sheet(&mut self, name: impl Into<String>, sheet: SheetGrid) {
        self.external_sheets.insert(name.into(), sheet);
    }

    pub fn get_value(&self, col: usize, row: usize) -> CellVal {
        self.cells
            .get(row)
            .and_then(|r| r.get(col))
            .cloned()
            .unwrap_or(CellVal::Empty)
    }

    pub fn set_value(&mut self, col: usize, row: usize, val: CellVal) {
        while self.cells.len() <= row {
            self.cells.push(Vec::new());
        }
        let r = &mut self.cells[row];
        while r.len() <= col {
            r.push(CellVal::Empty);
        }
        r[col] = val;
    }

    /// Re-evaluate all formula cells in place (materializing values into `self.cells`).
    /// Preserves each cell's existing disk value as `frozen_cell_value` when
    /// `ctx.clock.recalculate_volatile` is false (Contract 01 §6.7).
    pub fn recalc_all(
        &mut self,
        ctx: &EvalContext,
    ) -> Result<BTreeMap<String, CellVal>, RabenError> {
        let mut visiting = HashSet::new();
        let mut memo = BTreeMap::new();
        let mut results = BTreeMap::new();
        let coords: Vec<String> = self.cell_formulas.keys().cloned().collect();
        for coord in coords {
            let mut cell_ctx = ctx.clone();
            if !cell_ctx.clock.recalculate_volatile
                && let Some(cref) = parse_cell_ref(&coord)
            {
                cell_ctx.frozen_cell_value = Some(self.get_value(cref.col, cref.row));
            }
            let val = eval_cell_coord(
                "",
                &coord,
                &self.cells,
                &self.cell_formulas,
                &self.external_sheets,
                &cell_ctx,
                &mut visiting,
                &mut memo,
            )?;
            if let Some(cref) = parse_cell_ref(&coord) {
                self.set_value(cref.col, cref.row, val.clone());
            }
            results.insert(coord, val);
        }
        Ok(results)
    }
}

/// Round an `f64` to 15 significant decimal digits (Excel IEEE-754 display precision).
pub fn normalize_15_sig_digits(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return 0.0;
    }
    let s = format!("{value:.14e}");
    let parsed = s.parse::<f64>().unwrap_or(value);
    if parsed == 0.0 { 0.0 } else { parsed }
}

/// Format an `f64` using 15 significant digits (eliminates `0.1 + 0.2 = 0.30000000000000004`).
pub fn format_number_excel(value: f64) -> String {
    if !value.is_finite() {
        return "#NUM!".to_string();
    }
    let rounded = normalize_15_sig_digits(value);
    if rounded == 0.0 {
        return "0".to_string();
    }
    let abs = rounded.abs();
    if (1e-4..1e15).contains(&abs) {
        let clean = format!("{rounded}");
        if clean.contains('e') || clean.contains('E') {
            let mut s = format!("{rounded:.15}");
            if s.contains('.') {
                while s.ends_with('0') {
                    s.pop();
                }
                if s.ends_with('.') {
                    s.pop();
                }
            }
            if s == "-0" { "0".to_string() } else { s }
        } else if clean == "-0" {
            "0".to_string()
        } else {
            clean
        }
    } else {
        format!("{rounded}")
    }
}

/// Decimal half-away-from-zero rounding matching Excel semantics (ADR-0005).
/// Uses 15-sig-digit decimal normalization first so literals like `1.005` never undershoot.
pub fn round_half_away_from_zero(val: f64, digits: i32) -> f64 {
    if !val.is_finite() {
        return val;
    }
    let norm = normalize_15_sig_digits(val);
    if norm == 0.0 {
        return 0.0;
    }
    let neg = norm.is_sign_negative();
    let sci = format!("{:.14e}", norm.abs());
    let Some((mantissa, exp_str)) = sci.split_once('e') else {
        return norm;
    };
    let Ok(exp) = exp_str.parse::<i32>() else {
        return norm;
    };
    let mut dvec: Vec<u8> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    let keep = exp + digits + 1;

    let result_abs = if keep <= 0 {
        if keep == 0 && dvec[0] >= 5 {
            10f64.powi(-digits)
        } else {
            0.0
        }
    } else if keep as usize >= dvec.len() {
        norm.abs()
    } else {
        let keep_usize = keep as usize;
        let round_up = dvec[keep_usize] >= 5;
        dvec.truncate(keep_usize);
        if round_up {
            let mut carry = true;
            for d in dvec.iter_mut().rev() {
                if carry {
                    if *d == 9 {
                        *d = 0;
                    } else {
                        *d += 1;
                        carry = false;
                        break;
                    }
                }
            }
            if carry {
                dvec.insert(0, 1);
            }
        }
        let mut s = String::with_capacity(dvec.len() + 8);
        for d in &dvec {
            s.push((b'0' + *d) as char);
        }
        let scaled_exp = -digits;
        if scaled_exp != 0 {
            s.push('e');
            s.push_str(&scaled_exp.to_string());
        }
        s.parse::<f64>().unwrap_or(norm.abs())
    };

    if result_abs == 0.0 {
        0.0
    } else if neg {
        -result_abs
    } else {
        result_abs
    }
}

fn is_ascii_number_text(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strictly ASCII numeric syntax; Tibetan digits U+0F20..U+0F29 stay text (ADR-0012).
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return None;
    }
    let val = trimmed.parse::<f64>().ok()?;
    if val.is_finite() { Some(val) } else { None }
}

fn is_error_literal(s: &str) -> Option<&'static str> {
    match s.trim().to_ascii_uppercase().as_str() {
        "#REF!" => Some("#REF!"),
        "#DIV/0!" => Some("#DIV/0!"),
        "#VALUE!" => Some("#VALUE!"),
        "#NAME?" => Some("#NAME?"),
        "#N/A" => Some("#N/A"),
        "#NUM!" => Some("#NUM!"),
        "#CYCLE!" => Some("#CYCLE!"),
        _ => None,
    }
}

/// Evaluate a single A1 formula against an in-memory cell grid with cycle detection.
pub fn eval_scalar_formula(
    formula: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
) -> Result<CellVal, RabenError> {
    let empty_ext = BTreeMap::new();
    let ctx = EvalContext::default();
    eval_scalar_formula_with_context(formula, grid, cell_formulas, &empty_ext, &ctx)
}

/// Evaluate a single A1 formula with cross-sheet maps and volatile-freeze context.
pub fn eval_scalar_formula_with_context(
    formula: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
) -> Result<CellVal, RabenError> {
    let expr = parse_a1_formula(formula)?;
    let mut visiting = HashSet::new();
    let mut memo = BTreeMap::new();
    eval_expr(
        &expr,
        "",
        grid,
        cell_formulas,
        external_sheets,
        ctx,
        &mut visiting,
        &mut memo,
    )
}

/// Evaluate all `cell_formulas` in `BTreeMap` coordinate order and return computed values.
pub fn eval_all_cell_formulas(
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, CellVal>, RabenError> {
    let empty_ext = BTreeMap::new();
    let ctx = EvalContext::default();
    let mut visiting = HashSet::new();
    let mut memo = BTreeMap::new();
    let mut results = BTreeMap::new();
    for coord in cell_formulas.keys() {
        let val = eval_cell_coord(
            "",
            coord,
            grid,
            cell_formulas,
            &empty_ext,
            &ctx,
            &mut visiting,
            &mut memo,
        )?;
        results.insert(coord.clone(), val);
    }
    Ok(results)
}

#[allow(clippy::too_many_arguments)]
fn eval_cell_coord(
    sheet_scope: &str,
    coord: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<CellVal, RabenError> {
    let key = coord.to_ascii_uppercase();
    let visit_key = if sheet_scope.is_empty() {
        key.clone()
    } else {
        format!("{sheet_scope}!{key}")
    };
    if let Some(cached) = memo.get(&visit_key) {
        return Ok(cached.clone());
    }
    if let Some(formula) = cell_formulas.get(&key).or_else(|| cell_formulas.get(coord)) {
        if !visiting.insert(visit_key.clone()) {
            return Err(RabenError::new(
                ErrorCode::ERR_FORMULA_CYCLE,
                format!("circular reference detected involving {visit_key}"),
            )
            .with_detail("cell", visit_key));
        }
        let expr = parse_a1_formula(formula)?;
        let val = eval_expr(
            &expr,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        )?;
        visiting.remove(&visit_key);
        memo.insert(visit_key, val.clone());
        return Ok(val);
    }
    let cref = parse_cell_ref(&key).ok_or_else(|| {
        RabenError::new(
            ErrorCode::ERR_FORMULA_SYNTAX,
            format!("invalid cell coordinate: {coord}"),
        )
    })?;
    Ok(grid
        .get(cref.row)
        .and_then(|r| r.get(cref.col))
        .cloned()
        .unwrap_or(CellVal::Empty))
}

#[allow(clippy::too_many_arguments)]
fn eval_cell_ref(
    cref: &CellRef,
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<CellVal, RabenError> {
    let coord = format_a1(cref.col, cref.row);
    if let Some(sheet_name) = &cref.sheet {
        if sheet_name == sheet_scope {
            return eval_cell_coord(
                sheet_scope,
                &coord,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            );
        }
        let Some(ext) = external_sheets.get(sheet_name) else {
            return Ok(CellVal::Error("#REF!".to_string()));
        };
        // Share `visiting` and `memo` across sheet hops so cross-sheet cycles trigger ERR_FORMULA_CYCLE.
        return eval_cell_coord(
            sheet_name,
            &coord,
            &ext.cells,
            &ext.cell_formulas,
            &ext.external_sheets,
            ctx,
            visiting,
            memo,
        );
    }
    eval_cell_coord(
        sheet_scope,
        &coord,
        grid,
        cell_formulas,
        external_sheets,
        ctx,
        visiting,
        memo,
    )
}

#[allow(clippy::too_many_arguments)]
fn eval_range_2d(
    start: &CellRef,
    end: &CellRef,
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<Vec<Vec<CellVal>>, RabenError> {
    let r0 = start.row.min(end.row);
    let r1 = start.row.max(end.row);
    let c0 = start.col.min(end.col);
    let c1 = start.col.max(end.col);
    let sheet_opt = start.sheet.as_deref().or(end.sheet.as_deref());
    let mut rows = Vec::with_capacity(r1 - r0 + 1);
    for r in r0..=r1 {
        let mut row_vals = Vec::with_capacity(c1 - c0 + 1);
        for c in c0..=c1 {
            let cref = CellRef {
                sheet: sheet_opt.map(ToString::to_string),
                col: c,
                row: r,
                abs_col: false,
                abs_row: false,
            };
            row_vals.push(eval_cell_ref(
                &cref,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?);
        }
        rows.push(row_vals);
    }
    Ok(rows)
}

#[allow(clippy::too_many_arguments)]
fn eval_expr(
    expr: &Expr,
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<CellVal, RabenError> {
    match expr {
        Expr::Number(n) => Ok(CellVal::num(*n)),
        Expr::Text(s) => Ok(CellVal::Text(s.clone())),
        Expr::Bool(b) => Ok(CellVal::Bool(*b)),
        Expr::ErrorLiteral(e) => Ok(CellVal::Error(e.clone())),
        Expr::EmptyArg => Ok(CellVal::Empty),
        Expr::StructuredCol(col) => Err(RabenError::new(
            ErrorCode::ERR_FORMULA_SYNTAX,
            format!("structured column reference [@{col}] requires column evaluation context"),
        )),
        Expr::Cell(cref) => eval_cell_ref(
            cref,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        ),
        Expr::Range(_, _) => Err(RabenError::new(
            ErrorCode::ERR_FORMULA_SYNTAX,
            "range expression must be passed to a function",
        )),
        Expr::UnaryNeg(inner) => {
            let v = eval_expr(
                inner,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(match v.as_number() {
                Ok(n) => CellVal::num(-n),
                Err(e) => CellVal::Error(e),
            })
        }
        Expr::Percent(inner) => {
            let v = eval_expr(
                inner,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(match v.as_number() {
                Ok(n) => CellVal::num(n / 100.0),
                Err(e) => CellVal::Error(e),
            })
        }
        Expr::Binary(op, left, right) => {
            let lv = eval_expr(
                left,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = lv {
                return Ok(CellVal::Error(e));
            }
            let rv = eval_expr(
                right,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = rv {
                return Ok(CellVal::Error(e));
            }
            Ok(eval_binary(*op, lv, rv))
        }
        Expr::FuncCall { name, args } => eval_func(
            name,
            args,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        ),
    }
}

fn excel_compare(a: &CellVal, b: &CellVal) -> Result<Ordering, String> {
    if let CellVal::Error(e) = a {
        return Err(e.clone());
    }
    if let CellVal::Error(e) = b {
        return Err(e.clone());
    }
    Ok(match (a, b) {
        (CellVal::Empty, CellVal::Empty) => Ordering::Equal,
        (CellVal::Empty, CellVal::Number(y)) => normalize_15_sig_digits(0.0)
            .partial_cmp(&normalize_15_sig_digits(*y))
            .unwrap_or(Ordering::Equal),
        (CellVal::Number(x), CellVal::Empty) => normalize_15_sig_digits(*x)
            .partial_cmp(&normalize_15_sig_digits(0.0))
            .unwrap_or(Ordering::Equal),
        (CellVal::Empty, CellVal::Text(s)) => "".cmp(s.to_lowercase().as_str()),
        (CellVal::Text(s), CellVal::Empty) => s.to_lowercase().as_str().cmp(""),
        (CellVal::Empty, CellVal::Bool(y)) => false.cmp(y),
        (CellVal::Bool(x), CellVal::Empty) => x.cmp(&false),
        (CellVal::Number(x), CellVal::Number(y)) => normalize_15_sig_digits(*x)
            .partial_cmp(&normalize_15_sig_digits(*y))
            .unwrap_or(Ordering::Equal),
        (CellVal::Text(x), CellVal::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (CellVal::Bool(x), CellVal::Bool(y)) => x.cmp(y),
        (CellVal::Number(_), CellVal::Text(_))
        | (CellVal::Number(_), CellVal::Bool(_))
        | (CellVal::Text(_), CellVal::Bool(_)) => Ordering::Less,
        (CellVal::Text(_), CellVal::Number(_))
        | (CellVal::Bool(_), CellVal::Number(_))
        | (CellVal::Bool(_), CellVal::Text(_)) => Ordering::Greater,
        (CellVal::Error(_), _) | (_, CellVal::Error(_)) => unreachable!(),
    })
}

fn eval_binary(op: BinaryOp, lv: CellVal, rv: CellVal) -> CellVal {
    match op {
        BinaryOp::Concat => CellVal::Text(format!(
            "{}{}",
            lv.to_display_string(),
            rv.to_display_string()
        )),
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            let ord = match excel_compare(&lv, &rv) {
                Ok(o) => o,
                Err(e) => return CellVal::Error(e),
            };
            let b = match op {
                BinaryOp::Eq => ord == Ordering::Equal,
                BinaryOp::Ne => ord != Ordering::Equal,
                BinaryOp::Lt => ord == Ordering::Less,
                BinaryOp::Le => ord != Ordering::Greater,
                BinaryOp::Gt => ord == Ordering::Greater,
                BinaryOp::Ge => ord != Ordering::Less,
                _ => unreachable!(),
            };
            CellVal::Bool(b)
        }
        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Pow => {
            let (Ok(a), Ok(b)) = (lv.as_number(), rv.as_number()) else {
                return CellVal::Error("#VALUE!".to_string());
            };
            match op {
                BinaryOp::Add => CellVal::num(a + b),
                BinaryOp::Sub => CellVal::num(a - b),
                BinaryOp::Mul => CellVal::num(a * b),
                BinaryOp::Div => {
                    if b == 0.0 {
                        CellVal::Error("#DIV/0!".to_string())
                    } else {
                        CellVal::num(a / b)
                    }
                }
                BinaryOp::Pow => {
                    if a == 0.0 && b < 0.0 {
                        CellVal::Error("#DIV/0!".to_string())
                    } else {
                        CellVal::num(a.powf(b))
                    }
                }
                _ => unreachable!(),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_numeric_args(
    args: &[Expr],
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
    ignore_errors: bool,
    ignore_direct_bad_text: bool,
) -> Result<Result<Vec<f64>, String>, RabenError> {
    let mut nums = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(s, e) => {
                let rows = eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                for v in rows.into_iter().flatten() {
                    match v {
                        CellVal::Number(n) => nums.push(n),
                        CellVal::Error(err) => {
                            if !ignore_errors {
                                return Ok(Err(err));
                            }
                        }
                        CellVal::Empty | CellVal::Text(_) | CellVal::Bool(_) => {}
                    }
                }
            }
            Expr::Cell(cref) => {
                let v = eval_cell_ref(
                    cref,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                match v {
                    CellVal::Number(n) => nums.push(n),
                    CellVal::Error(err) => {
                        if !ignore_errors {
                            return Ok(Err(err));
                        }
                    }
                    CellVal::Empty | CellVal::Text(_) | CellVal::Bool(_) => {}
                }
            }
            Expr::EmptyArg => nums.push(0.0),
            Expr::FuncCall { name, args: iargs } if name == "INDEX" => {
                match eval_index_slice(
                    iargs,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )? {
                    Ok(slice) => {
                        for v in slice {
                            match v {
                                CellVal::Number(n) => nums.push(n),
                                CellVal::Error(err) => {
                                    if !ignore_errors {
                                        return Ok(Err(err));
                                    }
                                }
                                CellVal::Empty | CellVal::Text(_) | CellVal::Bool(_) => {}
                            }
                        }
                    }
                    Err(err) => {
                        if !ignore_errors {
                            return Ok(Err(err));
                        }
                    }
                }
            }
            other => {
                let v = eval_expr(
                    other,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                match v {
                    CellVal::Number(n) => nums.push(n),
                    CellVal::Bool(b) => nums.push(if b { 1.0 } else { 0.0 }),
                    CellVal::Empty => nums.push(0.0),
                    CellVal::Text(s) => {
                        if let Some(n) = is_ascii_number_text(&s) {
                            nums.push(n);
                        } else if !ignore_direct_bad_text {
                            return Ok(Err("#VALUE!".to_string()));
                        }
                    }
                    CellVal::Error(err) => {
                        if !ignore_errors {
                            return Ok(Err(err));
                        }
                    }
                }
            }
        }
    }
    Ok(Ok(nums))
}

fn trim_excel_ascii_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Pure-Rust zero-dependency Excel wildcard matcher (`*`, `?`, `~` escapes), case-insensitive.
fn wildcard_match_ci(pattern: &str, text: &str) -> bool {
    let mut pat_tokens: Vec<WildToken> = Vec::new();
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '~' => {
                if let Some(next) = chars.next() {
                    pat_tokens.push(WildToken::Char(next.to_lowercase().next().unwrap_or(next)));
                } else {
                    pat_tokens.push(WildToken::Char('~'));
                }
            }
            '*' => {
                if !matches!(pat_tokens.last(), Some(WildToken::Star)) {
                    pat_tokens.push(WildToken::Star);
                }
            }
            '?' => pat_tokens.push(WildToken::Any),
            other => pat_tokens.push(WildToken::Char(
                other.to_lowercase().next().unwrap_or(other),
            )),
        }
    }
    let txt: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < txt.len() {
        if pi < pat_tokens.len() {
            match pat_tokens[pi] {
                WildToken::Char(c) if c == txt[ti] => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                WildToken::Any => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                WildToken::Star => {
                    star_pi = Some(pi);
                    star_ti = ti;
                    pi += 1;
                    continue;
                }
                _ => {}
            }
        }
        if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pat_tokens.len() && matches!(pat_tokens[pi], WildToken::Star) {
        pi += 1;
    }
    pi == pat_tokens.len()
}

#[derive(Clone, Copy)]
enum WildToken {
    Star,
    Any,
    Char(char),
}

fn has_unescaped_wildcard(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '~' {
            let _ = chars.next();
        } else if ch == '*' || ch == '?' {
            return true;
        }
    }
    false
}

fn matches_criteria(cell: &CellVal, criteria: &CellVal) -> bool {
    match criteria {
        CellVal::Empty => matches!(cell, CellVal::Empty),
        CellVal::Error(e) => matches!(cell, CellVal::Error(ce) if ce == e),
        CellVal::Bool(b) => matches!(cell, CellVal::Bool(cb) if cb == b),
        CellVal::Number(target) => match cell {
            CellVal::Number(n) => normalize_15_sig_digits(*n) == normalize_15_sig_digits(*target),
            CellVal::Text(s) => is_ascii_number_text(s)
                .is_some_and(|n| normalize_15_sig_digits(n) == normalize_15_sig_digits(*target)),
            _ => false,
        },
        CellVal::Text(raw) => {
            if raw.is_empty() {
                return matches!(cell, CellVal::Empty)
                    || matches!(cell, CellVal::Text(s) if s.is_empty());
            }
            if let Some(err) = is_error_literal(raw) {
                return matches!(cell, CellVal::Error(ce) if ce == err);
            }
            let (op, rest) = if let Some(r) = raw.strip_prefix(">=") {
                (">=", r)
            } else if let Some(r) = raw.strip_prefix("<=") {
                ("<=", r)
            } else if let Some(r) = raw.strip_prefix("<>") {
                ("<>", r)
            } else if let Some(r) = raw.strip_prefix('>') {
                (">", r)
            } else if let Some(r) = raw.strip_prefix('<') {
                ("<", r)
            } else if let Some(r) = raw.strip_prefix('=') {
                ("=", r)
            } else {
                ("", raw.as_str())
            };

            if op == "<>" && rest.is_empty() {
                return !matches!(cell, CellVal::Empty);
            }
            if op == "=" && rest.is_empty() {
                return matches!(cell, CellVal::Empty);
            }

            if !op.is_empty() {
                if let Some(target) = is_ascii_number_text(rest) {
                    if let CellVal::Number(n) = cell {
                        let ln = normalize_15_sig_digits(*n);
                        let tn = normalize_15_sig_digits(target);
                        return match op {
                            ">" => ln > tn,
                            ">=" => ln >= tn,
                            "<" => ln < tn,
                            "<=" => ln <= tn,
                            "<>" => ln != tn,
                            "=" => ln == tn,
                            _ => false,
                        };
                    }
                    return op == "<>";
                }
                if let Some(err) = is_error_literal(rest) {
                    let eq = matches!(cell, CellVal::Error(ce) if ce == err);
                    return if op == "<>" {
                        !eq
                    } else if op == "=" {
                        eq
                    } else {
                        false
                    };
                }
                let cell_text = cell.to_display_string();
                let is_eq = if has_unescaped_wildcard(rest) || rest.contains('~') {
                    matches!(cell, CellVal::Text(_)) && wildcard_match_ci(rest, &cell_text)
                } else {
                    matches!(cell, CellVal::Text(s) if s.to_lowercase() == rest.to_lowercase())
                };
                return match op {
                    "=" => is_eq,
                    "<>" => !is_eq,
                    ">" => {
                        matches!(cell, CellVal::Text(s) if s.to_lowercase() > rest.to_lowercase())
                    }
                    ">=" => {
                        matches!(cell, CellVal::Text(s) if s.to_lowercase() >= rest.to_lowercase())
                    }
                    "<" => {
                        matches!(cell, CellVal::Text(s) if s.to_lowercase() < rest.to_lowercase())
                    }
                    "<=" => {
                        matches!(cell, CellVal::Text(s) if s.to_lowercase() <= rest.to_lowercase())
                    }
                    _ => false,
                };
            }

            if let Some(target) = is_ascii_number_text(raw)
                && let CellVal::Number(n) = cell
            {
                return normalize_15_sig_digits(*n) == normalize_15_sig_digits(target);
            }
            if has_unescaped_wildcard(raw) || raw.contains('~') {
                matches!(cell, CellVal::Text(s) if wildcard_match_ci(raw, s))
            } else {
                matches!(cell, CellVal::Text(s) if s.to_lowercase() == raw.to_lowercase())
            }
        }
    }
}

fn values_equal_lookup(candidate: &CellVal, key: &CellVal) -> bool {
    match (candidate, key) {
        (CellVal::Text(c), CellVal::Text(k)) => {
            if has_unescaped_wildcard(k) || k.contains('~') {
                wildcard_match_ci(k, c)
            } else {
                c.to_lowercase() == k.to_lowercase()
            }
        }
        (CellVal::Number(a), CellVal::Number(b)) => {
            normalize_15_sig_digits(*a) == normalize_15_sig_digits(*b)
        }
        (CellVal::Bool(a), CellVal::Bool(b)) => a == b,
        (CellVal::Empty, CellVal::Empty) => true,
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_range_or_single(
    expr: &Expr,
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<Result<Vec<CellVal>, String>, RabenError> {
    match expr {
        Expr::Range(s, e) => {
            let rows = eval_range_2d(
                s,
                e,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(Ok(rows.into_iter().flatten().collect()))
        }
        Expr::Cell(c) => {
            let v = eval_cell_ref(
                c,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(Ok(vec![v]))
        }
        _ => Ok(Err("#VALUE!".to_string())),
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_index_slice(
    args: &[Expr],
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<Result<Vec<CellVal>, String>, RabenError> {
    if !(2..=3).contains(&args.len()) {
        return Ok(Err("#VALUE!".to_string()));
    }
    let table = match &args[0] {
        Expr::Range(s, e) => eval_range_2d(
            s,
            e,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        )?,
        Expr::Cell(c) => vec![vec![eval_cell_ref(
            c,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        )?]],
        _ => return Ok(Err("#VALUE!".to_string())),
    };
    let nrows = table.len() as i64;
    let ncols = table.first().map(|r| r.len()).unwrap_or(0) as i64;
    let row_val = eval_expr(
        &args[1],
        sheet_scope,
        grid,
        cell_formulas,
        external_sheets,
        ctx,
        visiting,
        memo,
    )?;
    let row_num = match row_val.as_number() {
        Ok(n) => n.trunc() as i64,
        Err(e) => return Ok(Err(e)),
    };
    if row_num < 0 {
        return Ok(Err("#VALUE!".to_string()));
    }
    if args.len() == 2 {
        if row_num == 0 {
            return Ok(Ok(table.into_iter().flatten().collect()));
        }
        if nrows == 1 {
            if row_num > ncols {
                return Ok(Err("#REF!".to_string()));
            }
            return Ok(Ok(vec![table[0][(row_num - 1) as usize].clone()]));
        }
        if row_num > nrows {
            return Ok(Err("#REF!".to_string()));
        }
        return Ok(Ok(vec![table[(row_num - 1) as usize][0].clone()]));
    }
    let col_val = eval_expr(
        &args[2],
        sheet_scope,
        grid,
        cell_formulas,
        external_sheets,
        ctx,
        visiting,
        memo,
    )?;
    let col_num = match col_val.as_number() {
        Ok(n) => n.trunc() as i64,
        Err(e) => return Ok(Err(e)),
    };
    if col_num < 0 {
        return Ok(Err("#VALUE!".to_string()));
    }
    if row_num > nrows || col_num > ncols {
        return Ok(Err("#REF!".to_string()));
    }
    Ok(Ok(match (row_num, col_num) {
        (0, 0) => table.into_iter().flatten().collect(),
        (0, c) => table
            .into_iter()
            .map(|r| r[(c - 1) as usize].clone())
            .collect(),
        (r, 0) => table[(r - 1) as usize].clone(),
        (r, c) => vec![table[(r - 1) as usize][(c - 1) as usize].clone()],
    }))
}

#[allow(clippy::too_many_arguments)]
fn eval_logical_agg(
    args: &[Expr],
    is_and: bool,
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<CellVal, RabenError> {
    let mut found_any = false;
    let mut acc = is_and;
    let mut first_err: Option<String> = None;
    for arg in args {
        match arg {
            Expr::Range(s, e) => {
                let rows = eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                for v in rows.into_iter().flatten() {
                    match v {
                        CellVal::Bool(b) => {
                            found_any = true;
                            acc = if is_and { acc && b } else { acc || b };
                        }
                        CellVal::Number(n) => {
                            found_any = true;
                            let b = n != 0.0;
                            acc = if is_and { acc && b } else { acc || b };
                        }
                        CellVal::Error(e) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                        }
                        CellVal::Empty | CellVal::Text(_) => {}
                    }
                }
            }
            Expr::Cell(c) => {
                let v = eval_cell_ref(
                    c,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                match v {
                    CellVal::Bool(b) => {
                        found_any = true;
                        acc = if is_and { acc && b } else { acc || b };
                    }
                    CellVal::Number(n) => {
                        found_any = true;
                        let b = n != 0.0;
                        acc = if is_and { acc && b } else { acc || b };
                    }
                    CellVal::Error(e) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                    CellVal::Empty | CellVal::Text(_) => {}
                }
            }
            other => {
                let v = eval_expr(
                    other,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                match v.as_bool() {
                    Ok(b) => {
                        found_any = true;
                        acc = if is_and { acc && b } else { acc || b };
                    }
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                }
            }
        }
    }
    Ok(if let Some(e) = first_err {
        CellVal::Error(e)
    } else if !found_any {
        CellVal::Error("#VALUE!".to_string())
    } else {
        CellVal::Bool(acc)
    })
}

#[allow(clippy::too_many_arguments)]
fn eval_func(
    name: &str,
    args: &[Expr],
    sheet_scope: &str,
    grid: &[Vec<CellVal>],
    cell_formulas: &BTreeMap<String, String>,
    external_sheets: &BTreeMap<String, SheetGrid>,
    ctx: &EvalContext,
    visiting: &mut HashSet<String>,
    memo: &mut BTreeMap<String, CellVal>,
) -> Result<CellVal, RabenError> {
    match name {
        "SUM" => Ok(
            match collect_numeric_args(
                args,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
                false,
                false,
            )? {
                Ok(nums) => CellVal::num(nums.into_iter().sum::<f64>()),
                Err(e) => CellVal::Error(e),
            },
        ),
        "AVERAGE" => Ok(
            match collect_numeric_args(
                args,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
                false,
                false,
            )? {
                Ok(nums) => {
                    if nums.is_empty() {
                        CellVal::Error("#DIV/0!".to_string())
                    } else {
                        CellVal::num(nums.iter().sum::<f64>() / nums.len() as f64)
                    }
                }
                Err(e) => CellVal::Error(e),
            },
        ),
        "COUNT" => Ok(
            match collect_numeric_args(
                args,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
                true,
                true,
            )? {
                Ok(nums) => CellVal::num(nums.len() as f64),
                Err(e) => CellVal::Error(e),
            },
        ),
        "COUNTA" => {
            let mut count = 0usize;
            for arg in args {
                match arg {
                    Expr::Range(s, e) => {
                        let rows = eval_range_2d(
                            s,
                            e,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        count += rows
                            .into_iter()
                            .flatten()
                            .filter(|v| !matches!(v, CellVal::Empty))
                            .count();
                    }
                    Expr::Cell(c) => {
                        let v = eval_cell_ref(
                            c,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        if !matches!(v, CellVal::Empty) {
                            count += 1;
                        }
                    }
                    Expr::EmptyArg => {}
                    other => {
                        let v = eval_expr(
                            other,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        if !matches!(v, CellVal::Empty) {
                            count += 1;
                        }
                    }
                }
            }
            Ok(CellVal::num(count as f64))
        }
        "MIN" => Ok(
            match collect_numeric_args(
                args,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
                false,
                false,
            )? {
                Ok(nums) => nums
                    .into_iter()
                    .reduce(f64::min)
                    .map(CellVal::num)
                    .unwrap_or(CellVal::Number(0.0)),
                Err(e) => CellVal::Error(e),
            },
        ),
        "MAX" => Ok(
            match collect_numeric_args(
                args,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
                false,
                false,
            )? {
                Ok(nums) => nums
                    .into_iter()
                    .reduce(f64::max)
                    .map(CellVal::num)
                    .unwrap_or(CellVal::Number(0.0)),
                Err(e) => CellVal::Error(e),
            },
        ),
        "ABS" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(match v.as_number() {
                Ok(n) => CellVal::num(n.abs()),
                Err(e) => CellVal::Error(e),
            })
        }
        "ROUND" => {
            if args.len() != 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let d = eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(match (v.as_number(), d.as_number()) {
                (Ok(n), Ok(digits)) => {
                    CellVal::num(round_half_away_from_zero(n, digits.trunc() as i32))
                }
                (Err(e), _) | (_, Err(e)) => CellVal::Error(e),
            })
        }
        "IF" => {
            if !(2..=3).contains(&args.len()) {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let cond = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            match cond.as_bool() {
                Ok(true) => {
                    if matches!(args[1], Expr::EmptyArg) {
                        Ok(CellVal::Number(0.0))
                    } else {
                        eval_expr(
                            &args[1],
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )
                    }
                }
                Ok(false) => {
                    if let Some(else_expr) = args.get(2) {
                        if matches!(else_expr, Expr::EmptyArg) {
                            Ok(CellVal::Number(0.0))
                        } else {
                            eval_expr(
                                else_expr,
                                sheet_scope,
                                grid,
                                cell_formulas,
                                external_sheets,
                                ctx,
                                visiting,
                                memo,
                            )
                        }
                    } else {
                        Ok(CellVal::Bool(false))
                    }
                }
                Err(e) => Ok(CellVal::Error(e)),
            }
        }
        "AND" => eval_logical_agg(
            args,
            true,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        ),
        "OR" => eval_logical_agg(
            args,
            false,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        ),
        "NOT" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(match v.as_bool() {
                Ok(b) => CellVal::Bool(!b),
                Err(e) => CellVal::Error(e),
            })
        }
        "IFERROR" => {
            if args.len() != 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            match eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            ) {
                Ok(CellVal::Error(_)) => {
                    if matches!(args[1], Expr::EmptyArg) {
                        Ok(CellVal::Number(0.0))
                    } else {
                        eval_expr(
                            &args[1],
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )
                    }
                }
                Ok(CellVal::Empty) => Ok(CellVal::Number(0.0)),
                Ok(other) => Ok(other),
                Err(err) if err.code == ErrorCode::ERR_FORMULA_CYCLE => eval_expr(
                    &args[1],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                ),
                Err(err) => Err(err),
            }
        }
        "COUNTIF" => {
            if args.len() != 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let vals = match eval_range_or_single(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )? {
                Ok(v) => v,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let criteria = eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let count = vals
                .iter()
                .filter(|v| matches_criteria(v, &criteria))
                .count();
            Ok(CellVal::num(count as f64))
        }
        "SUMIF" => {
            if !(2..=3).contains(&args.len()) {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let crit_vals = match eval_range_or_single(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )? {
                Ok(v) => v,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let criteria = eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let sum_vals = if args.len() == 3 {
                match eval_range_or_single(
                    &args[2],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )? {
                    Ok(v) => v,
                    Err(e) => return Ok(CellVal::Error(e)),
                }
            } else {
                crit_vals.clone()
            };
            let mut total = 0.0;
            for (i, cv) in crit_vals.iter().enumerate() {
                if matches_criteria(cv, &criteria)
                    && let Some(sv) = sum_vals.get(i)
                {
                    match sv {
                        CellVal::Number(n) => total += n,
                        CellVal::Error(e) => return Ok(CellVal::Error(e.clone())),
                        _ => {}
                    }
                }
            }
            Ok(CellVal::num(total))
        }
        "VLOOKUP" => {
            if !(3..=4).contains(&args.len()) {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let key = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = key {
                return Ok(CellVal::Error(e));
            }
            let table = match &args[1] {
                Expr::Range(s, e) => eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?,
                _ => return Ok(CellVal::Error("#VALUE!".to_string())),
            };
            let col_val = eval_expr(
                &args[2],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let col_idx = match col_val.as_number() {
                Ok(n) => n.trunc() as i64,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            if col_idx < 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let width = table.first().map(|r| r.len()).unwrap_or(0) as i64;
            if col_idx > width {
                return Ok(CellVal::Error("#REF!".to_string()));
            }
            let approx = if args.len() == 4 {
                let m = eval_expr(
                    &args[3],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                match m.as_bool() {
                    Ok(b) => b,
                    Err(e) => return Ok(CellVal::Error(e)),
                }
            } else {
                true
            };
            let col_0 = (col_idx - 1) as usize;
            if !approx {
                for row in &table {
                    if let Some(cand) = row.first()
                        && values_equal_lookup(cand, &key)
                    {
                        return Ok(match row.get(col_0).cloned().unwrap_or(CellVal::Empty) {
                            CellVal::Empty => CellVal::Number(0.0),
                            other => other,
                        });
                    }
                }
                Ok(CellVal::Error("#N/A".to_string()))
            } else {
                let mut best: Option<&Vec<CellVal>> = None;
                for row in &table {
                    let Some(cand) = row.first() else { continue };
                    if matches!(cand, CellVal::Empty | CellVal::Error(_)) {
                        continue;
                    }
                    if let Ok(ord) = excel_compare(cand, &key)
                        && ord != Ordering::Greater
                        && std::mem::discriminant(cand) == std::mem::discriminant(&key)
                    {
                        best = Some(row);
                    }
                }
                Ok(best
                    .and_then(|row| row.get(col_0).cloned())
                    .unwrap_or_else(|| CellVal::Error("#N/A".to_string())))
            }
        }
        "INDEX" => match eval_index_slice(
            args,
            sheet_scope,
            grid,
            cell_formulas,
            external_sheets,
            ctx,
            visiting,
            memo,
        )? {
            Ok(vals) if vals.len() == 1 => Ok(match vals.into_iter().next().unwrap() {
                CellVal::Empty => CellVal::Number(0.0),
                other => other,
            }),
            Ok(_) => Ok(CellVal::Error("#VALUE!".to_string())),
            Err(e) => Ok(CellVal::Error(e)),
        },
        "MATCH" => {
            if !(2..=3).contains(&args.len()) {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let key = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = key {
                return Ok(CellVal::Error(e));
            }
            let table = match &args[1] {
                Expr::Range(s, e) => eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?,
                Expr::Cell(c) => vec![vec![eval_cell_ref(
                    c,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?]],
                _ => return Ok(CellVal::Error("#N/A".to_string())),
            };
            let nrows = table.len();
            let ncols = table.first().map(|r| r.len()).unwrap_or(0);
            if nrows > 1 && ncols > 1 {
                return Ok(CellVal::Error("#N/A".to_string()));
            }
            let items: Vec<CellVal> = table.into_iter().flatten().collect();
            let match_type = if args.len() == 3 {
                let m = eval_expr(
                    &args[2],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                match m.as_number() {
                    Ok(n) if n > 0.0 => 1,
                    Ok(n) if n < 0.0 => -1,
                    Ok(_) => 0,
                    Err(e) => return Ok(CellVal::Error(e)),
                }
            } else {
                1
            };
            match match_type {
                0 => {
                    for (i, item) in items.iter().enumerate() {
                        if values_equal_lookup(item, &key) {
                            return Ok(CellVal::num((i + 1) as f64));
                        }
                    }
                    Ok(CellVal::Error("#N/A".to_string()))
                }
                1 => {
                    let mut best: Option<usize> = None;
                    for (i, item) in items.iter().enumerate() {
                        if std::mem::discriminant(item) != std::mem::discriminant(&key) {
                            continue;
                        }
                        if let Ok(ord) = excel_compare(item, &key)
                            && ord != Ordering::Greater
                        {
                            best = Some(i + 1);
                        }
                    }
                    Ok(best
                        .map(|i| CellVal::num(i as f64))
                        .unwrap_or_else(|| CellVal::Error("#N/A".to_string())))
                }
                -1 => {
                    let mut best: Option<usize> = None;
                    for (i, item) in items.iter().enumerate() {
                        if std::mem::discriminant(item) != std::mem::discriminant(&key) {
                            continue;
                        }
                        if let Ok(ord) = excel_compare(item, &key)
                            && ord != Ordering::Less
                        {
                            best = Some(i + 1);
                        }
                    }
                    Ok(best
                        .map(|i| CellVal::num(i as f64))
                        .unwrap_or_else(|| CellVal::Error("#N/A".to_string())))
                }
                _ => Ok(CellVal::Error("#N/A".to_string())),
            }
        }
        "CONCAT" => {
            let mut out = String::new();
            for arg in args {
                match arg {
                    Expr::Range(s, e) => {
                        let rows = eval_range_2d(
                            s,
                            e,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        for v in rows.into_iter().flatten() {
                            if let CellVal::Error(err) = v {
                                return Ok(CellVal::Error(err));
                            }
                            out.push_str(&v.to_display_string());
                        }
                    }
                    Expr::Cell(c) => {
                        let v = eval_cell_ref(
                            c,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        if let CellVal::Error(err) = v {
                            return Ok(CellVal::Error(err));
                        }
                        out.push_str(&v.to_display_string());
                    }
                    Expr::EmptyArg => {}
                    other => {
                        let v = eval_expr(
                            other,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        if let CellVal::Error(err) = v {
                            return Ok(CellVal::Error(err));
                        }
                        out.push_str(&v.to_display_string());
                    }
                }
            }
            Ok(CellVal::Text(out))
        }
        "LEN" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = v {
                return Ok(CellVal::Error(e));
            }
            // Excel LEN counts UTF-16 code units.
            Ok(CellVal::num(
                v.to_display_string().encode_utf16().count() as f64
            ))
        }
        "TRIM" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = v {
                return Ok(CellVal::Error(e));
            }
            Ok(CellVal::Text(trim_excel_ascii_spaces(
                &v.to_display_string(),
            )))
        }
        "TODAY" => {
            if !args.is_empty() {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            if !ctx.clock.recalculate_volatile
                && let Some(frozen) = &ctx.frozen_cell_value
            {
                return Ok(frozen.clone());
            }
            Ok(CellVal::Text(ctx.clock.today_iso.clone()))
        }
        "NOW" => {
            if !args.is_empty() {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            if !ctx.clock.recalculate_volatile
                && let Some(frozen) = &ctx.frozen_cell_value
            {
                return Ok(frozen.clone());
            }
            Ok(CellVal::Text(ctx.clock.now_iso.clone()))
        }
        "ROUNDUP" | "ROUNDDOWN" => {
            if args.len() != 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let n = match eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(v) => v,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let d = match eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(v) => v.trunc() as i32,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let factor = 10_f64.powi(d);
            let scaled = n * factor;
            let rounded = if name == "ROUNDUP" {
                if scaled >= 0.0 {
                    scaled.ceil()
                } else {
                    scaled.floor()
                }
            } else {
                scaled.trunc()
            };
            Ok(CellVal::num(rounded / factor))
        }
        "INT" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            match eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(n) => Ok(CellVal::num(n.floor())),
                Err(e) => Ok(CellVal::Error(e)),
            }
        }
        "MOD" => {
            if args.len() != 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let n = match eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(v) => v,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let d = match eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(v) => v,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            if d == 0.0 {
                return Ok(CellVal::Error("#DIV/0!".to_string()));
            }
            // Excel MOD(n, d) = n - d * INT(n / d)
            Ok(CellVal::num(n - d * (n / d).floor()))
        }
        "POWER" => {
            if args.len() != 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let base = match eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(v) => v,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let exp = match eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(v) => v,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            if base == 0.0 && exp < 0.0 {
                Ok(CellVal::Error("#DIV/0!".to_string()))
            } else {
                Ok(CellVal::num(base.powf(exp)))
            }
        }
        "SQRT" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            match eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(n) if n < 0.0 => Ok(CellVal::Error("#NUM!".to_string())),
                Ok(n) => Ok(CellVal::num(n.sqrt())),
                Err(e) => Ok(CellVal::Error(e)),
            }
        }
        "SIGN" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            match eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(n) => Ok(CellVal::num(if n > 0.0 {
                    1.0
                } else if n < 0.0 {
                    -1.0
                } else {
                    0.0
                })),
                Err(e) => Ok(CellVal::Error(e)),
            }
        }
        "PRODUCT" => Ok(
            match collect_numeric_args(
                args,
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
                false,
                false,
            )? {
                Ok(nums) => {
                    if nums.is_empty() {
                        CellVal::num(0.0)
                    } else {
                        CellVal::num(nums.into_iter().product::<f64>())
                    }
                }
                Err(e) => CellVal::Error(e),
            },
        ),
        "IFS" => {
            if args.len() < 2 || !args.len().is_multiple_of(2) {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            for pair in args.as_chunks::<2>().0 {
                let cond = eval_expr(
                    &pair[0],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                match cond.as_bool() {
                    Ok(true) => {
                        return eval_expr(
                            &pair[1],
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        );
                    }
                    Ok(false) => {}
                    Err(e) => return Ok(CellVal::Error(e)),
                }
            }
            Ok(CellVal::Error("#N/A".to_string()))
        }
        "IFNA" => {
            if args.len() != 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let primary = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if matches!(&primary, CellVal::Error(e) if e == "#N/A") {
                eval_expr(
                    &args[1],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )
            } else {
                Ok(primary)
            }
        }
        "XOR" => {
            if args.is_empty() {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let mut true_count = 0usize;
            let mut any_bool = false;
            for arg in args {
                match arg {
                    Expr::Range(s, e) => {
                        for v in eval_range_2d(
                            s,
                            e,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?
                        .into_iter()
                        .flatten()
                        {
                            match v {
                                CellVal::Bool(b) => {
                                    any_bool = true;
                                    if b {
                                        true_count += 1;
                                    }
                                }
                                CellVal::Number(n) => {
                                    any_bool = true;
                                    if n != 0.0 {
                                        true_count += 1;
                                    }
                                }
                                CellVal::Error(e) => return Ok(CellVal::Error(e)),
                                _ => {}
                            }
                        }
                    }
                    other => {
                        let v = eval_expr(
                            other,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        match v.as_bool() {
                            Ok(b) => {
                                any_bool = true;
                                if b {
                                    true_count += 1;
                                }
                            }
                            Err(e) => return Ok(CellVal::Error(e)),
                        }
                    }
                }
            }
            if !any_bool {
                Ok(CellVal::Error("#VALUE!".to_string()))
            } else {
                Ok(CellVal::Bool(true_count % 2 == 1))
            }
        }
        "ISBLANK" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(CellVal::Bool(matches!(v, CellVal::Empty)))
        }
        "ISNUMBER" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(CellVal::Bool(matches!(v, CellVal::Number(_))))
        }
        "ISERROR" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            Ok(CellVal::Bool(matches!(v, CellVal::Error(_))))
        }
        "AVERAGEIF" => {
            if args.len() != 2 && args.len() != 3 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let crit_range = match &args[0] {
                Expr::Range(s, e) => eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?,
                _ => return Ok(CellVal::Error("#VALUE!".to_string())),
            };
            let criteria = eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let avg_range = if args.len() == 3 {
                match &args[2] {
                    Expr::Range(s, e) => eval_range_2d(
                        s,
                        e,
                        sheet_scope,
                        grid,
                        cell_formulas,
                        external_sheets,
                        ctx,
                        visiting,
                        memo,
                    )?,
                    _ => return Ok(CellVal::Error("#VALUE!".to_string())),
                }
            } else {
                crit_range.clone()
            };
            let mut sum = 0.0;
            let mut count = 0usize;
            for (r, row) in crit_range.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    if matches_criteria(cell, &criteria)
                        && let Some(CellVal::Number(n)) = avg_range.get(r).and_then(|ar| ar.get(c))
                    {
                        sum += *n;
                        count += 1;
                    }
                }
            }
            if count == 0 {
                Ok(CellVal::Error("#DIV/0!".to_string()))
            } else {
                Ok(CellVal::num(sum / count as f64))
            }
        }
        "SUMIFS" => {
            if args.len() < 3 || args.len().is_multiple_of(2) {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let sum_range = match &args[0] {
                Expr::Range(s, e) => eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?,
                _ => return Ok(CellVal::Error("#VALUE!".to_string())),
            };
            let rows = sum_range.len();
            let cols = sum_range.first().map(Vec::len).unwrap_or(0);
            let mut pairs = Vec::new();
            for pair in args[1..].as_chunks::<2>().0 {
                let cr = match &pair[0] {
                    Expr::Range(s, e) => eval_range_2d(
                        s,
                        e,
                        sheet_scope,
                        grid,
                        cell_formulas,
                        external_sheets,
                        ctx,
                        visiting,
                        memo,
                    )?,
                    _ => return Ok(CellVal::Error("#VALUE!".to_string())),
                };
                if cr.len() != rows || cr.first().map(Vec::len).unwrap_or(0) != cols {
                    return Ok(CellVal::Error("#VALUE!".to_string()));
                }
                let crit = eval_expr(
                    &pair[1],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                pairs.push((cr, crit));
            }
            let mut total = 0.0;
            for (r, row) in sum_range.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    if pairs
                        .iter()
                        .all(|(cr, crit)| matches_criteria(&cr[r][c], crit))
                        && let CellVal::Number(n) = cell
                    {
                        total += *n;
                    }
                }
            }
            Ok(CellVal::num(total))
        }
        "COUNTIFS" => {
            if args.len() < 2 || !args.len().is_multiple_of(2) {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let mut pairs = Vec::new();
            let mut shape: Option<(usize, usize)> = None;
            for pair in args.as_chunks::<2>().0 {
                let cr = match &pair[0] {
                    Expr::Range(s, e) => eval_range_2d(
                        s,
                        e,
                        sheet_scope,
                        grid,
                        cell_formulas,
                        external_sheets,
                        ctx,
                        visiting,
                        memo,
                    )?,
                    _ => return Ok(CellVal::Error("#VALUE!".to_string())),
                };
                let dims = (cr.len(), cr.first().map(Vec::len).unwrap_or(0));
                if let Some(prev) = shape {
                    if prev != dims {
                        return Ok(CellVal::Error("#VALUE!".to_string()));
                    }
                } else {
                    shape = Some(dims);
                }
                let crit = eval_expr(
                    &pair[1],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?;
                pairs.push((cr, crit));
            }
            let (rows, cols) = shape.unwrap_or((0, 0));
            let mut count = 0usize;
            for r in 0..rows {
                for c in 0..cols {
                    if pairs
                        .iter()
                        .all(|(cr, crit)| matches_criteria(&cr[r][c], crit))
                    {
                        count += 1;
                    }
                }
            }
            Ok(CellVal::num(count as f64))
        }
        "LEFT" | "RIGHT" => {
            if args.is_empty() || args.len() > 2 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = v {
                return Ok(CellVal::Error(e));
            }
            let n = if args.len() == 2 {
                match eval_expr(
                    &args[1],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?
                .as_number()
                {
                    Ok(k) if k < 0.0 => return Ok(CellVal::Error("#VALUE!".to_string())),
                    Ok(k) => k.trunc() as usize,
                    Err(e) => return Ok(CellVal::Error(e)),
                }
            } else {
                1
            };
            let chars: Vec<char> = v.to_display_string().chars().collect();
            let out: String = if name == "LEFT" {
                chars.into_iter().take(n).collect()
            } else {
                let start = chars.len().saturating_sub(n);
                chars.into_iter().skip(start).collect()
            };
            Ok(CellVal::Text(out))
        }
        "MID" => {
            if args.len() != 3 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = v {
                return Ok(CellVal::Error(e));
            }
            let start_num = match eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(k) if k < 1.0 => return Ok(CellVal::Error("#VALUE!".to_string())),
                Ok(k) => (k.trunc() as usize) - 1,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let num_chars = match eval_expr(
                &args[2],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(k) if k < 0.0 => return Ok(CellVal::Error("#VALUE!".to_string())),
                Ok(k) => k.trunc() as usize,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let out: String = v
                .to_display_string()
                .chars()
                .skip(start_num)
                .take(num_chars)
                .collect();
            Ok(CellVal::Text(out))
        }
        "LOWER" | "UPPER" => {
            if args.len() != 1 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = v {
                return Ok(CellVal::Error(e));
            }
            let s = v.to_display_string();
            Ok(CellVal::Text(if name == "LOWER" {
                s.to_lowercase()
            } else {
                s.to_uppercase()
            }))
        }
        "SUBSTITUTE" => {
            if args.len() != 3 && args.len() != 4 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let text_v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let old_v = eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let new_v = eval_expr(
                &args[2],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            for v in [&text_v, &old_v, &new_v] {
                if let CellVal::Error(e) = v {
                    return Ok(CellVal::Error(e.clone()));
                }
            }
            let text = text_v.to_display_string();
            let old = old_v.to_display_string();
            let new = new_v.to_display_string();
            if old.is_empty() {
                return Ok(CellVal::Text(text));
            }
            if args.len() == 3 {
                return Ok(CellVal::Text(text.replace(&old, &new)));
            }
            let inst = match eval_expr(
                &args[3],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_number()
            {
                Ok(k) if k < 1.0 => return Ok(CellVal::Error("#VALUE!".to_string())),
                Ok(k) => k.trunc() as usize,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let mut out = String::with_capacity(text.len());
            let mut rest = text.as_str();
            let mut seen = 0usize;
            while let Some(idx) = rest.find(&old) {
                seen += 1;
                out.push_str(&rest[..idx]);
                if seen == inst {
                    out.push_str(&new);
                    out.push_str(&rest[idx + old.len()..]);
                    return Ok(CellVal::Text(out));
                }
                out.push_str(&old);
                rest = &rest[idx + old.len()..];
            }
            out.push_str(rest);
            Ok(CellVal::Text(out))
        }
        "FIND" => {
            if args.len() != 2 && args.len() != 3 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let find_v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            let within_v = eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = find_v {
                return Ok(CellVal::Error(e));
            }
            if let CellVal::Error(e) = within_v {
                return Ok(CellVal::Error(e));
            }
            let start = if args.len() == 3 {
                match eval_expr(
                    &args[2],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?
                .as_number()
                {
                    Ok(k) if k < 1.0 => return Ok(CellVal::Error("#VALUE!".to_string())),
                    Ok(k) => (k.trunc() as usize) - 1,
                    Err(e) => return Ok(CellVal::Error(e)),
                }
            } else {
                0
            };
            let needle = find_v.to_display_string();
            let hay = within_v.to_display_string();
            let hay_chars: Vec<char> = hay.chars().collect();
            if start > hay_chars.len() {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let tail: String = hay_chars[start..].iter().collect();
            match tail.find(&needle) {
                Some(byte_idx) => {
                    let char_offset = tail[..byte_idx].chars().count();
                    Ok(CellVal::num((start + char_offset + 1) as f64))
                }
                None => Ok(CellVal::Error("#VALUE!".to_string())),
            }
        }
        "TEXTJOIN" => {
            if args.len() < 3 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let delim_v = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = delim_v {
                return Ok(CellVal::Error(e));
            }
            let delim = delim_v.to_display_string();
            let ignore_empty = match eval_expr(
                &args[1],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?
            .as_bool()
            {
                Ok(b) => b,
                Err(e) => return Ok(CellVal::Error(e)),
            };
            let mut parts = Vec::new();
            for arg in &args[2..] {
                match arg {
                    Expr::Range(s, e) => {
                        for v in eval_range_2d(
                            s,
                            e,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?
                        .into_iter()
                        .flatten()
                        {
                            if let CellVal::Error(err) = v {
                                return Ok(CellVal::Error(err));
                            }
                            let s = v.to_display_string();
                            if !ignore_empty || !s.is_empty() {
                                parts.push(s);
                            }
                        }
                    }
                    other => {
                        let v = eval_expr(
                            other,
                            sheet_scope,
                            grid,
                            cell_formulas,
                            external_sheets,
                            ctx,
                            visiting,
                            memo,
                        )?;
                        if let CellVal::Error(err) = v {
                            return Ok(CellVal::Error(err));
                        }
                        let s = v.to_display_string();
                        if !ignore_empty || !s.is_empty() {
                            parts.push(s);
                        }
                    }
                }
            }
            Ok(CellVal::Text(parts.join(&delim)))
        }
        "XLOOKUP" => {
            if args.len() < 3 || args.len() > 5 {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let key = eval_expr(
                &args[0],
                sheet_scope,
                grid,
                cell_formulas,
                external_sheets,
                ctx,
                visiting,
                memo,
            )?;
            if let CellVal::Error(e) = key {
                return Ok(CellVal::Error(e));
            }
            let lookup_arr = match &args[1] {
                Expr::Range(s, e) => eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
                _ => return Ok(CellVal::Error("#VALUE!".to_string())),
            };
            let return_arr = match &args[2] {
                Expr::Range(s, e) => eval_range_2d(
                    s,
                    e,
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
                _ => return Ok(CellVal::Error("#VALUE!".to_string())),
            };
            if lookup_arr.len() != return_arr.len() {
                return Ok(CellVal::Error("#VALUE!".to_string()));
            }
            let match_mode = if args.len() == 5 && !matches!(args[4], Expr::EmptyArg) {
                match eval_expr(
                    &args[4],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )?
                .as_number()
                {
                    Ok(k) => k.trunc() as i32,
                    Err(e) => return Ok(CellVal::Error(e)),
                }
            } else {
                0
            };
            let found_idx = match match_mode {
                0 => lookup_arr.iter().position(|c| values_equal_lookup(c, &key)),
                2 => {
                    let pat = key.to_display_string();
                    lookup_arr
                        .iter()
                        .position(|c| wildcard_match_ci(&pat, &c.to_display_string()))
                }
                -1 => {
                    let mut best: Option<(usize, &CellVal)> = None;
                    for (i, c) in lookup_arr.iter().enumerate() {
                        if let Ok(ord) = excel_compare(c, &key)
                            && ord != Ordering::Greater
                            && best.is_none_or(|(_, prev)| {
                                excel_compare(c, prev).is_ok_and(|o| o == Ordering::Greater)
                            })
                        {
                            best = Some((i, c));
                        }
                    }
                    best.map(|(i, _)| i)
                }
                1 => {
                    let mut best: Option<(usize, &CellVal)> = None;
                    for (i, c) in lookup_arr.iter().enumerate() {
                        if let Ok(ord) = excel_compare(c, &key)
                            && ord != Ordering::Less
                            && best.is_none_or(|(_, prev)| {
                                excel_compare(c, prev).is_ok_and(|o| o == Ordering::Less)
                            })
                        {
                            best = Some((i, c));
                        }
                    }
                    best.map(|(i, _)| i)
                }
                _ => return Ok(CellVal::Error("#VALUE!".to_string())),
            };
            if let Some(idx) = found_idx {
                Ok(return_arr[idx].clone())
            } else if args.len() >= 4 && !matches!(args[3], Expr::EmptyArg) {
                eval_expr(
                    &args[3],
                    sheet_scope,
                    grid,
                    cell_formulas,
                    external_sheets,
                    ctx,
                    visiting,
                    memo,
                )
            } else {
                Ok(CellVal::Error("#N/A".to_string()))
            }
        }
        other => Err(RabenError::new(
            ErrorCode::ERR_FORMULA_SYNTAX,
            format!("unsupported or unknown formula function: {other}"),
        )
        .with_detail("function", other)),
    }
}
