use proptest::prelude::*;
use s4_formula::eval_scalar::{
    CellValue, FormulaError, SheetGrid, eval_formula, normalize_15_sig_digits,
};
use s4_formula::pushdown::{
    pushdown_average, pushdown_count, pushdown_if, pushdown_round, pushdown_sum,
};

fn arb_cell_value() -> impl Strategy<Value = CellValue> {
    prop_oneof![
        4 => (-10000i32..10000i32).prop_map(|i| CellValue::Number(i as f64 / 4.0)),
        2 => prop_oneof![
            Just(CellValue::Number(1.005)),
            Just(CellValue::Number(-1.005)),
            Just(CellValue::Number(2.15)),
            Just(CellValue::Number(-2.15)),
            Just(CellValue::Number(2.5)),
            Just(CellValue::Number(-2.5)),
            Just(CellValue::Number(0.0)),
        ],
        2 => Just(CellValue::Empty),
        1 => prop_oneof![
            Just(CellValue::Text("hello".to_owned())),
            Just(CellValue::Text("".to_owned())),
            Just(CellValue::Text("42".to_owned())),
            Just(CellValue::Text("༢༠༢༦".to_owned())), // Tibetan digits stay text
            Just(CellValue::Text("ཧཱུྃ".to_owned())),
        ],
        1 => any::<bool>().prop_map(CellValue::Bool),
        1 => prop_oneof![
            Just(CellValue::Error(FormulaError::Ref)),
            Just(CellValue::Error(FormulaError::Div0)),
            Just(CellValue::Error(FormulaError::Value)),
            Just(CellValue::Error(FormulaError::Name)),
            Just(CellValue::Error(FormulaError::Na)),
            Just(CellValue::Error(FormulaError::Num)),
            Just(CellValue::Error(FormulaError::Cycle)),
        ],
    ]
}

fn assert_cell_eq(a: &CellValue, b: &CellValue) {
    match (a, b) {
        (CellValue::Number(x), CellValue::Number(y)) => {
            let xn = normalize_15_sig_digits(*x);
            let yn = normalize_15_sig_digits(*y);
            let diff = (xn - yn).abs();
            let tol = 1e-11_f64.max(yn.abs() * 1e-11);
            assert!(diff <= tol, "number divergence: pushdown={x} vs scalar={y}");
        }
        _ => assert_eq!(a, b, "value divergence: pushdown={a:?} vs scalar={b:?}"),
    }
}

fn eval_scalar_range(values: &[CellValue], fn_name: &str) -> CellValue {
    let mut grid = SheetGrid::new();
    for (i, v) in values.iter().enumerate() {
        grid.set_value(0, i as u32, v.clone());
    }
    eval_formula(&format!("={fn_name}(A1:A{})", values.len()), &mut grid)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    #[test]
    fn prop_sum_zero_divergence(col in prop::collection::vec(arb_cell_value(), 1..16)) {
        let scalar = eval_scalar_range(&col, "SUM");
        let pushed = pushdown_sum(&col);
        assert_cell_eq(&pushed.value, &scalar);
    }

    #[test]
    fn prop_average_zero_divergence(col in prop::collection::vec(arb_cell_value(), 1..16)) {
        let scalar = eval_scalar_range(&col, "AVERAGE");
        let pushed = pushdown_average(&col);
        assert_cell_eq(&pushed.value, &scalar);
    }

    #[test]
    fn prop_count_zero_divergence(col in prop::collection::vec(arb_cell_value(), 1..16)) {
        let scalar = eval_scalar_range(&col, "COUNT");
        let pushed = pushdown_count(&col);
        assert_cell_eq(&pushed.value, &scalar);
    }

    #[test]
    fn prop_if_zero_divergence(
        c in arb_cell_value(),
        t in arb_cell_value(),
        e in arb_cell_value(),
    ) {
        let mut grid = SheetGrid::new();
        grid.set_value(0, 0, c.clone());
        grid.set_value(1, 0, t.clone());
        grid.set_value(2, 0, e.clone());
        let scalar = eval_formula("=IF(A1,B1,C1)", &mut grid);
        let pushed = pushdown_if(&[c], &[t], &[e]);
        assert_cell_eq(&pushed[0].value, &scalar);
    }

    #[test]
    fn prop_round_zero_divergence(v in arb_cell_value(), digits in -3i32..=4i32) {
        let mut grid = SheetGrid::new();
        grid.set_value(0, 0, v.clone());
        let scalar = eval_formula(&format!("=ROUND(A1,{digits})"), &mut grid);
        let pushed = pushdown_round(&[v], digits);
        assert_cell_eq(&pushed[0].value, &scalar);
    }
}

fn arb_num_or_empty() -> impl Strategy<Value = CellValue> {
    prop_oneof![
        4 => (-10000i32..10000i32).prop_map(|i| CellValue::Number(i as f64 / 4.0)),
        1 => Just(CellValue::Empty),
    ]
}

fn arb_finite_num() -> impl Strategy<Value = CellValue> {
    prop_oneof![
        4 => (-10000i32..10000i32).prop_map(|i| CellValue::Number(i as f64 / 4.0)),
        2 => prop_oneof![
            Just(CellValue::Number(0.5)),
            Just(CellValue::Number(-0.5)),
            Just(CellValue::Number(1.5)),
            Just(CellValue::Number(-1.5)),
            Just(CellValue::Number(2.5)),
            Just(CellValue::Number(-2.5)),
            Just(CellValue::Number(3.5)),
            Just(CellValue::Number(-3.5)),
            Just(CellValue::Number(0.0)),
        ],
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10_000))]

    #[test]
    fn prop_sum_polars_direct(col in prop::collection::vec(arb_num_or_empty(), 1..16)) {
        let scalar = eval_scalar_range(&col, "SUM");
        let pushed = pushdown_sum(&col);
        prop_assert!(pushed.used_polars, "expected native Polars pushdown path");
        assert_cell_eq(&pushed.value, &scalar);
    }

    #[test]
    fn prop_average_polars_direct(col in prop::collection::vec(arb_num_or_empty(), 1..16)) {
        let scalar = eval_scalar_range(&col, "AVERAGE");
        let pushed = pushdown_average(&col);
        prop_assert!(pushed.used_polars, "expected native Polars pushdown path");
        assert_cell_eq(&pushed.value, &scalar);
    }

    #[test]
    fn prop_count_polars_direct(col in prop::collection::vec(arb_num_or_empty(), 1..16)) {
        let scalar = eval_scalar_range(&col, "COUNT");
        let pushed = pushdown_count(&col);
        prop_assert!(pushed.used_polars, "expected native Polars pushdown path");
        assert_cell_eq(&pushed.value, &scalar);
    }

    #[test]
    fn prop_if_polars_direct(
        c in any::<bool>().prop_map(CellValue::Bool),
        t in arb_finite_num(),
        e in arb_finite_num(),
    ) {
        let mut grid = SheetGrid::new();
        grid.set_value(0, 0, c.clone());
        grid.set_value(1, 0, t.clone());
        grid.set_value(2, 0, e.clone());
        let scalar = eval_formula("=IF(A1,B1,C1)", &mut grid);
        let pushed = pushdown_if(&[c], &[t], &[e]);
        prop_assert!(pushed[0].used_polars, "expected native Polars pushdown path");
        assert_cell_eq(&pushed[0].value, &scalar);
    }

    #[test]
    fn prop_round_zero_digits_polars_direct(v in arb_finite_num()) {
        let mut grid = SheetGrid::new();
        grid.set_value(0, 0, v.clone());
        let scalar = eval_formula("=ROUND(A1,0)", &mut grid);
        let pushed = pushdown_round(&[v], 0);
        prop_assert!(pushed[0].used_polars, "expected native Polars pushdown path for num_digits == 0");
        assert_cell_eq(&pushed[0].value, &scalar);
    }
}
