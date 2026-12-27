use s4_formula::cascade::{
    AnchorDriftReason, CellFormulaAnchor, DependencyGraph, ERR_FORMULA_CYCLE, WorkbookCascade,
    eval_volatile_cell, relocate_anchors,
};
use s4_formula::eval_scalar::{
    CellValue, EvalClock, EvalContext, SheetGrid, eval_cell_formula, eval_formula,
    format_number_excel, normalize_15_sig_digits,
};
use std::path::Path;

fn assert_case_matches(
    case_id: &str,
    formula: &str,
    actual: &CellValue,
    expected_type: &str,
    expected_value: &str,
) -> Result<(), String> {
    if actual.type_name() != expected_type {
        return Err(format!(
            "{case_id} ({formula}): type mismatch: got {} ({actual:?}), expected {expected_type} ({expected_value})",
            actual.type_name()
        ));
    }
    match expected_type {
        "number" => {
            let exp: f64 = expected_value
                .parse()
                .map_err(|e| format!("{case_id}: bad expected number '{expected_value}': {e}"))?;
            let CellValue::Number(got) = actual else {
                unreachable!()
            };
            let got_norm = normalize_15_sig_digits(*got);
            let exp_norm = normalize_15_sig_digits(exp);
            let diff = (got_norm - exp_norm).abs();
            let tol = 1e-12_f64.max(exp_norm.abs() * 1e-12);
            if diff > tol {
                return Err(format!(
                    "{case_id} ({formula}): number mismatch: got {} (raw {got}), expected {expected_value}",
                    format_number_excel(*got)
                ));
            }
        }
        "boolean" => {
            let exp = expected_value.eq_ignore_ascii_case("TRUE");
            let CellValue::Bool(got) = actual else {
                unreachable!()
            };
            if *got != exp {
                return Err(format!(
                    "{case_id} ({formula}): bool mismatch: got {got}, expected {exp}"
                ));
            }
        }
        "string" => {
            let CellValue::Text(got) = actual else {
                unreachable!()
            };
            if got != expected_value {
                return Err(format!(
                    "{case_id} ({formula}): string mismatch: got {got:?}, expected {expected_value:?}"
                ));
            }
        }
        "error" => {
            let CellValue::Error(got) = actual else {
                unreachable!()
            };
            if got.as_str() != expected_value {
                return Err(format!(
                    "{case_id} ({formula}): error mismatch: got {}, expected {expected_value}",
                    got.as_str()
                ));
            }
        }
        other => {
            return Err(format!("{case_id}: unsupported expected_type '{other}'"));
        }
    }
    Ok(())
}

#[test]
fn passes_all_529_excel_corpus_cases() {
    let corpus_path = Path::new("../fixtures/formula-corpus.csv");
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_path(corpus_path)
        .expect("open formula-corpus.csv");

    let mut total = 0usize;
    let mut failures = Vec::new();
    for rec in rdr.records() {
        let rec = rec.expect("read record");
        let case_id = &rec[0];
        let cells_json = &rec[3];
        let formula = &rec[4];
        let expected_type = &rec[5];
        let expected_value = &rec[6];
        total += 1;

        let mut grid = SheetGrid::from_json_map(cells_json)
            .unwrap_or_else(|e| panic!("{case_id}: failed to parse cells_json: {e}"));
        let actual = eval_formula(formula, &mut grid);
        if let Err(msg) =
            assert_case_matches(case_id, formula, &actual, expected_type, expected_value)
        {
            failures.push(msg);
        }
    }

    assert!(total >= 500, "expected >= 500 corpus cases, got {total}");
    if !failures.is_empty() {
        panic!(
            "{}/{} corpus cases FAILED:\n{}",
            failures.len(),
            total,
            failures.join("\n")
        );
    }
    assert_eq!(total, 529);
}

#[test]
fn relocates_row_key_anchors_and_reports_drifts() {
    let anchors = vec![
        CellFormulaAnchor {
            row_key_value: "ORD-100".to_owned(),
            column: "margin".to_owned(),
            formula: "=([@revenue]-[@cost])/[@revenue]".to_owned(),
            original_row_1based: 1,
        },
        CellFormulaAnchor {
            row_key_value: "ORD-200".to_owned(),
            column: "margin".to_owned(),
            formula: "=([@revenue]-[@cost])/[@revenue]".to_owned(),
            original_row_1based: 2,
        },
        CellFormulaAnchor {
            row_key_value: "ORD-300".to_owned(),
            column: "margin".to_owned(),
            formula: "=([@revenue]-[@cost])/[@revenue]".to_owned(),
            original_row_1based: 3,
        },
    ];

    // Simulate external CSV edits: inserted ORD-050 at top, sorted, deleted ORD-200, duplicated ORD-300.
    let new_keys = vec![
        "ORD-050".to_owned(),
        "ORD-300".to_owned(),
        "ORD-100".to_owned(),
        "ORD-300".to_owned(),
    ];
    let report = relocate_anchors(&anchors, &new_keys);

    assert_eq!(report.relocated.len(), 1);
    assert_eq!(report.relocated[0].anchor.row_key_value, "ORD-100");
    assert_eq!(report.relocated[0].new_row_1based, 3);

    assert_eq!(report.drifts.len(), 2);
    assert_eq!(report.drifts[0].anchor.row_key_value, "ORD-200");
    assert_eq!(report.drifts[0].reason, AnchorDriftReason::MissingKey);
    assert_eq!(report.drifts[1].anchor.row_key_value, "ORD-300");
    assert_eq!(
        report.drifts[1].reason,
        AnchorDriftReason::DuplicateKey { count: 2 }
    );
}

#[test]
fn cascades_cross_csv_dependencies_and_detects_cycles() {
    let mut wb = WorkbookCascade::new();
    let mut apac = SheetGrid::new();
    apac.set_value_a1("A1", CellValue::Number(100.0)).unwrap();
    let mut summary = SheetGrid::new();
    summary
        .set_formula_a1("A1", "='data/APAC.csv'!A1*2")
        .unwrap();
    let mut board = SheetGrid::new();
    board
        .set_formula_a1("A1", "='data/Summary.csv'!A1+50")
        .unwrap();

    wb.insert_sheet("data/APAC.csv", apac);
    wb.insert_sheet("data/Summary.csv", summary);
    wb.insert_sheet("data/Board.csv", board);
    wb.add_dependency("data/Summary.csv", "data/APAC.csv");
    wb.add_dependency("data/Board.csv", "data/Summary.csv");

    let ctx = EvalContext::default();
    let order = wb.recalc_from("data/APAC.csv").expect("acyclic graph");
    assert_eq!(
        order,
        vec!["data/Summary.csv".to_owned(), "data/Board.csv".to_owned()]
    );
    assert_eq!(
        eval_cell_formula("A1", wb.sheets.get_mut("data/Summary.csv").unwrap(), &ctx),
        CellValue::Number(200.0)
    );
    assert_eq!(
        eval_cell_formula("A1", wb.sheets.get_mut("data/Board.csv").unwrap(), &ctx),
        CellValue::Number(250.0)
    );

    // Mutate upstream APAC A1: 100 -> 250 and verify real cross-CSV formula cascade propagation.
    wb.sheets
        .get_mut("data/APAC.csv")
        .unwrap()
        .set_value_a1("A1", CellValue::Number(250.0))
        .unwrap();
    let order2 = wb.recalc_from("data/APAC.csv").expect("acyclic graph");
    assert_eq!(
        order2,
        vec!["data/Summary.csv".to_owned(), "data/Board.csv".to_owned()]
    );
    assert_eq!(
        eval_cell_formula("A1", wb.sheets.get_mut("data/Summary.csv").unwrap(), &ctx),
        CellValue::Number(500.0)
    );
    assert_eq!(
        eval_cell_formula("A1", wb.sheets.get_mut("data/Board.csv").unwrap(), &ctx),
        CellValue::Number(550.0)
    );

    // Roundtrip JSON serialization matching formula-deps.json schema.
    let json = serde_json::to_string(&wb.graph).unwrap();
    let decoded: DependencyGraph = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, wb.graph);

    // Introduce cross-CSV cycle: APAC -> Summary -> Board -> APAC.
    wb.add_dependency("data/APAC.csv", "data/Board.csv");
    let err = wb.recalc_from("data/APAC.csv").unwrap_err();
    assert_eq!(err.code, ERR_FORMULA_CYCLE);
    assert_eq!(err.nodes.len(), 3);
}

#[test]
fn freezes_today_and_now_unless_explicitly_recalculated() {
    let frozen_clock = EvalClock {
        today_iso: "2027-01-15".to_owned(),
        now_iso: "2027-01-15T09:30:00".to_owned(),
        recalculate_volatile: false,
    };

    // Normal open / cache rebuild: MUST return persisted disk value (zero Git diff).
    let today_frozen = eval_volatile_cell(
        "=TODAY()",
        CellValue::Text("2026-12-25".to_owned()),
        &frozen_clock,
    )
    .unwrap();
    assert_eq!(today_frozen, CellValue::Text("2026-12-25".to_owned()));

    let now_frozen = eval_volatile_cell(
        "=NOW()",
        CellValue::Text("2026-12-25T10:15:00".to_owned()),
        &frozen_clock,
    )
    .unwrap();
    assert_eq!(
        now_frozen,
        CellValue::Text("2026-12-25T10:15:00".to_owned())
    );

    // Explicit recalculation (--volatile / recalculate_volatile: true): advances clock.
    let live_clock = EvalClock {
        recalculate_volatile: true,
        ..frozen_clock
    };
    assert_eq!(
        eval_volatile_cell(
            "=TODAY()",
            CellValue::Text("2026-12-25".to_owned()),
            &live_clock,
        )
        .unwrap(),
        CellValue::Text("2027-01-15".to_owned())
    );
    assert_eq!(
        eval_volatile_cell(
            "=NOW()",
            CellValue::Text("2026-12-25T10:15:00".to_owned()),
            &live_clock,
        )
        .unwrap(),
        CellValue::Text("2027-01-15T09:30:00".to_owned())
    );
}
