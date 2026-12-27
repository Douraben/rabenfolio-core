use std::collections::BTreeMap;

use raben_core::sheet_csv::{
    CsvDialect, PolarsAnalysisEngine, SheetEditOverlay, compare_tibetan_bo,
    sort_rows_with_collation,
};
use raben_core::workspace::{OpenMode, Workspace};

fn default_crlf_dialect() -> CsvDialect {
    CsvDialect {
        encoding: "utf-8".to_string(),
        has_bom: false,
        delimiter: ',',
        line_ending: "crlf".to_string(),
        european_numbers: false,
    }
}

#[test]
fn overlay_undo_redo_and_row_shifts_are_exact() {
    let mut overlay = SheetEditOverlay::from_rows(
        vec!["id".into(), "name".into(), "amount".into()],
        vec![
            vec!["1".into(), "Alice".into(), "10".into()],
            vec!["2".into(), "Bob".into(), "20".into()],
            vec!["3".into(), "Cara".into(), "30".into()],
        ],
        default_crlf_dialect(),
    );

    overlay.set_cell(1, 2, "200".into());
    assert_eq!(overlay.effective_cell(1, 2), "200");

    overlay.insert_row(1);
    assert_eq!(overlay.row_count(), 4);
    assert_eq!(overlay.effective_cell(2, 2), "200");

    overlay.delete_row(0);
    assert_eq!(overlay.row_count(), 3);
    assert_eq!(overlay.effective_cell(1, 2), "200");

    assert!(overlay.undo());
    assert_eq!(overlay.row_count(), 4);
    assert_eq!(overlay.effective_cell(2, 2), "200");

    assert!(overlay.undo());
    assert_eq!(overlay.row_count(), 3);
    assert_eq!(overlay.effective_cell(1, 2), "200");

    assert!(overlay.undo());
    assert_eq!(overlay.effective_cell(1, 2), "20");

    assert!(overlay.redo());
    assert_eq!(overlay.effective_cell(1, 2), "200");
}

#[test]
fn bulk_replace_over_100k_rows_promotes_to_column_transform_layer() {
    let base_rows: Vec<Vec<String>> = (0..100_005)
        .map(|i| {
            vec![
                i.to_string(),
                if i % 2 == 0 {
                    "OLD".into()
                } else {
                    "KEEP".into()
                },
            ]
        })
        .collect();
    let mut overlay = SheetEditOverlay::from_rows(
        vec!["id".into(), "status".into()],
        base_rows,
        default_crlf_dialect(),
    );

    let promoted = overlay.bulk_replace_column(1, "OLD", "NEW");
    assert!(promoted);
    assert_eq!(overlay.transform_count(), 1);
    assert_eq!(overlay.dirty_cell_count(), 0);
    assert_eq!(overlay.effective_cell(0, 1), "NEW");
    assert_eq!(overlay.effective_cell(1, 1), "KEEP");
    assert_eq!(overlay.effective_cell(100_004, 1), "NEW");

    assert!(overlay.undo());
    assert_eq!(overlay.transform_count(), 0);
    assert_eq!(overlay.effective_cell(0, 1), "OLD");
}

#[test]
fn query_sql_with_overlay_and_snapshot_save_preserve_crlf() {
    let tmp = tempfile::tempdir().unwrap();
    let _ = Workspace::init(tmp.path()).unwrap();
    let (ws, _) = Workspace::open(tmp.path(), OpenMode::Cli).unwrap();
    let initial = "item,qty\r\nalpha,10\r\nbeta,20\r\n";
    std::fs::write(ws.root().join("sales.csv"), initial).unwrap();

    let mut overlay = SheetEditOverlay::from_csv_bytes(initial.as_bytes(), "en").unwrap();
    overlay.set_cell(0, 1, "99".into());

    let engine = PolarsAnalysisEngine;
    let res = engine
        .query_sql_with_overlay(
            &overlay,
            &BTreeMap::new(),
            "SELECT SUM(qty) AS total FROM self",
            &BTreeMap::new(),
            100,
            2_000,
        )
        .unwrap();
    assert_eq!(res.rows, vec![vec!["119".to_string()]]);

    let snap_id = overlay
        .save_atomic_with_snapshot(&ws, "sales.csv", "pre-save-overlay")
        .unwrap();
    assert!(!snap_id.is_empty());

    let saved = std::fs::read_to_string(ws.root().join("sales.csv")).unwrap();
    assert!(saved.contains("\r\n"));
    assert!(saved.contains("alpha,99\r\n"));
}

#[test]
fn tibetan_collation_orders_root_letters_without_mutating_source() {
    let raw_items = ["ང", "ཁ", "ཨ", "ཀ", "ག"];
    let mut rows: Vec<Vec<String>> = raw_items.iter().map(|s| vec![(*s).to_string()]).collect();
    sort_rows_with_collation(&mut rows, 0, "bo", false);
    let ordered: Vec<&str> = rows.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(ordered, vec!["ཀ", "ཁ", "ག", "ང", "ཨ"]);
    assert_eq!(compare_tibetan_bo("ཀ", "ཁ"), std::cmp::Ordering::Less);
}
