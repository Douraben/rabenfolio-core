use std::collections::BTreeMap;

use raben_core::formula::{CellVal, EXTENDED_FUNCTIONS_47, eval_scalar_formula};

fn eval(formula: &str, grid: &[Vec<CellVal>]) -> CellVal {
    eval_scalar_formula(formula, grid, &BTreeMap::new()).expect("formula eval should succeed")
}

#[test]
fn extended_47_functions_math_logic_text_lookup_and_aggregation() {
    assert_eq!(EXTENDED_FUNCTIONS_47.len(), 47);

    let grid = vec![
        vec![
            CellVal::Text("East".into()),
            CellVal::Text("Q1".into()),
            CellVal::Number(100.0),
        ],
        vec![
            CellVal::Text("West".into()),
            CellVal::Text("Q1".into()),
            CellVal::Number(250.0),
        ],
        vec![
            CellVal::Text("East".into()),
            CellVal::Text("Q2".into()),
            CellVal::Number(300.0),
        ],
        vec![
            CellVal::Empty,
            CellVal::Text("Q2".into()),
            CellVal::Number(50.0),
        ],
    ];

    // Math
    assert_eq!(eval("=ROUNDUP(4.261, 2)", &grid), CellVal::Number(4.27));
    assert_eq!(eval("=ROUNDDOWN(4.269, 2)", &grid), CellVal::Number(4.26));
    assert_eq!(eval("=INT(-2.3)", &grid), CellVal::Number(-3.0));
    assert_eq!(eval("=MOD(10, 3)", &grid), CellVal::Number(1.0));
    assert_eq!(eval("=MOD(-10, 3)", &grid), CellVal::Number(2.0));
    assert_eq!(eval("=POWER(2, 5)", &grid), CellVal::Number(32.0));
    assert_eq!(eval("=SQRT(81)", &grid), CellVal::Number(9.0));
    assert_eq!(
        eval("=SQRT(-4)", &grid),
        CellVal::Error("#NUM!".to_string())
    );
    assert_eq!(eval("=SIGN(-42)", &grid), CellVal::Number(-1.0));
    assert_eq!(eval("=PRODUCT(2, 3, 4)", &grid), CellVal::Number(24.0));

    // Logic
    assert_eq!(
        eval("=IFS(1=2, \"no\", 3>2, \"yes\")", &grid),
        CellVal::Text("yes".into())
    );
    assert_eq!(
        eval(
            "=IFNA(XLOOKUP(\"Missing\", A1:A4, C1:C4), \"fallback\")",
            &grid
        ),
        CellVal::Text("fallback".into())
    );
    assert_eq!(eval("=XOR(TRUE, FALSE)", &grid), CellVal::Bool(true));
    assert_eq!(eval("=XOR(TRUE, TRUE)", &grid), CellVal::Bool(false));
    assert_eq!(eval("=ISBLANK(A4)", &grid), CellVal::Bool(true));
    assert_eq!(eval("=ISBLANK(A1)", &grid), CellVal::Bool(false));
    assert_eq!(eval("=ISNUMBER(C1)", &grid), CellVal::Bool(true));
    assert_eq!(eval("=ISERROR(1/0)", &grid), CellVal::Bool(true));

    // Conditional aggregations
    assert_eq!(
        eval("=SUMIFS(C1:C4, A1:A4, \"East\", B1:B4, \"Q2\")", &grid),
        CellVal::Number(300.0)
    );
    assert_eq!(
        eval("=COUNTIFS(A1:A4, \"East\", C1:C4, \">=100\")", &grid),
        CellVal::Number(2.0)
    );
    assert_eq!(
        eval("=AVERAGEIF(A1:A4, \"East\", C1:C4)", &grid),
        CellVal::Number(200.0)
    );

    // Text (including Tibetan codepoints)
    assert_eq!(
        eval("=LEFT(\"RabenFolio\", 5)", &grid),
        CellVal::Text("Raben".into())
    );
    assert_eq!(
        eval("=RIGHT(\"RabenFolio\", 5)", &grid),
        CellVal::Text("Folio".into())
    );
    assert_eq!(
        eval("=MID(\"RabenFolio\", 6, 5)", &grid),
        CellVal::Text("Folio".into())
    );
    assert_eq!(
        eval("=LOWER(\"RabenFolio\")", &grid),
        CellVal::Text("rabenfolio".into())
    );
    assert_eq!(
        eval("=UPPER(\"raben\")", &grid),
        CellVal::Text("RABEN".into())
    );
    assert_eq!(
        eval("=SUBSTITUTE(\"a-b-c\", \"-\", \"/\", 2)", &grid),
        CellVal::Text("a-b/c".into())
    );
    assert_eq!(
        eval("=FIND(\"Folio\", \"RabenFolio\")", &grid),
        CellVal::Number(6.0)
    );
    assert_eq!(
        eval("=TEXTJOIN(\", \", TRUE, A1:A4)", &grid),
        CellVal::Text("East, West, East".into())
    );

    // Modern XLOOKUP
    assert_eq!(
        eval("=XLOOKUP(\"West\", A1:A4, C1:C4)", &grid),
        CellVal::Number(250.0)
    );
    assert_eq!(
        eval("=XLOOKUP(\"W*\", A1:A4, C1:C4, 0, 2)", &grid),
        CellVal::Number(250.0)
    );
}
