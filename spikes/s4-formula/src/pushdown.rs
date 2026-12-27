//! Polars vectorized pushdown whitelist with guaranteed zero-divergence fallback to
//! authoritative Excel scalar evaluation (ADR-0005).

use crate::eval_scalar::{
    CellValue, EvalContext, FormulaError, SheetGrid, eval_formula, round_decimal_half_away,
};
use crate::parser::{BinaryOp, Expr, UnaryOp, parse_formula};
use polars_core::prelude::*;
use polars_lazy::prelude::*;
use polars_ops::series::RoundMode;

/// Pushdown outcome distinguishing native Polars execution vs safe scalar fallback.
#[derive(Debug, Clone, PartialEq)]
pub struct PushdownResult {
    pub value: CellValue,
    pub used_polars: bool,
}

fn try_extract_numeric_opt_vec(values: &[CellValue]) -> Option<Vec<Option<f64>>> {
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        match v {
            CellValue::Number(n) if n.is_finite() => out.push(Some(*n)),
            CellValue::Empty => out.push(None),
            // Mixed text/bool/error cells fall back cleanly to the scalar authority.
            _ => return None,
        }
    }
    Some(out)
}

fn scalar_range_eval(values: &[CellValue], fn_name: &str) -> CellValue {
    let mut grid = SheetGrid::new();
    for (idx, v) in values.iter().enumerate() {
        grid.set_value(0, idx as u32, v.clone());
    }
    if values.is_empty() {
        return match fn_name {
            "SUM" | "COUNT" => CellValue::Number(0.0),
            "AVERAGE" => CellValue::Error(FormulaError::Div0),
            _ => CellValue::Error(FormulaError::Value),
        };
    }
    let formula = format!("={fn_name}(A1:A{})", values.len());
    eval_formula(&formula, &mut grid)
}

/// Whitelisted `SUM` over a column slice: pushes down pure numeric/empty columns to Polars.
pub fn pushdown_sum(values: &[CellValue]) -> PushdownResult {
    if let Some(opt_nums) = try_extract_numeric_opt_vec(values) {
        let h = opt_nums.len();
        let s = Series::new("x".into(), opt_nums);
        let df = DataFrame::new(h, vec![s.into()]).expect("single-col df");
        let res = df
            .lazy()
            .select([col("x").sum().alias("out")])
            .collect()
            .expect("polars sum");
        let sum = res
            .column("out")
            .unwrap()
            .cast(&DataType::Float64)
            .unwrap()
            .f64()
            .unwrap()
            .get(0)
            .unwrap_or(0.0);
        PushdownResult {
            value: CellValue::num(sum),
            used_polars: true,
        }
    } else {
        PushdownResult {
            value: scalar_range_eval(values, "SUM"),
            used_polars: false,
        }
    }
}

/// Whitelisted `AVERAGE` over a column slice.
pub fn pushdown_average(values: &[CellValue]) -> PushdownResult {
    if let Some(opt_nums) = try_extract_numeric_opt_vec(values) {
        let h = opt_nums.len();
        let s = Series::new("x".into(), opt_nums);
        let df = DataFrame::new(h, vec![s.into()]).expect("single-col df");
        let res = df
            .lazy()
            .select([col("x").mean().alias("out"), col("x").count().alias("cnt")])
            .collect()
            .expect("polars avg");
        let cnt = res
            .column("cnt")
            .unwrap()
            .u32()
            .unwrap()
            .get(0)
            .unwrap_or(0);
        let value = if cnt == 0 {
            CellValue::Error(FormulaError::Div0)
        } else {
            let avg = res
                .column("out")
                .unwrap()
                .cast(&DataType::Float64)
                .unwrap()
                .f64()
                .unwrap()
                .get(0)
                .unwrap_or(0.0);
            CellValue::num(avg)
        };
        PushdownResult {
            value,
            used_polars: true,
        }
    } else {
        PushdownResult {
            value: scalar_range_eval(values, "AVERAGE"),
            used_polars: false,
        }
    }
}

/// Whitelisted `COUNT` over a column slice.
pub fn pushdown_count(values: &[CellValue]) -> PushdownResult {
    if let Some(opt_nums) = try_extract_numeric_opt_vec(values) {
        let h = opt_nums.len();
        let s = Series::new("x".into(), opt_nums);
        let df = DataFrame::new(h, vec![s.into()]).expect("single-col df");
        let res = df
            .lazy()
            .select([col("x").count().alias("cnt")])
            .collect()
            .expect("polars count");
        let cnt = res
            .column("cnt")
            .unwrap()
            .u32()
            .unwrap()
            .get(0)
            .unwrap_or(0);
        PushdownResult {
            value: CellValue::num(cnt as f64),
            used_polars: true,
        }
    } else {
        PushdownResult {
            value: scalar_range_eval(values, "COUNT"),
            used_polars: false,
        }
    }
}

/// Whitelisted `IF(cond, then_val, else_val)` over aligned column slices.
pub fn pushdown_if(
    conds: &[CellValue],
    then_vals: &[CellValue],
    else_vals: &[CellValue],
) -> Vec<PushdownResult> {
    let n = conds.len().min(then_vals.len()).min(else_vals.len());
    let mut all_simple = true;
    let mut c_opt = Vec::with_capacity(n);
    let mut t_opt = Vec::with_capacity(n);
    let mut e_opt = Vec::with_capacity(n);

    for i in 0..n {
        match (&conds[i], &then_vals[i], &else_vals[i]) {
            (CellValue::Bool(c), CellValue::Number(t), CellValue::Number(e))
                if t.is_finite() && e.is_finite() =>
            {
                c_opt.push(*c);
                t_opt.push(*t);
                e_opt.push(*e);
            }
            _ => {
                all_simple = false;
                break;
            }
        }
    }

    if all_simple {
        let h = c_opt.len();
        let df = DataFrame::new(
            h,
            vec![
                Series::new("c".into(), c_opt).into(),
                Series::new("t".into(), t_opt).into(),
                Series::new("e".into(), e_opt).into(),
            ],
        )
        .expect("if df");
        let out = df
            .lazy()
            .select([when(col("c"))
                .then(col("t"))
                .otherwise(col("e"))
                .alias("out")])
            .collect()
            .expect("polars if");
        out.column("out")
            .unwrap()
            .f64()
            .unwrap()
            .iter()
            .map(|v| PushdownResult {
                value: CellValue::num(v.unwrap_or(0.0)),
                used_polars: true,
            })
            .collect()
    } else {
        let mut results = Vec::with_capacity(n);
        for i in 0..n {
            let mut grid = SheetGrid::new();
            grid.set_value(0, 0, conds[i].clone());
            grid.set_value(1, 0, then_vals[i].clone());
            grid.set_value(2, 0, else_vals[i].clone());
            let v = eval_formula("=IF(A1,B1,C1)", &mut grid);
            results.push(PushdownResult {
                value: v,
                used_polars: false,
            });
        }
        results
    }
}

/// Probe whether native Polars `Expr::round` matches Excel decimal half-away-from-zero.
/// Polars uses IEEE-754 binary float rounding (half-to-even or binary undershoot on `1.005`),
/// so `ROUND` pushdown falls back to `round_decimal_half_away` whenever exact Excel semantics matter.
pub fn probe_polars_round_matches_excel() -> Vec<(f64, i32, f64, f64)> {
    let cases = [(1.005, 2), (-1.005, 2), (2.15, 1), (2.5, 0), (3.5, 0)];
    let mut diffs = Vec::new();
    for (val, digits) in cases {
        let s = Series::new("x".into(), [val]);
        let df = DataFrame::new(1, vec![s.into()]).expect("round probe df");
        let polars_val = df
            .lazy()
            .select([col("x")
                .round(digits as u32, RoundMode::HalfAwayFromZero)
                .alias("out")])
            .collect()
            .expect("polars round")
            .column("out")
            .unwrap()
            .f64()
            .unwrap()
            .get(0)
            .unwrap();
        let excel_val = round_decimal_half_away(val, digits);
        if (polars_val - excel_val).abs() > 1e-12 {
            diffs.push((val, digits, excel_val, polars_val));
        }
    }
    diffs
}

/// Whitelisted `ROUND(val, digits)` pushdown.
/// Uses a pure static/type whitelist with zero reference-implementation pre-filtering or post-correction:
/// only `num_digits == 0` over finite `CellValue::Number` slices pushes down directly to Polars
/// `RoundMode::HalfAwayFromZero`; all non-zero `num_digits` (e.g. decimal undershoot candidates like
/// `±1.005` or negative digits) and mixed-type slices route directly to the decimal scalar authority.
pub fn pushdown_round(values: &[CellValue], num_digits: i32) -> Vec<PushdownResult> {
    let mut nums = Vec::with_capacity(values.len());
    let all_safe_polars = num_digits == 0 && !values.is_empty() && {
        let mut ok = true;
        for v in values {
            match v {
                CellValue::Number(n) if n.is_finite() => nums.push(*n),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        ok
    };

    if all_safe_polars {
        let h = nums.len();
        let s = Series::new("x".into(), nums);
        let df = DataFrame::new(h, vec![s.into()]).expect("round df");
        let out = df
            .lazy()
            .select([col("x").round(0, RoundMode::HalfAwayFromZero).alias("out")])
            .collect()
            .expect("polars round");
        out.column("out")
            .unwrap()
            .f64()
            .unwrap()
            .iter()
            .map(|pv| PushdownResult {
                value: CellValue::num(pv.unwrap_or(0.0)),
                used_polars: true,
            })
            .collect()
    } else {
        values
            .iter()
            .map(|v| {
                let mut grid = SheetGrid::new();
                grid.set_value(0, 0, v.clone());
                let res = eval_formula(&format!("=ROUND(A1,{num_digits})"), &mut grid);
                PushdownResult {
                    value: res,
                    used_polars: false,
                }
            })
            .collect()
    }
}

/// Compile a structured column formula (e.g. `=[@qty]*[@unit_price]`) to a Polars `Expr`.
pub fn compile_column_expr(formula: &str) -> Result<polars_lazy::prelude::Expr, String> {
    let ast = parse_formula(formula).map_err(|e| e.to_string())?;
    ast_to_polars_expr(&ast)
}

fn ast_to_polars_expr(expr: &Expr) -> Result<polars_lazy::prelude::Expr, String> {
    match expr {
        Expr::Number(n) => Ok(lit(*n)),
        Expr::Bool(b) => Ok(lit(*b)),
        Expr::Text(s) => Ok(lit(s.clone())),
        Expr::ColumnRef(name) => Ok(col(name.clone()).cast(DataType::Float64)),
        Expr::Unary { op, expr } => {
            let inner = ast_to_polars_expr(expr)?;
            match op {
                UnaryOp::Plus => Ok(inner),
                UnaryOp::Minus => Ok(lit(0.0) - inner),
                UnaryOp::Percent => Ok(inner / lit(100.0)),
            }
        }
        Expr::Binary { op, left, right } => {
            let l = ast_to_polars_expr(left)?;
            let r = ast_to_polars_expr(right)?;
            match op {
                BinaryOp::Add => Ok(l + r),
                BinaryOp::Sub => Ok(l - r),
                BinaryOp::Mul => Ok(l * r),
                BinaryOp::Div => Ok(l / r),
                BinaryOp::Eq => Ok(l.eq(r)),
                BinaryOp::Neq => Ok(l.neq(r)),
                BinaryOp::Lt => Ok(l.lt(r)),
                BinaryOp::Lte => Ok(l.lt_eq(r)),
                BinaryOp::Gt => Ok(l.gt(r)),
                BinaryOp::Gte => Ok(l.gt_eq(r)),
                _ => Err(format!(
                    "operator {op:?} not supported in Polars column pushdown"
                )),
            }
        }
        Expr::Call { name, args } => match name.as_str() {
            "ABS" if args.len() == 1 => Ok(ast_to_polars_expr(&args[0])?.abs()),
            "IF" if args.len() == 3 => Ok(when(ast_to_polars_expr(&args[0])?)
                .then(ast_to_polars_expr(&args[1])?)
                .otherwise(ast_to_polars_expr(&args[2])?)),
            "ROUND" if args.len() == 2 => {
                if let Expr::Number(d) = args[1]
                    && d == 0.0
                {
                    return Ok(ast_to_polars_expr(&args[0])?.round(0, RoundMode::HalfAwayFromZero));
                }
                Err(
                    "ROUND pushdown only permits literal num_digits == 0; non-zero digits must use decimal scalar authority"
                        .to_owned(),
                )
            }
            _ => Err(format!(
                "function '{name}' not supported in Polars column pushdown"
            )),
        },
        other => Err(format!(
            "AST node {other:?} not supported in Polars column pushdown"
        )),
    }
}

/// Evaluate a structured column formula against a `DataFrame` via Polars Lazy pushdown.
pub fn eval_column_formula_polars(
    df: DataFrame,
    formula: &str,
    out_col: &str,
) -> Result<DataFrame, String> {
    let expr = compile_column_expr(formula)?;
    df.lazy()
        .select([expr.alias(out_col)])
        .collect()
        .map_err(|e| format!("polars column eval failed: {e}"))
}

/// Reference helper for evaluating a single scalar cell with default context.
pub fn eval_scalar_with_ctx(formula: &str, grid: &mut SheetGrid, ctx: &EvalContext) -> CellValue {
    crate::eval_scalar::eval_formula_with_context(formula, grid, ctx)
}
