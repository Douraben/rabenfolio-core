//! Polars vectorized pushdown whitelist with guaranteed zero-divergence fallback to
//! the authoritative Excel scalar evaluator (`#[cfg(feature = "full")]`, ADR-0005).

use polars_core::prelude::*;
use polars_lazy::prelude::*;
use polars_ops::series::RoundMode;

use crate::error::{ErrorCode, RabenError};
use crate::formula::ast::{BinaryOp, Expr, parse_a1_formula};
use crate::formula::eval_scalar::{CellVal, eval_scalar_formula};

/// Pushdown outcome distinguishing native Polars execution vs safe scalar fallback.
#[derive(Debug, Clone, PartialEq)]
pub struct PushdownResult {
    pub value: CellVal,
    pub used_polars: bool,
}

fn try_extract_numeric_opt_vec(values: &[CellVal]) -> Option<Vec<Option<f64>>> {
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        match v {
            CellVal::Number(n) if n.is_finite() => out.push(Some(*n)),
            CellVal::Empty => out.push(None),
            _ => return None,
        }
    }
    Some(out)
}

fn scalar_range_eval(values: &[CellVal], fn_name: &str) -> CellVal {
    if values.is_empty() {
        return match fn_name {
            "SUM" | "COUNT" => CellVal::Number(0.0),
            "AVERAGE" => CellVal::Error("#DIV/0!".to_string()),
            _ => CellVal::Error("#VALUE!".to_string()),
        };
    }
    let grid: Vec<Vec<CellVal>> = values.iter().map(|v| vec![v.clone()]).collect();
    let formula = format!("={fn_name}(A1:A{})", values.len());
    eval_scalar_formula(&formula, &grid, &std::collections::BTreeMap::new())
        .unwrap_or_else(|_| CellVal::Error("#VALUE!".to_string()))
}

/// Whitelisted `SUM` over a column slice.
pub fn pushdown_sum(values: &[CellVal]) -> PushdownResult {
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
            value: CellVal::num(sum),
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
pub fn pushdown_average(values: &[CellVal]) -> PushdownResult {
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
            CellVal::Error("#DIV/0!".to_string())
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
            CellVal::num(avg)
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
pub fn pushdown_count(values: &[CellVal]) -> PushdownResult {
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
            value: CellVal::num(cnt as f64),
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
    conds: &[CellVal],
    then_vals: &[CellVal],
    else_vals: &[CellVal],
) -> Vec<PushdownResult> {
    let n = conds.len().min(then_vals.len()).min(else_vals.len());
    let mut all_simple = true;
    let mut c_opt = Vec::with_capacity(n);
    let mut t_opt = Vec::with_capacity(n);
    let mut e_opt = Vec::with_capacity(n);

    for i in 0..n {
        match (&conds[i], &then_vals[i], &else_vals[i]) {
            (CellVal::Bool(c), CellVal::Number(t), CellVal::Number(e))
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

    if all_simple && n > 0 {
        let df = DataFrame::new(
            n,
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
                value: CellVal::num(v.unwrap_or(0.0)),
                used_polars: true,
            })
            .collect()
    } else {
        let mut results = Vec::with_capacity(n);
        for i in 0..n {
            let grid = vec![vec![
                conds[i].clone(),
                then_vals[i].clone(),
                else_vals[i].clone(),
            ]];
            let v = eval_scalar_formula("=IF(A1,B1,C1)", &grid, &std::collections::BTreeMap::new())
                .unwrap_or_else(|_| CellVal::Error("#VALUE!".to_string()));
            results.push(PushdownResult {
                value: v,
                used_polars: false,
            });
        }
        results
    }
}

/// Whitelisted `ROUND(val, num_digits)` pushdown using a pure static/type guard:
/// only `num_digits == 0` over finite `CellVal::Number` slices pushes down to Polars
/// `RoundMode::HalfAwayFromZero`; non-zero digits route directly to the decimal scalar authority
/// so binary undershoots like `1.005` never diverge from Excel.
pub fn pushdown_round(values: &[CellVal], num_digits: i32) -> Vec<PushdownResult> {
    let mut nums = Vec::with_capacity(values.len());
    let all_safe_polars = num_digits == 0 && !values.is_empty() && {
        let mut ok = true;
        for v in values {
            match v {
                CellVal::Number(n) if n.is_finite() => nums.push(*n),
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
                value: CellVal::num(pv.unwrap_or(0.0)),
                used_polars: true,
            })
            .collect()
    } else {
        values
            .iter()
            .map(|v| {
                let grid = vec![vec![v.clone()]];
                let res = eval_scalar_formula(
                    &format!("=ROUND(A1,{num_digits})"),
                    &grid,
                    &std::collections::BTreeMap::new(),
                )
                .unwrap_or_else(|_| CellVal::Error("#VALUE!".to_string()));
                PushdownResult {
                    value: res,
                    used_polars: false,
                }
            })
            .collect()
    }
}

/// Compile a structured column formula (e.g. `=[@qty]*[@unit_price]`) to a Polars `Expr`.
pub fn compile_column_expr(formula: &str) -> Result<polars_lazy::prelude::Expr, RabenError> {
    let ast = parse_a1_formula(formula)?;
    ast_to_polars_expr(&ast)
}

fn ast_to_polars_expr(expr: &Expr) -> Result<polars_lazy::prelude::Expr, RabenError> {
    match expr {
        Expr::Number(n) => Ok(lit(*n)),
        Expr::Bool(b) => Ok(lit(*b)),
        Expr::Text(s) => Ok(lit(s.clone())),
        Expr::StructuredCol(name) => Ok(col(name.clone()).cast(DataType::Float64)),
        Expr::UnaryNeg(inner) => Ok(lit(0.0) - ast_to_polars_expr(inner)?),
        Expr::Percent(inner) => Ok(ast_to_polars_expr(inner)? / lit(100.0)),
        Expr::Binary(op, left, right) => {
            let l = ast_to_polars_expr(left)?;
            let r = ast_to_polars_expr(right)?;
            match op {
                BinaryOp::Add => Ok(l + r),
                BinaryOp::Sub => Ok(l - r),
                BinaryOp::Mul => Ok(l * r),
                BinaryOp::Div => Ok(l / r),
                BinaryOp::Eq => Ok(l.eq(r)),
                BinaryOp::Ne => Ok(l.neq(r)),
                BinaryOp::Lt => Ok(l.lt(r)),
                BinaryOp::Le => Ok(l.lt_eq(r)),
                BinaryOp::Gt => Ok(l.gt(r)),
                BinaryOp::Ge => Ok(l.gt_eq(r)),
                other => Err(RabenError::new(
                    ErrorCode::ERR_FORMULA_SYNTAX,
                    format!("operator {other:?} not supported in Polars column pushdown"),
                )),
            }
        }
        Expr::FuncCall { name, args } => match name.as_str() {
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
                Err(RabenError::new(
                    ErrorCode::ERR_FORMULA_SYNTAX,
                    "ROUND pushdown only permits literal num_digits == 0",
                ))
            }
            _ => Err(RabenError::new(
                ErrorCode::ERR_FORMULA_SYNTAX,
                format!("function '{name}' not supported in Polars column pushdown"),
            )),
        },
        other => Err(RabenError::new(
            ErrorCode::ERR_FORMULA_SYNTAX,
            format!("AST node {other:?} not supported in Polars column pushdown"),
        )),
    }
}

/// Evaluate a structured column formula against a `DataFrame` via Polars Lazy pushdown.
pub fn eval_column_formula_polars(
    df: DataFrame,
    formula: &str,
    out_col: &str,
) -> Result<DataFrame, RabenError> {
    let expr = compile_column_expr(formula)?;
    df.lazy()
        .select([expr.alias(out_col)])
        .collect()
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FORMULA_SYNTAX,
                format!("Polars column evaluation failed: {e}"),
            )
        })
}
