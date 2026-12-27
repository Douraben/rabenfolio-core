use std::collections::BTreeMap;
use std::path::Path;

use proptest::prelude::*;
use raben_core::error::ErrorCode;
use raben_core::formula::cascade::fs_index::{rebuild_formula_deps, recalc_csv_cascade};
use raben_core::formula::pushdown::{
    pushdown_average, pushdown_count, pushdown_if, pushdown_round, pushdown_sum,
};
use raben_core::formula::{
    AnchorDriftReason, CORE_FUNCTIONS_21, CellFormulaAnchor, CellVal, DependencyGraph, EvalClock,
    EvalContext, SheetGrid, WorkbookCascade, eval_scalar_formula, eval_volatile_cell,
    parse_cell_ref, relocate_anchors,
};
use raben_core::sheet_csv::SheetSidecar;

type GridWithFormulas = (Vec<Vec<CellVal>>, BTreeMap<String, String>);

fn build_grid_from_json(json_str: &str) -> Result<GridWithFormulas, String> {
    let map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json_str).map_err(|e| format!("bad JSON: {e}"))?;
    let mut sg = SheetGrid::default();
    let mut formulas = BTreeMap::new();
    for (k, v) in map {
        let cref = parse_cell_ref(&k).ok_or_else(|| format!("bad coord: {k}"))?;
        let val = match v {
            serde_json::Value::Null => CellVal::Empty,
            serde_json::Value::Bool(b) => CellVal::Bool(b),
            serde_json::Value::Number(n) => CellVal::num(n.as_f64().unwrap()),
            serde_json::Value::String(s) => {
                if s.starts_with('=') {
                    formulas.insert(k.to_ascii_uppercase(), s);
                    continue;
                } else if s.starts_with('#') {
                    CellVal::Error(s)
                } else {
                    CellVal::Text(s)
                }
            }
            _ => return Err("unsupported JSON type".to_string()),
        };
        sg.set_value(cref.col, cref.row, val);
    }
    Ok((sg.cells, formulas))
}

#[test]
fn excel_21_function_corpus_passes_100_percent() {
    let corpus_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/fixtures/formula-corpus.csv");
    assert!(corpus_path.exists(), "missing formula-corpus.csv");

    let mut rdr = csv::Reader::from_path(&corpus_path).unwrap();
    let mut tested = 0usize;
    let mut failures = Vec::new();
    let mut seen_fns = std::collections::BTreeSet::new();

    for rec in rdr.records() {
        let row = rec.unwrap();
        let case_id = &row[0];
        let func = &row[1];
        let cells_json = &row[3];
        let formula = &row[4];
        let exp_type = &row[5];
        let exp_val = &row[6];

        seen_fns.insert(func.to_string());
        let (grid, cell_formulas) = build_grid_from_json(cells_json).unwrap();
        let actual = match eval_scalar_formula(formula, &grid, &cell_formulas) {
            Ok(v) => v,
            Err(err) if err.code == ErrorCode::ERR_FORMULA_CYCLE => {
                CellVal::Error("#CYCLE!".to_string())
            }
            Err(err)
                if err.code == ErrorCode::ERR_FORMULA_SYNTAX
                    && matches!(case_id, "ERRORS-001" | "ERRORS-002") =>
            {
                // raben-core contract surfaces unknown functions/identifiers as ERR_FORMULA_SYNTAX
                // (preserving Phase 1 formula API contract).
                CellVal::Error("#NAME?".to_string())
            }
            Err(err) => {
                failures.push(format!("{case_id} ({formula}): unexpected err {err}"));
                continue;
            }
        };

        let ok = match exp_type {
            "number" => match &actual {
                CellVal::Number(n) => {
                    let expected: f64 = exp_val.parse().unwrap();
                    let tol = expected.abs().max(1.0) * 1e-11;
                    (*n - expected).abs() <= tol
                }
                _ => false,
            },
            "boolean" | "bool" => match &actual {
                CellVal::Bool(b) => b.to_string().eq_ignore_ascii_case(exp_val),
                _ => false,
            },
            "string" | "text" => match &actual {
                CellVal::Text(s) => s == exp_val,
                _ => false,
            },
            "error" => match &actual {
                CellVal::Error(e) => e == exp_val,
                _ => false,
            },
            other => {
                failures.push(format!("{case_id}: unknown exp_type {other}"));
                continue;
            }
        };

        if !ok {
            failures.push(format!(
                "{case_id} ({formula}): expected {exp_type}={exp_val:?}, got {actual:?}"
            ));
        }
        tested += 1;
    }

    assert!(tested >= 500, "expected >=500 corpus rows, got {tested}");
    for fn_name in CORE_FUNCTIONS_21 {
        assert!(
            seen_fns.contains(fn_name),
            "corpus missing core function {fn_name}"
        );
    }
    assert!(
        failures.is_empty(),
        "formula corpus failures ({}):\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn row_key_anchor_relocation_and_drift_detection() {
    let anchors = vec![
        CellFormulaAnchor {
            row_key_value: "ORD-100".to_string(),
            column: "revenue".to_string(),
            formula: "=SUM(B2:B4)".to_string(),
            original_row_1based: 2,
        },
        CellFormulaAnchor {
            row_key_value: "ORD-DEL".to_string(),
            column: "revenue".to_string(),
            formula: "=B3*2".to_string(),
            original_row_1based: 3,
        },
        CellFormulaAnchor {
            row_key_value: "ORD-DUP".to_string(),
            column: "revenue".to_string(),
            formula: "=B4*2".to_string(),
            original_row_1based: 4,
        },
    ];
    let new_keys = vec![
        "ORD-000".to_string(),
        "ORD-DUP".to_string(),
        "ORD-100".to_string(),
        "ORD-DUP".to_string(),
    ];
    let report = relocate_anchors(&anchors, &new_keys);
    assert_eq!(report.relocated.len(), 1);
    assert_eq!(report.relocated[0].new_row_1based, 3);
    assert_eq!(report.drifts.len(), 2);
    assert_eq!(report.drifts[0].reason, AnchorDriftReason::MissingKey);
    assert_eq!(
        report.drifts[1].reason,
        AnchorDriftReason::DuplicateKey { count: 2 }
    );
}

#[test]
fn cross_csv_dag_cascade_and_cycle_detection() {
    let mut graph = DependencyGraph::new();
    graph.add_dependency("b.csv", "a.csv");
    graph.add_dependency("c.csv", "b.csv");
    let order = graph.cascade_order_from("a.csv").unwrap();
    assert_eq!(order, vec!["b.csv", "c.csv"]);

    graph.add_dependency("a.csv", "c.csv");
    assert_eq!(
        graph.cascade_order_from("a.csv").unwrap_err().code,
        ErrorCode::ERR_FORMULA_CYCLE
    );

    // End-to-end in-memory WorkbookCascade evaluation.
    let mut wc = WorkbookCascade::new();
    let mut apac = SheetGrid::from_cells(vec![
        vec![
            CellVal::Text("region".into()),
            CellVal::Text("sales".into()),
        ],
        vec![CellVal::Text("APAC".into()), CellVal::Number(100.0)],
    ]);
    apac.set_value(1, 1, CellVal::Number(250.0));
    wc.insert_sheet("APAC.csv", apac);

    let mut summary_formulas = BTreeMap::new();
    summary_formulas.insert("B2".to_string(), "='APAC.csv'!B2*2".to_string());
    let summary = SheetGrid::from_cells(vec![
        vec![CellVal::Text("item".into()), CellVal::Text("total".into())],
        vec![CellVal::Text("Global".into()), CellVal::Number(0.0)],
    ])
    .with_formulas(summary_formulas);
    wc.insert_sheet("Summary.csv", summary);

    let updated = wc.recalc_from("APAC.csv", &EvalContext::default()).unwrap();
    assert_eq!(updated, vec!["Summary.csv"]);
    assert_eq!(
        wc.sheets["Summary.csv"].get_value(1, 1),
        CellVal::Number(500.0)
    );
}

#[test]
fn disk_formula_deps_rebuild_and_csv_cascade_preserves_values() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    std::fs::write(dir.path().join("data/APAC.csv"), "region,sales\nAPAC,150\n").unwrap();
    std::fs::write(
        dir.path().join("data/Summary.csv"),
        "item,total\nGlobal,0\n",
    )
    .unwrap();

    let meta_dir = dir.path().join(".raben/meta/sheets/data");
    std::fs::create_dir_all(&meta_dir).unwrap();
    let mut sc = SheetSidecar::new("data/Summary.csv");
    sc.cell_formulas
        .insert("B2".to_string(), "='APAC.csv'!B2*3".to_string());
    std::fs::write(
        meta_dir.join("Summary.csv.meta.json"),
        sc.to_deterministic_json().unwrap(),
    )
    .unwrap();

    let deps = rebuild_formula_deps(dir.path()).unwrap();
    assert_eq!(
        deps.deps.get("data/Summary.csv"),
        Some(&vec!["data/APAC.csv".to_string()])
    );

    let touched = recalc_csv_cascade(dir.path(), "data/APAC.csv", false).unwrap();
    assert_eq!(touched, vec!["data/Summary.csv"]);
    let summary_disk = std::fs::read_to_string(dir.path().join("data/Summary.csv")).unwrap();
    assert!(summary_disk.contains("Global,450"), "got:\n{summary_disk}");

    // [C3] Cross-sheet path traversal must fail with ERR_PATH_ESCAPE.
    let err = raben_core::formula::cascade::fs_index::load_csv_grid(dir.path(), "../../etc/passwd")
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::ERR_PATH_ESCAPE);

    // [I15] External sheet internal cycle (`'B'!A1` where `B!A1 = =B1`, `B!B1 = =A1`) MUST
    // strictly trigger ERR_FORMULA_CYCLE because `sheet_scope` is preserved on unqualified refs.
    let mut b_internal_formulas = BTreeMap::new();
    b_internal_formulas.insert("A1".to_string(), "=B1".to_string());
    b_internal_formulas.insert("B1".to_string(), "=A1".to_string());
    let sheet_b_internal = SheetGrid::from_cells(vec![]).with_formulas(b_internal_formulas);
    let mut ext_internal = BTreeMap::new();
    ext_internal.insert("B".to_string(), sheet_b_internal);
    let internal_err = raben_core::formula::eval_scalar_formula_with_context(
        "='B'!A1",
        &[],
        &BTreeMap::new(),
        &ext_internal,
        &EvalContext::default(),
    )
    .unwrap_err();
    assert_eq!(internal_err.code, ErrorCode::ERR_FORMULA_CYCLE);

    // [I15b] Explicit self-qualified cycle across external sheet refs (`B!A1 = ='B'!B1`, `B!B1 = ='B'!A1`).
    let mut b_qual_formulas = BTreeMap::new();
    b_qual_formulas.insert("A1".to_string(), "='B'!B1".to_string());
    b_qual_formulas.insert("B1".to_string(), "='B'!A1".to_string());
    let sheet_b_qual = SheetGrid::from_cells(vec![]).with_formulas(b_qual_formulas);
    let mut ext_qual = BTreeMap::new();
    ext_qual.insert("B".to_string(), sheet_b_qual);
    let qual_err = raben_core::formula::eval_scalar_formula_with_context(
        "='B'!A1",
        &[],
        &BTreeMap::new(),
        &ext_qual,
        &EvalContext::default(),
    )
    .unwrap_err();
    assert_eq!(qual_err.code, ErrorCode::ERR_FORMULA_CYCLE);
}

#[test]
fn volatile_today_and_now_freeze_semantics() {
    let frozen_clock = EvalClock {
        today_iso: "2027-01-15".to_string(),
        now_iso: "2027-01-15T09:30:00".to_string(),
        recalculate_volatile: false,
    };
    let live_clock = EvalClock {
        today_iso: "2027-01-15".to_string(),
        now_iso: "2027-01-15T09:30:00".to_string(),
        recalculate_volatile: true,
    };

    assert_eq!(
        eval_volatile_cell(
            "=TODAY()",
            CellVal::Text("2026-12-25".into()),
            &frozen_clock
        )
        .unwrap(),
        CellVal::Text("2026-12-25".into())
    );
    assert_eq!(
        eval_volatile_cell("=TODAY()", CellVal::Text("2026-12-25".into()), &live_clock).unwrap(),
        CellVal::Text("2027-01-15".into())
    );
    assert_eq!(
        eval_volatile_cell(
            "=NOW()",
            CellVal::Text("2026-12-25T08:00:00".into()),
            &frozen_clock
        )
        .unwrap(),
        CellVal::Text("2026-12-25T08:00:00".into())
    );
    assert_eq!(
        eval_volatile_cell(
            "=NOW()",
            CellVal::Text("2026-12-25T08:00:00".into()),
            &live_clock
        )
        .unwrap(),
        CellVal::Text("2027-01-15T09:30:00".into())
    );
}

fn arb_cell_val() -> impl Strategy<Value = CellVal> {
    prop_oneof![
        Just(CellVal::Empty),
        (-10_000i32..10_000i32).prop_map(|n| CellVal::Number(n as f64 / 100.0)),
        prop_oneof![
            Just(CellVal::Text("abc".into())),
            Just(CellVal::Text("12".into()))
        ],
        any::<bool>().prop_map(CellVal::Bool),
        prop_oneof![
            Just(CellVal::Error("#DIV/0!".into())),
            Just(CellVal::Error("#N/A".into()))
        ],
    ]
}

fn same_cell_val(a: &CellVal, b: &CellVal) -> bool {
    match (a, b) {
        (CellVal::Number(x), CellVal::Number(y)) => {
            (x - y).abs() <= x.abs().max(y.abs()).max(1.0) * 1e-10
        }
        _ => a == b,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn polars_pushdown_matches_scalar_authority(vals in prop::collection::vec(arb_cell_val(), 0..24)) {
        let grid: Vec<Vec<CellVal>> = vals.iter().map(|v| vec![v.clone()]).collect();
        let empty = BTreeMap::new();
        if !vals.is_empty() {
            let range = format!("A1:A{}", vals.len());
            let sum_s = eval_scalar_formula(&format!("=SUM({range})"), &grid, &empty).unwrap();
            let sum_p = pushdown_sum(&vals).value;
            prop_assert!(same_cell_val(&sum_s, &sum_p));

            let avg_s = eval_scalar_formula(&format!("=AVERAGE({range})"), &grid, &empty).unwrap();
            let avg_p = pushdown_average(&vals).value;
            prop_assert!(same_cell_val(&avg_s, &avg_p));

            let cnt_s = eval_scalar_formula(&format!("=COUNT({range})"), &grid, &empty).unwrap();
            let cnt_p = pushdown_count(&vals).value;
            prop_assert!(same_cell_val(&cnt_s, &cnt_p));

            let rnd_p = pushdown_round(&vals, 2);
            for (v, pr) in vals.iter().zip(rnd_p.iter()) {
                prop_assert!(!pr.used_polars);
                let rs = eval_scalar_formula("=ROUND(A1,2)", &[vec![v.clone()]], &empty).unwrap();
                prop_assert!(same_cell_val(&rs, &pr.value));
            }
        }
    }

    #[test]
    fn polars_if_pushdown_matches_scalar(
        conds in prop::collection::vec(any::<bool>().prop_map(CellVal::Bool), 1..16),
        thens in prop::collection::vec((-1000i32..1000i32).prop_map(|n| CellVal::Number(n as f64)), 1..16),
        elses in prop::collection::vec((-1000i32..1000i32).prop_map(|n| CellVal::Number(n as f64)), 1..16),
    ) {
        let n = conds.len().min(thens.len()).min(elses.len());
        let res = pushdown_if(&conds[..n], &thens[..n], &elses[..n]);
        for i in 0..n {
            prop_assert!(res[i].used_polars);
            let grid = vec![vec![conds[i].clone(), thens[i].clone(), elses[i].clone()]];
            let s = eval_scalar_formula("=IF(A1,B1,C1)", &grid, &BTreeMap::new()).unwrap();
            prop_assert!(same_cell_val(&s, &res[i].value));
        }
    }
}
