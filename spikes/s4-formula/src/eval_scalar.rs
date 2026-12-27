//! Authoritative Excel scalar evaluator (Contract 01 §6.1, §6.5, §6.7; ADR-0005).

use crate::parser::{BinaryOp, CellRef, Expr, RangeRef, UnaryOp, parse_a1_cell, parse_formula};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fmt;

/// Unified Excel error literals (Contract 01 §6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormulaError {
    Ref,
    Div0,
    Value,
    Name,
    Na,
    Num,
    Cycle,
}

impl FormulaError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ref => "#REF!",
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Name => "#NAME?",
            Self::Na => "#N/A",
            Self::Num => "#NUM!",
            Self::Cycle => "#CYCLE!",
        }
    }

    pub fn from_literal(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "#REF!" => Some(Self::Ref),
            "#DIV/0!" => Some(Self::Div0),
            "#VALUE!" => Some(Self::Value),
            "#NAME?" => Some(Self::Name),
            "#N/A" => Some(Self::Na),
            "#NUM!" => Some(Self::Num),
            "#CYCLE!" => Some(Self::Cycle),
            _ => None,
        }
    }
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Authoritative cell value model.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(FormulaError),
}

impl CellValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Number(_) => "number",
            Self::Text(_) => "string",
            Self::Bool(_) => "boolean",
            Self::Error(_) => "error",
        }
    }

    pub fn as_error(&self) -> Option<FormulaError> {
        match self {
            Self::Error(e) => Some(*e),
            _ => None,
        }
    }

    pub fn to_excel_string(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Number(n) => format_number_excel(*n),
            Self::Text(s) => s.clone(),
            Self::Bool(b) => {
                if *b {
                    "TRUE".to_owned()
                } else {
                    "FALSE".to_owned()
                }
            }
            Self::Error(e) => e.as_str().to_owned(),
        }
    }

    /// Normalize `-0.0` to `0.0`.
    pub fn num(n: f64) -> Self {
        if !n.is_finite() {
            Self::Error(FormulaError::Num)
        } else if n == 0.0 {
            Self::Number(0.0)
        } else {
            Self::Number(n)
        }
    }
}

/// Format an `f64` using 15 significant digits (eliminates `0.1 + 0.2 = 0.30000000000000004` noise).
pub fn format_number_excel(value: f64) -> String {
    if !value.is_finite() {
        return FormulaError::Num.as_str().to_owned();
    }
    let rounded = normalize_15_sig_digits(value);
    if rounded == 0.0 {
        return "0".to_owned();
    }
    let abs = rounded.abs();
    // Avoid scientific notation for standard ranges matching Excel display.
    if (1e-4..1e15).contains(&abs) {
        let mut s = format!("{rounded:.15}");
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        // Re-format cleanly via shortest decimal of the 15-sig-digit value to strip trailing noise.
        let clean = format!("{rounded}");
        if clean.contains('e') || clean.contains('E') {
            if s == "-0" { "0".to_owned() } else { s }
        } else if clean == "-0" {
            "0".to_owned()
        } else {
            clean
        }
    } else {
        format!("{rounded}")
    }
}

/// Round an `f64` to 15 significant decimal digits (Excel IEEE-754 display/comparison precision).
pub fn normalize_15_sig_digits(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return 0.0;
    }
    let s = format!("{value:.14e}");
    let parsed = s.parse::<f64>().unwrap_or(value);
    if parsed == 0.0 { 0.0 } else { parsed }
}

/// Exact decimal half-away-from-zero rounding aligned with Excel `ROUND(number, num_digits)`.
/// Converts `number` through 15 significant digits first so decimal literals like `1.005` and `2.15`
/// do not suffer from binary floating-point undershoot (e.g. `1.00499999999999989`).
pub fn round_decimal_half_away(value: f64, num_digits: i32) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let norm = normalize_15_sig_digits(value);
    if norm == 0.0 {
        return 0.0;
    }
    let neg = norm.is_sign_negative();
    let sci = format!("{:.14e}", norm.abs());
    let (mantissa, exp_str) = match sci.split_once('e') {
        Some(pair) => pair,
        None => return norm,
    };
    let exp: i32 = match exp_str.parse() {
        Ok(e) => e,
        Err(_) => return norm,
    };
    let mut digits: Vec<u8> = Vec::with_capacity(20);
    for b in mantissa.bytes() {
        if b.is_ascii_digit() {
            digits.push(b - b'0');
        }
    }
    // After multiplying by 10^num_digits, decimal point sits after `keep` digits:
    let keep = exp + num_digits + 1;

    let result_abs = if keep <= 0 {
        // Rounding digit is at index `keep` (0 when keep == 0).
        if keep == 0 && digits[0] >= 5 {
            10f64.powi(-num_digits)
        } else {
            0.0
        }
    } else if keep as usize >= digits.len() {
        // Already fewer fractional digits than requested.
        norm.abs()
    } else {
        let keep_usize = keep as usize;
        let round_up = digits[keep_usize] >= 5;
        digits.truncate(keep_usize);
        if round_up {
            let mut carry = true;
            for d in digits.iter_mut().rev() {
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
                digits.insert(0, 1);
            }
        }
        let scaled_exp = -num_digits;
        let mut s = String::with_capacity(digits.len() + 8);
        for d in &digits {
            s.push((b'0' + *d) as char);
        }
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

/// Clock & volatile-freeze control for `TODAY()` and `NOW()` (Contract 01 §6.7).
#[derive(Debug, Clone)]
pub struct EvalClock {
    /// Current ISO date (`YYYY-MM-DD`) returned when `recalculate_volatile` is true.
    pub today_iso: String,
    /// Current ISO timestamp (`YYYY-MM-DDTHH:MM:SS`) returned when `recalculate_volatile` is true.
    pub now_iso: String,
    /// Frozen mode: when false, `TODAY()` / `NOW()` return the cell's persisted disk value.
    pub recalculate_volatile: bool,
}

impl Default for EvalClock {
    fn default() -> Self {
        Self {
            today_iso: "2026-12-26".to_owned(),
            now_iso: "2026-12-26T12:00:00".to_owned(),
            recalculate_volatile: false,
        }
    }
}

/// Evaluation context passed into scalar formula evaluation.
#[derive(Debug, Clone, Default)]
pub struct EvalContext {
    pub clock: EvalClock,
    /// Persisted disk value of the cell currently being evaluated (for frozen `TODAY()`/`NOW()`).
    pub frozen_cell_value: Option<CellValue>,
}

/// Raw cell entry inside `SheetGrid`.
#[derive(Debug, Clone)]
pub enum CellInput {
    Value(CellValue),
    Formula(String),
}

/// In-memory 2D sheet grid supporting A1 coordinates, cross-sheet references, and cycle detection.
#[derive(Debug, Clone, Default)]
pub struct SheetGrid {
    cells: HashMap<(u32, u32), CellInput>,
    cache: HashMap<(u32, u32), CellValue>,
    external_sheets: HashMap<String, SheetGrid>,
}

impl SheetGrid {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach a named upstream sheet snapshot for cross-CSV/cross-sheet formula references.
    pub fn attach_sheet(&mut self, name: impl Into<String>, sheet: SheetGrid) {
        self.external_sheets.insert(name.into(), sheet);
        self.cache.clear();
    }

    /// Clear cached values and re-evaluate every formula cell in this sheet.
    pub fn recalc_all(&mut self, ctx: &EvalContext) {
        self.cache.clear();
        let coords: Vec<(u32, u32)> = self
            .cells
            .iter()
            .filter_map(|(k, v)| match v {
                CellInput::Formula(_) => Some(*k),
                CellInput::Value(_) => None,
            })
            .collect();
        for (col, row) in coords {
            let mut visiting = HashSet::new();
            let _ = self.get_cell_value(col, row, ctx, &mut visiting);
        }
    }

    pub fn set_value_a1(&mut self, a1: &str, value: CellValue) -> Result<(), String> {
        let cell = parse_a1_cell(a1, None).ok_or_else(|| format!("invalid A1 coord '{a1}'"))?;
        self.cells
            .insert((cell.col, cell.row), CellInput::Value(value));
        self.cache.clear();
        Ok(())
    }

    pub fn set_formula_a1(&mut self, a1: &str, formula: impl Into<String>) -> Result<(), String> {
        let cell = parse_a1_cell(a1, None).ok_or_else(|| format!("invalid A1 coord '{a1}'"))?;
        self.cells
            .insert((cell.col, cell.row), CellInput::Formula(formula.into()));
        self.cache.clear();
        Ok(())
    }

    pub fn set_value(&mut self, col: u32, row: u32, value: CellValue) {
        self.cells.insert((col, row), CellInput::Value(value));
        self.cache.clear();
    }

    pub fn from_json_map(json_str: &str) -> Result<Self, String> {
        let map: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(json_str).map_err(|e| format!("invalid cells_json: {e}"))?;
        let mut grid = Self::new();
        for (k, v) in map {
            let cell = parse_a1_cell(&k, None).ok_or_else(|| format!("invalid cell key '{k}'"))?;
            match v {
                serde_json::Value::Null => {
                    grid.cells
                        .insert((cell.col, cell.row), CellInput::Value(CellValue::Empty));
                }
                serde_json::Value::Bool(b) => {
                    grid.cells
                        .insert((cell.col, cell.row), CellInput::Value(CellValue::Bool(b)));
                }
                serde_json::Value::Number(num) => {
                    let f = num
                        .as_f64()
                        .ok_or_else(|| format!("non-f64 number in {k}: {num}"))?;
                    grid.cells
                        .insert((cell.col, cell.row), CellInput::Value(CellValue::num(f)));
                }
                serde_json::Value::String(s) => {
                    if let Some(err) = FormulaError::from_literal(&s) {
                        grid.cells.insert(
                            (cell.col, cell.row),
                            CellInput::Value(CellValue::Error(err)),
                        );
                    } else if s.starts_with('=') {
                        grid.cells
                            .insert((cell.col, cell.row), CellInput::Formula(s));
                    } else {
                        grid.cells
                            .insert((cell.col, cell.row), CellInput::Value(CellValue::Text(s)));
                    }
                }
                other => {
                    return Err(format!("unsupported JSON cell value in {k}: {other}"));
                }
            }
        }
        Ok(grid)
    }

    pub fn get_cell_value(
        &mut self,
        col: u32,
        row: u32,
        ctx: &EvalContext,
        visiting: &mut HashSet<(u32, u32)>,
    ) -> CellValue {
        if let Some(cached) = self.cache.get(&(col, row)) {
            return cached.clone();
        }
        let Some(input) = self.cells.get(&(col, row)).cloned() else {
            return CellValue::Empty;
        };
        match input {
            CellInput::Value(v) => v,
            CellInput::Formula(f) => {
                if !visiting.insert((col, row)) {
                    return CellValue::Error(FormulaError::Cycle);
                }
                let val = eval_formula_internal(&f, self, ctx, visiting);
                visiting.remove(&(col, row));
                self.cache.insert((col, row), val.clone());
                val
            }
        }
    }

    pub fn eval_range_2d(
        &mut self,
        range: &RangeRef,
        ctx: &EvalContext,
        visiting: &mut HashSet<(u32, u32)>,
    ) -> Vec<Vec<CellValue>> {
        let r = range.normalized();
        if let Some(sheet_name) = &r.sheet {
            let Some(mut ext) = self.external_sheets.get(sheet_name).cloned() else {
                return vec![vec![CellValue::Error(FormulaError::Ref)]];
            };
            let mut ext_visiting = HashSet::new();
            let mut rows = Vec::with_capacity(r.height() as usize);
            for row in r.start_row..=r.end_row {
                let mut line = Vec::with_capacity(r.width() as usize);
                for col in r.start_col..=r.end_col {
                    line.push(ext.get_cell_value(col, row, ctx, &mut ext_visiting));
                }
                rows.push(line);
            }
            self.external_sheets.insert(sheet_name.clone(), ext);
            return rows;
        }
        let mut rows = Vec::with_capacity(r.height() as usize);
        for row in r.start_row..=r.end_row {
            let mut line = Vec::with_capacity(r.width() as usize);
            for col in r.start_col..=r.end_col {
                line.push(self.get_cell_value(col, row, ctx, visiting));
            }
            rows.push(line);
        }
        rows
    }

    pub fn eval_range_flat(
        &mut self,
        range: &RangeRef,
        ctx: &EvalContext,
        visiting: &mut HashSet<(u32, u32)>,
    ) -> Vec<CellValue> {
        self.eval_range_2d(range, ctx, visiting)
            .into_iter()
            .flatten()
            .collect()
    }
}

/// Evaluate a formula string against a `SheetGrid` using the default context.
pub fn eval_formula(formula: &str, grid: &mut SheetGrid) -> CellValue {
    let ctx = EvalContext::default();
    eval_formula_with_context(formula, grid, &ctx)
}

/// Evaluate a formula string with an explicit `EvalContext` (supports volatile freeze).
pub fn eval_formula_with_context(
    formula: &str,
    grid: &mut SheetGrid,
    ctx: &EvalContext,
) -> CellValue {
    let mut visiting = HashSet::new();
    eval_formula_internal(formula, grid, ctx, &mut visiting)
}

/// Evaluate a specific cell in `grid` by A1 address (tracks cycles cleanly).
pub fn eval_cell_formula(a1: &str, grid: &mut SheetGrid, ctx: &EvalContext) -> CellValue {
    let Some(cell) = parse_a1_cell(a1, None) else {
        return CellValue::Error(FormulaError::Ref);
    };
    let mut visiting = HashSet::new();
    grid.get_cell_value(cell.col, cell.row, ctx, &mut visiting)
}

fn eval_formula_internal(
    formula: &str,
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    let expr = match parse_formula(formula) {
        Ok(e) => e,
        Err(_) => return CellValue::Error(FormulaError::Value),
    };
    eval_expr(&expr, grid, ctx, visiting)
}

fn is_ascii_number_text(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strictly ASCII numeric syntax; Tibetan digits U+0F20..U+0F29 remain text (ADR-0012).
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return None;
    }
    let val = trimmed.parse::<f64>().ok()?;
    if val.is_finite() { Some(val) } else { None }
}

/// Coerce a scalar value to `f64` for arithmetic / direct numeric function arguments.
pub fn to_number_strict(val: &CellValue) -> Result<f64, FormulaError> {
    match val {
        CellValue::Empty => Ok(0.0),
        CellValue::Number(n) => {
            if n.is_finite() {
                Ok(*n)
            } else {
                Err(FormulaError::Num)
            }
        }
        CellValue::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        CellValue::Text(s) => is_ascii_number_text(s).ok_or(FormulaError::Value),
        CellValue::Error(e) => Err(*e),
    }
}

/// Coerce a value to `bool` for logical operations.
pub fn to_bool_strict(val: &CellValue) -> Result<bool, FormulaError> {
    match val {
        CellValue::Empty => Ok(false),
        CellValue::Bool(b) => Ok(*b),
        CellValue::Number(n) => Ok(*n != 0.0),
        CellValue::Text(s) => match s.trim().to_ascii_uppercase().as_str() {
            "TRUE" => Ok(true),
            "FALSE" => Ok(false),
            _ => Err(FormulaError::Value),
        },
        CellValue::Error(e) => Err(*e),
    }
}

/// Excel cross-type ordering for comparisons (`=`, `<>`, `<`, `<=`, `>`, `>=`).
/// Empty compares equal to 0, "", or FALSE depending on the other operand.
/// In Excel, Number < Text < Bool when types differ.
fn excel_compare(a: &CellValue, b: &CellValue) -> Result<std::cmp::Ordering, FormulaError> {
    if let CellValue::Error(e) = a {
        return Err(*e);
    }
    if let CellValue::Error(e) = b {
        return Err(*e);
    }
    use std::cmp::Ordering;
    match (a, b) {
        (CellValue::Empty, CellValue::Empty) => Ok(Ordering::Equal),
        (CellValue::Empty, CellValue::Number(y)) => {
            let x = 0.0;
            Ok(normalize_15_sig_digits(x)
                .partial_cmp(&normalize_15_sig_digits(*y))
                .unwrap_or(Ordering::Equal))
        }
        (CellValue::Number(x), CellValue::Empty) => Ok(normalize_15_sig_digits(*x)
            .partial_cmp(&normalize_15_sig_digits(0.0))
            .unwrap_or(Ordering::Equal)),
        (CellValue::Empty, CellValue::Text(s)) => Ok("".cmp(s.to_lowercase().as_str())),
        (CellValue::Text(s), CellValue::Empty) => Ok(s.to_lowercase().as_str().cmp("")),
        (CellValue::Empty, CellValue::Bool(y)) => Ok(false.cmp(y)),
        (CellValue::Bool(x), CellValue::Empty) => Ok(x.cmp(&false)),
        (CellValue::Number(x), CellValue::Number(y)) => Ok(normalize_15_sig_digits(*x)
            .partial_cmp(&normalize_15_sig_digits(*y))
            .unwrap_or(Ordering::Equal)),
        (CellValue::Text(x), CellValue::Text(y)) => Ok(x.to_lowercase().cmp(&y.to_lowercase())),
        (CellValue::Bool(x), CellValue::Bool(y)) => Ok(x.cmp(y)),
        // Mixed non-empty types: Number < Text < Bool
        (CellValue::Number(_), CellValue::Text(_))
        | (CellValue::Number(_), CellValue::Bool(_))
        | (CellValue::Text(_), CellValue::Bool(_)) => Ok(Ordering::Less),
        (CellValue::Text(_), CellValue::Number(_))
        | (CellValue::Bool(_), CellValue::Number(_))
        | (CellValue::Bool(_), CellValue::Text(_)) => Ok(Ordering::Greater),
        (CellValue::Error(e), _) | (_, CellValue::Error(e)) => Err(*e),
    }
}

fn eval_cell_ref(
    cell: &CellRef,
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    if let Some(sheet_name) = &cell.sheet {
        let Some(mut ext) = grid.external_sheets.get(sheet_name).cloned() else {
            return CellValue::Error(FormulaError::Ref);
        };
        let mut ext_visiting = HashSet::new();
        let val = ext.get_cell_value(cell.col, cell.row, ctx, &mut ext_visiting);
        grid.external_sheets.insert(sheet_name.clone(), ext);
        return val;
    }
    grid.get_cell_value(cell.col, cell.row, ctx, visiting)
}

fn eval_expr(
    expr: &Expr,
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    match expr {
        Expr::Number(n) => CellValue::num(*n),
        Expr::Text(s) => CellValue::Text(s.clone()),
        Expr::Bool(b) => CellValue::Bool(*b),
        Expr::ErrorLiteral(e) => {
            CellValue::Error(FormulaError::from_literal(e).unwrap_or(FormulaError::Value))
        }
        Expr::EmptyArg => CellValue::Empty,
        Expr::Cell(cell) => eval_cell_ref(cell, grid, ctx, visiting),
        Expr::Range(_) => CellValue::Error(FormulaError::Value),
        Expr::ColumnRef(_) => CellValue::Error(FormulaError::Name),
        Expr::Unary { op, expr } => {
            let v = eval_expr(expr, grid, ctx, visiting);
            let n = match to_number_strict(&v) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            match op {
                UnaryOp::Plus => CellValue::num(n),
                UnaryOp::Minus => CellValue::num(-n),
                UnaryOp::Percent => CellValue::num(n / 100.0),
            }
        }
        Expr::Binary { op, left, right } => {
            let lv = eval_expr(left, grid, ctx, visiting);
            if let CellValue::Error(e) = lv {
                return CellValue::Error(e);
            }
            let rv = eval_expr(right, grid, ctx, visiting);
            if let CellValue::Error(e) = rv {
                return CellValue::Error(e);
            }
            match op {
                BinaryOp::Concat => {
                    CellValue::Text(format!("{}{}", lv.to_excel_string(), rv.to_excel_string()))
                }
                BinaryOp::Eq
                | BinaryOp::Neq
                | BinaryOp::Lt
                | BinaryOp::Lte
                | BinaryOp::Gt
                | BinaryOp::Gte => {
                    let ord = match excel_compare(&lv, &rv) {
                        Ok(o) => o,
                        Err(e) => return CellValue::Error(e),
                    };
                    use std::cmp::Ordering;
                    let b = match op {
                        BinaryOp::Eq => ord == Ordering::Equal,
                        BinaryOp::Neq => ord != Ordering::Equal,
                        BinaryOp::Lt => ord == Ordering::Less,
                        BinaryOp::Lte => ord != Ordering::Greater,
                        BinaryOp::Gt => ord == Ordering::Greater,
                        BinaryOp::Gte => ord != Ordering::Less,
                        _ => unreachable!(),
                    };
                    CellValue::Bool(b)
                }
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Pow => {
                    let l = match to_number_strict(&lv) {
                        Ok(n) => n,
                        Err(e) => return CellValue::Error(e),
                    };
                    let r = match to_number_strict(&rv) {
                        Ok(n) => n,
                        Err(e) => return CellValue::Error(e),
                    };
                    match op {
                        BinaryOp::Add => CellValue::num(l + r),
                        BinaryOp::Sub => CellValue::num(l - r),
                        BinaryOp::Mul => CellValue::num(l * r),
                        BinaryOp::Div => {
                            if r == 0.0 {
                                CellValue::Error(FormulaError::Div0)
                            } else {
                                CellValue::num(l / r)
                            }
                        }
                        BinaryOp::Pow => {
                            if l == 0.0 && r < 0.0 {
                                CellValue::Error(FormulaError::Div0)
                            } else {
                                CellValue::num(l.powf(r))
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }
        Expr::Call { name, args } => eval_call(name, args, grid, ctx, visiting),
    }
}

/// Helper: collect numeric arguments for SUM/AVERAGE/COUNT/MIN/MAX.
/// Follows exact Excel distinction:
/// - Range / Cell references ignore text, booleans, and empty cells (and propagate errors unless `ignore_errors`).
/// - Direct scalar arguments coerce booleans (`TRUE=1`, `FALSE=0`) and ASCII numeric strings.
fn collect_numeric_args(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
    ignore_errors: bool,
    ignore_direct_bad_text: bool,
) -> Result<Vec<f64>, FormulaError> {
    let mut nums = Vec::new();
    for arg in args {
        match arg {
            Expr::Range(range) => {
                for v in grid.eval_range_flat(range, ctx, visiting) {
                    match v {
                        CellValue::Number(n) => nums.push(n),
                        CellValue::Error(e) => {
                            if !ignore_errors {
                                return Err(e);
                            }
                        }
                        CellValue::Empty | CellValue::Text(_) | CellValue::Bool(_) => {}
                    }
                }
            }
            Expr::Cell(cell) => {
                let v = eval_cell_ref(cell, grid, ctx, visiting);
                match v {
                    CellValue::Number(n) => nums.push(n),
                    CellValue::Error(e) => {
                        if !ignore_errors {
                            return Err(e);
                        }
                    }
                    CellValue::Empty | CellValue::Text(_) | CellValue::Bool(_) => {}
                }
            }
            Expr::Call { name, args } if name == "INDEX" => {
                for v in eval_index_slice(args, grid, ctx, visiting)? {
                    match v {
                        CellValue::Number(n) => nums.push(n),
                        CellValue::Error(e) => {
                            if !ignore_errors {
                                return Err(e);
                            }
                        }
                        CellValue::Empty | CellValue::Text(_) | CellValue::Bool(_) => {}
                    }
                }
            }
            Expr::EmptyArg => nums.push(0.0),
            other => {
                let v = eval_expr(other, grid, ctx, visiting);
                match v {
                    CellValue::Number(n) => nums.push(n),
                    CellValue::Bool(b) => nums.push(if b { 1.0 } else { 0.0 }),
                    CellValue::Empty => nums.push(0.0),
                    CellValue::Text(s) => {
                        if let Some(n) = is_ascii_number_text(&s) {
                            nums.push(n);
                        } else if !ignore_direct_bad_text {
                            return Err(FormulaError::Value);
                        }
                    }
                    CellValue::Error(e) => {
                        if !ignore_errors {
                            return Err(e);
                        }
                    }
                }
            }
        }
    }
    Ok(nums)
}

fn eval_call(
    name: &str,
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    match name {
        "SUM" => match collect_numeric_args(args, grid, ctx, visiting, false, false) {
            Ok(nums) => CellValue::num(nums.into_iter().sum::<f64>()),
            Err(e) => CellValue::Error(e),
        },
        "AVERAGE" => match collect_numeric_args(args, grid, ctx, visiting, false, false) {
            Ok(nums) => {
                if nums.is_empty() {
                    CellValue::Error(FormulaError::Div0)
                } else {
                    CellValue::num(nums.iter().sum::<f64>() / nums.len() as f64)
                }
            }
            Err(e) => CellValue::Error(e),
        },
        "COUNT" => match collect_numeric_args(args, grid, ctx, visiting, true, true) {
            Ok(nums) => CellValue::num(nums.len() as f64),
            Err(e) => CellValue::Error(e),
        },
        "COUNTA" => {
            let mut count = 0usize;
            for arg in args {
                match arg {
                    Expr::Range(range) => {
                        for v in grid.eval_range_flat(range, ctx, visiting) {
                            if !matches!(v, CellValue::Empty) {
                                count += 1;
                            }
                        }
                    }
                    Expr::Cell(cell) => {
                        if !matches!(eval_cell_ref(cell, grid, ctx, visiting), CellValue::Empty) {
                            count += 1;
                        }
                    }
                    Expr::EmptyArg => {}
                    other => {
                        let v = eval_expr(other, grid, ctx, visiting);
                        if !matches!(v, CellValue::Empty) {
                            count += 1;
                        }
                    }
                }
            }
            CellValue::num(count as f64)
        }
        "MIN" => match collect_numeric_args(args, grid, ctx, visiting, false, false) {
            Ok(nums) => nums
                .into_iter()
                .reduce(f64::min)
                .map(CellValue::num)
                .unwrap_or(CellValue::Number(0.0)),
            Err(e) => CellValue::Error(e),
        },
        "MAX" => match collect_numeric_args(args, grid, ctx, visiting, false, false) {
            Ok(nums) => nums
                .into_iter()
                .reduce(f64::max)
                .map(CellValue::num)
                .unwrap_or(CellValue::Number(0.0)),
            Err(e) => CellValue::Error(e),
        },
        "ROUND" => {
            if args.len() != 2 {
                return CellValue::Error(FormulaError::Value);
            }
            let val = eval_expr(&args[0], grid, ctx, visiting);
            let num = match to_number_strict(&val) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let dig_val = eval_expr(&args[1], grid, ctx, visiting);
            let dig_f = match to_number_strict(&dig_val) {
                Ok(n) => n,
                Err(e) => return CellValue::Error(e),
            };
            let digits = dig_f.trunc() as i32;
            CellValue::num(round_decimal_half_away(num, digits))
        }
        "ABS" => {
            if args.len() != 1 {
                return CellValue::Error(FormulaError::Value);
            }
            let val = eval_expr(&args[0], grid, ctx, visiting);
            match to_number_strict(&val) {
                Ok(n) => CellValue::num(n.abs()),
                Err(e) => CellValue::Error(e),
            }
        }
        "IF" => {
            if !(2..=3).contains(&args.len()) {
                return CellValue::Error(FormulaError::Value);
            }
            let cond_val = eval_expr(&args[0], grid, ctx, visiting);
            let cond = match to_bool_strict(&cond_val) {
                Ok(b) => b,
                Err(e) => return CellValue::Error(e),
            };
            let branch = if cond {
                &args[1]
            } else if args.len() == 3 {
                &args[2]
            } else {
                return CellValue::Bool(false);
            };
            if matches!(branch, Expr::EmptyArg) {
                CellValue::Number(0.0)
            } else {
                eval_expr(branch, grid, ctx, visiting)
            }
        }
        "AND" => eval_logical_agg(args, true, grid, ctx, visiting),
        "OR" => eval_logical_agg(args, false, grid, ctx, visiting),
        "NOT" => {
            if args.len() != 1 {
                return CellValue::Error(FormulaError::Value);
            }
            let v = eval_expr(&args[0], grid, ctx, visiting);
            match to_bool_strict(&v) {
                Ok(b) => CellValue::Bool(!b),
                Err(e) => CellValue::Error(e),
            }
        }
        "IFERROR" => {
            if args.len() != 2 {
                return CellValue::Error(FormulaError::Value);
            }
            let v = eval_expr(&args[0], grid, ctx, visiting);
            if matches!(v, CellValue::Error(_)) {
                if matches!(args[1], Expr::EmptyArg) {
                    CellValue::Number(0.0)
                } else {
                    eval_expr(&args[1], grid, ctx, visiting)
                }
            } else if matches!(v, CellValue::Empty) {
                CellValue::Number(0.0)
            } else {
                v
            }
        }
        "COUNTIF" => eval_countif(args, grid, ctx, visiting),
        "SUMIF" => eval_sumif(args, grid, ctx, visiting),
        "VLOOKUP" => eval_vlookup(args, grid, ctx, visiting),
        "INDEX" => eval_index(args, grid, ctx, visiting),
        "MATCH" => eval_match(args, grid, ctx, visiting),
        "CONCAT" => eval_concat(args, grid, ctx, visiting),
        "LEN" => {
            if args.len() != 1 {
                return CellValue::Error(FormulaError::Value);
            }
            let v = eval_expr(&args[0], grid, ctx, visiting);
            if let CellValue::Error(e) = v {
                return CellValue::Error(e);
            }
            // Excel LEN counts UTF-16 code units.
            CellValue::num(v.to_excel_string().encode_utf16().count() as f64)
        }
        "TRIM" => {
            if args.len() != 1 {
                return CellValue::Error(FormulaError::Value);
            }
            let v = eval_expr(&args[0], grid, ctx, visiting);
            if let CellValue::Error(e) = v {
                return CellValue::Error(e);
            }
            // Excel TRIM strips leading/trailing ASCII 0x20 and collapses internal ASCII 0x20 runs only.
            let s = v.to_excel_string();
            let trimmed = trim_excel_ascii_spaces(&s);
            CellValue::Text(trimmed)
        }
        "TODAY" => {
            if !args.is_empty() {
                return CellValue::Error(FormulaError::Value);
            }
            if !ctx.clock.recalculate_volatile
                && let Some(frozen) = &ctx.frozen_cell_value
            {
                return frozen.clone();
            }
            CellValue::Text(ctx.clock.today_iso.clone())
        }
        "NOW" => {
            if !args.is_empty() {
                return CellValue::Error(FormulaError::Value);
            }
            if !ctx.clock.recalculate_volatile
                && let Some(frozen) = &ctx.frozen_cell_value
            {
                return frozen.clone();
            }
            CellValue::Text(ctx.clock.now_iso.clone())
        }
        _ => CellValue::Error(FormulaError::Name),
    }
}

fn trim_excel_ascii_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true; // skip leading ASCII spaces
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

fn eval_logical_agg(
    args: &[Expr],
    is_and: bool,
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    let mut found_any = false;
    let mut acc = is_and;
    let mut first_err: Option<FormulaError> = None;
    for arg in args {
        match arg {
            Expr::Range(range) => {
                for v in grid.eval_range_flat(range, ctx, visiting) {
                    match v {
                        CellValue::Bool(b) => {
                            found_any = true;
                            acc = if is_and { acc && b } else { acc || b };
                        }
                        CellValue::Number(n) => {
                            found_any = true;
                            let b = n != 0.0;
                            acc = if is_and { acc && b } else { acc || b };
                        }
                        CellValue::Error(e) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                        }
                        CellValue::Empty | CellValue::Text(_) => {}
                    }
                }
            }
            Expr::Cell(cell) => {
                let v = eval_cell_ref(cell, grid, ctx, visiting);
                match v {
                    CellValue::Bool(b) => {
                        found_any = true;
                        acc = if is_and { acc && b } else { acc || b };
                    }
                    CellValue::Number(n) => {
                        found_any = true;
                        let b = n != 0.0;
                        acc = if is_and { acc && b } else { acc || b };
                    }
                    CellValue::Error(e) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                    CellValue::Empty | CellValue::Text(_) => {}
                }
            }
            other => {
                let v = eval_expr(other, grid, ctx, visiting);
                match to_bool_strict(&v) {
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
    if let Some(e) = first_err {
        CellValue::Error(e)
    } else if !found_any {
        CellValue::Error(FormulaError::Value)
    } else {
        CellValue::Bool(acc)
    }
}

/// Match Excel wildcard pattern (`*`, `?`, and `~` escape for `~*`, `~?`, `~~`), case-insensitive.
fn wildcard_match_ci(pattern: &str, text: &str) -> bool {
    let mut re_str = String::from("(?is)^");
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '~' => {
                if let Some(next) = chars.next() {
                    re_str.push_str(&regex::escape(&next.to_string()));
                } else {
                    re_str.push('~');
                }
            }
            '*' => re_str.push_str(".*"),
            '?' => re_str.push('.'),
            other => re_str.push_str(&regex::escape(&other.to_string())),
        }
    }
    re_str.push('$');
    Regex::new(&re_str)
        .map(|re| re.is_match(text))
        .unwrap_or(false)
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

fn matches_criteria(cell: &CellValue, criteria: &CellValue) -> bool {
    match criteria {
        CellValue::Empty => matches!(cell, CellValue::Empty),
        CellValue::Error(e) => matches!(cell, CellValue::Error(ce) if ce == e),
        CellValue::Bool(b) => matches!(cell, CellValue::Bool(cb) if cb == b),
        CellValue::Number(target) => match cell {
            CellValue::Number(n) => normalize_15_sig_digits(*n) == normalize_15_sig_digits(*target),
            CellValue::Text(s) => is_ascii_number_text(s)
                .is_some_and(|n| normalize_15_sig_digits(n) == normalize_15_sig_digits(*target)),
            _ => false,
        },
        CellValue::Text(raw) => {
            if raw.is_empty() {
                return matches!(cell, CellValue::Empty)
                    || matches!(cell, CellValue::Text(s) if s.is_empty());
            }
            if let Some(err) = FormulaError::from_literal(raw) {
                return matches!(cell, CellValue::Error(ce) if *ce == err);
            }
            // Check comparison operator prefix: >=, <=, <>, >, <, =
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
                return !matches!(cell, CellValue::Empty);
            }
            if op == "=" && rest.is_empty() {
                return matches!(cell, CellValue::Empty);
            }

            if !op.is_empty() {
                if let Some(target) = is_ascii_number_text(rest) {
                    if let CellValue::Number(n) = cell {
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
                    } else {
                        return op == "<>";
                    }
                }
                if let Some(err) = FormulaError::from_literal(rest) {
                    let eq = matches!(cell, CellValue::Error(ce) if *ce == err);
                    return if op == "<>" {
                        !eq
                    } else if op == "=" {
                        eq
                    } else {
                        false
                    };
                }
                // Text comparison for = / <>
                let cell_text = cell.to_excel_string();
                let is_eq = if has_unescaped_wildcard(rest) || rest.contains('~') {
                    matches!(cell, CellValue::Text(_)) && wildcard_match_ci(rest, &cell_text)
                } else {
                    match cell {
                        CellValue::Text(s) => s.to_lowercase() == rest.to_lowercase(),
                        _ => false,
                    }
                };
                return match op {
                    "=" => is_eq,
                    "<>" => !is_eq,
                    ">" => {
                        matches!(cell, CellValue::Text(s) if s.to_lowercase() > rest.to_lowercase())
                    }
                    ">=" => {
                        matches!(cell, CellValue::Text(s) if s.to_lowercase() >= rest.to_lowercase())
                    }
                    "<" => {
                        matches!(cell, CellValue::Text(s) if s.to_lowercase() < rest.to_lowercase())
                    }
                    "<=" => {
                        matches!(cell, CellValue::Text(s) if s.to_lowercase() <= rest.to_lowercase())
                    }
                    _ => false,
                };
            }

            // Plain text criteria: support wildcards & ~ escapes, or numeric string equality
            if let Some(target) = is_ascii_number_text(raw)
                && let CellValue::Number(n) = cell
            {
                return normalize_15_sig_digits(*n) == normalize_15_sig_digits(target);
            }
            if has_unescaped_wildcard(raw) || raw.contains('~') {
                matches!(cell, CellValue::Text(s) if wildcard_match_ci(raw, s))
            } else {
                matches!(cell, CellValue::Text(s) if s.to_lowercase() == raw.to_lowercase())
            }
        }
    }
}

fn eval_range_or_single(
    expr: &Expr,
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> Result<Vec<CellValue>, FormulaError> {
    match expr {
        Expr::Range(r) => Ok(grid.eval_range_flat(r, ctx, visiting)),
        Expr::Cell(c) => Ok(vec![eval_cell_ref(c, grid, ctx, visiting)]),
        _ => Err(FormulaError::Value),
    }
}

fn eval_countif(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    if args.len() != 2 {
        return CellValue::Error(FormulaError::Value);
    }
    let vals = match eval_range_or_single(&args[0], grid, ctx, visiting) {
        Ok(v) => v,
        Err(e) => return CellValue::Error(e),
    };
    let criteria = eval_expr(&args[1], grid, ctx, visiting);
    let count = vals
        .iter()
        .filter(|v| matches_criteria(v, &criteria))
        .count();
    CellValue::num(count as f64)
}

fn eval_sumif(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    if !(2..=3).contains(&args.len()) {
        return CellValue::Error(FormulaError::Value);
    }
    let crit_vals = match eval_range_or_single(&args[0], grid, ctx, visiting) {
        Ok(v) => v,
        Err(e) => return CellValue::Error(e),
    };
    let criteria = eval_expr(&args[1], grid, ctx, visiting);
    let sum_vals = if args.len() == 3 {
        match eval_range_or_single(&args[2], grid, ctx, visiting) {
            Ok(v) => v,
            Err(e) => return CellValue::Error(e),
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
                CellValue::Number(n) => total += n,
                CellValue::Error(e) => return CellValue::Error(*e),
                _ => {}
            }
        }
    }
    CellValue::num(total)
}

fn values_equal_lookup(candidate: &CellValue, key: &CellValue) -> bool {
    match (candidate, key) {
        (CellValue::Text(c), CellValue::Text(k)) => {
            if has_unescaped_wildcard(k) || k.contains('~') {
                wildcard_match_ci(k, c)
            } else {
                c.to_lowercase() == k.to_lowercase()
            }
        }
        (CellValue::Number(a), CellValue::Number(b)) => {
            normalize_15_sig_digits(*a) == normalize_15_sig_digits(*b)
        }
        (CellValue::Bool(a), CellValue::Bool(b)) => a == b,
        (CellValue::Empty, CellValue::Empty) => true,
        _ => false,
    }
}

fn eval_vlookup(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    if !(3..=4).contains(&args.len()) {
        return CellValue::Error(FormulaError::Value);
    }
    let key = eval_expr(&args[0], grid, ctx, visiting);
    if let CellValue::Error(e) = key {
        return CellValue::Error(e);
    }
    let table = match &args[1] {
        Expr::Range(r) => grid.eval_range_2d(r, ctx, visiting),
        _ => return CellValue::Error(FormulaError::Value),
    };
    let col_val = eval_expr(&args[2], grid, ctx, visiting);
    let col_idx = match to_number_strict(&col_val) {
        Ok(n) => n.trunc() as i64,
        Err(e) => return CellValue::Error(e),
    };
    if col_idx < 1 {
        return CellValue::Error(FormulaError::Value);
    }
    let width = table.first().map(|r| r.len()).unwrap_or(0) as i64;
    if col_idx > width {
        return CellValue::Error(FormulaError::Ref);
    }
    let approx = if args.len() == 4 {
        let m = eval_expr(&args[3], grid, ctx, visiting);
        match to_bool_strict(&m) {
            Ok(b) => b,
            Err(e) => return CellValue::Error(e),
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
                return match row.get(col_0).cloned().unwrap_or(CellValue::Empty) {
                    CellValue::Empty => CellValue::Number(0.0),
                    other => other,
                };
            }
        }
        CellValue::Error(FormulaError::Na)
    } else {
        let mut best: Option<&Vec<CellValue>> = None;
        for row in &table {
            let Some(cand) = row.first() else {
                continue;
            };
            if matches!(cand, CellValue::Empty | CellValue::Error(_)) {
                continue;
            }
            if let Ok(ord) = excel_compare(cand, &key)
                && ord != std::cmp::Ordering::Greater
            {
                // Only compare same-type entries in approximate mode
                let same_kind = std::mem::discriminant(cand) == std::mem::discriminant(&key);
                if same_kind {
                    best = Some(row);
                }
            }
        }
        best.and_then(|row| row.get(col_0).cloned())
            .unwrap_or(CellValue::Error(FormulaError::Na))
    }
}

fn eval_index_slice(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> Result<Vec<CellValue>, FormulaError> {
    if !(2..=3).contains(&args.len()) {
        return Err(FormulaError::Value);
    }
    let table = match &args[0] {
        Expr::Range(r) => grid.eval_range_2d(r, ctx, visiting),
        Expr::Cell(c) => vec![vec![eval_cell_ref(c, grid, ctx, visiting)]],
        _ => return Err(FormulaError::Value),
    };
    let nrows = table.len() as i64;
    let ncols = table.first().map(|r| r.len()).unwrap_or(0) as i64;
    let row_arg = eval_expr(&args[1], grid, ctx, visiting);
    let row_num = to_number_strict(&row_arg)?.trunc() as i64;
    if row_num < 0 {
        return Err(FormulaError::Value);
    }
    if args.len() == 2 {
        if row_num == 0 {
            return Ok(table.into_iter().flatten().collect());
        }
        if nrows == 1 {
            if row_num > ncols {
                return Err(FormulaError::Ref);
            }
            return Ok(vec![table[0][(row_num - 1) as usize].clone()]);
        }
        if row_num > nrows {
            return Err(FormulaError::Ref);
        }
        return Ok(vec![table[(row_num - 1) as usize][0].clone()]);
    }
    let col_arg = eval_expr(&args[2], grid, ctx, visiting);
    let col_num = to_number_strict(&col_arg)?.trunc() as i64;
    if col_num < 0 {
        return Err(FormulaError::Value);
    }
    if row_num > nrows || col_num > ncols {
        return Err(FormulaError::Ref);
    }
    match (row_num, col_num) {
        (0, 0) => Ok(table.into_iter().flatten().collect()),
        (0, c) => Ok(table
            .into_iter()
            .map(|r| r[(c - 1) as usize].clone())
            .collect()),
        (r, 0) => Ok(table[(r - 1) as usize].clone()),
        (r, c) => Ok(vec![table[(r - 1) as usize][(c - 1) as usize].clone()]),
    }
}

fn eval_index(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    match eval_index_slice(args, grid, ctx, visiting) {
        Ok(vals) if vals.len() == 1 => match vals.into_iter().next().unwrap() {
            CellValue::Empty => CellValue::Number(0.0),
            other => other,
        },
        Ok(_) => CellValue::Error(FormulaError::Value),
        Err(e) => CellValue::Error(e),
    }
}

fn eval_match(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    if !(2..=3).contains(&args.len()) {
        return CellValue::Error(FormulaError::Value);
    }
    let key = eval_expr(&args[0], grid, ctx, visiting);
    if let CellValue::Error(e) = key {
        return CellValue::Error(e);
    }
    let table = match &args[1] {
        Expr::Range(r) => grid.eval_range_2d(r, ctx, visiting),
        Expr::Cell(c) => vec![vec![eval_cell_ref(c, grid, ctx, visiting)]],
        _ => return CellValue::Error(FormulaError::Na),
    };
    let nrows = table.len();
    let ncols = table.first().map(|r| r.len()).unwrap_or(0);
    if nrows > 1 && ncols > 1 {
        return CellValue::Error(FormulaError::Na);
    }
    let items: Vec<CellValue> = table.into_iter().flatten().collect();
    let match_type = if args.len() == 3 {
        let m = eval_expr(&args[2], grid, ctx, visiting);
        match to_number_strict(&m) {
            Ok(n) => {
                if n > 0.0 {
                    1
                } else if n < 0.0 {
                    -1
                } else {
                    0
                }
            }
            Err(e) => return CellValue::Error(e),
        }
    } else {
        1
    };

    match match_type {
        0 => {
            for (i, item) in items.iter().enumerate() {
                if values_equal_lookup(item, &key) {
                    return CellValue::num((i + 1) as f64);
                }
            }
            CellValue::Error(FormulaError::Na)
        }
        1 => {
            let mut best: Option<usize> = None;
            for (i, item) in items.iter().enumerate() {
                if std::mem::discriminant(item) != std::mem::discriminant(&key) {
                    continue;
                }
                if let Ok(ord) = excel_compare(item, &key)
                    && ord != std::cmp::Ordering::Greater
                {
                    best = Some(i + 1);
                }
            }
            best.map(|i| CellValue::num(i as f64))
                .unwrap_or(CellValue::Error(FormulaError::Na))
        }
        -1 => {
            let mut best: Option<usize> = None;
            for (i, item) in items.iter().enumerate() {
                if std::mem::discriminant(item) != std::mem::discriminant(&key) {
                    continue;
                }
                if let Ok(ord) = excel_compare(item, &key)
                    && ord != std::cmp::Ordering::Less
                {
                    best = Some(i + 1);
                }
            }
            best.map(|i| CellValue::num(i as f64))
                .unwrap_or(CellValue::Error(FormulaError::Na))
        }
        _ => CellValue::Error(FormulaError::Na),
    }
}

fn eval_concat(
    args: &[Expr],
    grid: &mut SheetGrid,
    ctx: &EvalContext,
    visiting: &mut HashSet<(u32, u32)>,
) -> CellValue {
    let mut out = String::new();
    for arg in args {
        match arg {
            Expr::Range(r) => {
                for v in grid.eval_range_flat(r, ctx, visiting) {
                    if let CellValue::Error(e) = v {
                        return CellValue::Error(e);
                    }
                    out.push_str(&v.to_excel_string());
                }
            }
            Expr::Cell(c) => {
                let v = eval_cell_ref(c, grid, ctx, visiting);
                if let CellValue::Error(e) = v {
                    return CellValue::Error(e);
                }
                out.push_str(&v.to_excel_string());
            }
            Expr::EmptyArg => {}
            other => {
                let v = eval_expr(other, grid, ctx, visiting);
                if let CellValue::Error(e) = v {
                    return CellValue::Error(e);
                }
                out.push_str(&v.to_excel_string());
            }
        }
    }
    CellValue::Text(out)
}
