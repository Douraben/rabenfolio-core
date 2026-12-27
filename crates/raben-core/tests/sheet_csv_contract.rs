use std::collections::BTreeMap;

use raben_core::compat_io::{excel_1900_serial_to_iso_date, xlsx_to_csv};
use raben_core::error::ErrorCode;
use raben_core::formula::{CellVal, eval_all_cell_formulas, eval_scalar_formula};
use raben_core::schema::SchemaStatus;
use raben_core::sheet_csv::{
    AnalysisEngine, PolarsAnalysisEngine, ScalarParam, SheetSidecar, contains_tibetan_digits,
    encode_csv_preserving_dialect, normalize_european_cell, sniff_and_decode_csv,
    validate_and_bind_sql,
};
use raben_core::workspace::config::PrivacyConfig;

#[test]
fn european_csv_regex_and_encoding_preservation() {
    assert_eq!(normalize_european_cell("1.234,56"), "1234.56");
    assert_eq!(normalize_european_cell("-12.345.678,9"), "-12345678.9");
    // Must never corrupt dates, versions, or IPv4 addresses.
    assert_eq!(normalize_european_cell("25.12.2026"), "25.12.2026");
    assert_eq!(normalize_european_cell("1.2.3"), "1.2.3");
    assert_eq!(normalize_european_cell("10.0.0.1"), "10.0.0.1");

    // UTF-8 BOM + CRLF round-trip preservation.
    let raw = b"\xEF\xBB\xBFregion;amount\r\nDE;1.234,56\r\n";
    let (decoded, dialect) = sniff_and_decode_csv(raw, "de").unwrap();
    assert_eq!(dialect.encoding, "utf-8");
    assert!(dialect.has_bom);
    assert_eq!(dialect.line_ending, "crlf");
    assert_eq!(dialect.delimiter, ';');
    assert!(dialect.european_numbers);
    assert_eq!(encode_csv_preserving_dialect(&decoded, &dialect), raw);

    // Invalid UTF-8 under Tibetan locale fails cleanly.
    let bad_bo = &[0xFF, 0xFE, 0x00, 0x80];
    assert_eq!(
        sniff_and_decode_csv(bad_bo, "bo").unwrap_err().code,
        ErrorCode::ERR_ENCODING_DECODE_FAILED
    );

    // Tibetan numerals stay text.
    assert!(contains_tibetan_digits("༢༠༢༦"));
    assert!(!contains_tibetan_digits("2026"));
}

#[test]
fn zero_pii_profile_and_tibetan_numeral_text_dtype() {
    let dir = tempfile::tempdir().unwrap();
    let csv_path = dir.path().join("customers.csv");
    std::fs::write(
        &csv_path,
        "id,user_email,bo_code,amount\n1,alice@example.com,༢༠༢༦,100\n2,bob@example.com,༢༠༢༧,200\n",
    )
    .unwrap();

    let engine = PolarsAnalysisEngine;
    let no_samples = PrivacyConfig {
        allow_sample_rows: false,
        redact_columns: vec![],
    };
    let p1 = engine.profile(&csv_path, "en", 5, &no_samples).unwrap();
    assert!(p1.sample_rows.is_empty());
    assert_eq!(p1.columns[2].dtype, "String");

    let redacted = PrivacyConfig {
        allow_sample_rows: true,
        redact_columns: vec!["*email*".to_string()],
    };
    let p2 = engine.profile(&csv_path, "en", 5, &redacted).unwrap();
    assert_eq!(p2.sample_rows[0][1], "[REDACTED]");
    assert_eq!(p2.sample_rows[1][1], "[REDACTED]");
}

#[test]
fn sql_sandbox_blocks_table_functions_and_large_cross_join_but_allows_small() {
    let mut rows = BTreeMap::new();
    rows.insert("self".to_string(), 100);
    rows.insert("small".to_string(), 50);
    rows.insert("huge".to_string(), 50_000);
    let params = BTreeMap::from([("region".to_string(), ScalarParam::String("APAC's".into()))]);

    // Table function denied.
    assert_eq!(
        validate_and_bind_sql(
            "SELECT * FROM read_csv('/etc/passwd')",
            &["self"],
            &rows,
            &params
        )
        .unwrap_err()
        .code,
        ErrorCode::ERR_SQL_FORBIDDEN_CONSTRUCT
    );
    // Non-query denied.
    assert_eq!(
        validate_and_bind_sql("DROP TABLE self", &["self"], &rows, &params)
            .unwrap_err()
            .code,
        ErrorCode::ERR_SQL_READONLY_VIOLATION
    );
    // Small CROSS JOIN (100 * 50 = 5,000 <= 1,000,000) allowed.
    assert!(
        validate_and_bind_sql(
            "SELECT * FROM self CROSS JOIN small",
            &["self", "small"],
            &rows,
            &params
        )
        .is_ok()
    );
    // Large CROSS JOIN (100 * 50,000 = 5,000,000 > 1,000,000) denied.
    assert_eq!(
        validate_and_bind_sql(
            "SELECT * FROM self CROSS JOIN huge",
            &["self", "huge"],
            &rows,
            &params
        )
        .unwrap_err()
        .code,
        ErrorCode::ERR_SQL_FORBIDDEN_CONSTRUCT
    );
    // Typed scalar $param binding escapes single quotes.
    let bound = validate_and_bind_sql(
        "SELECT * FROM self WHERE region = $region",
        &["self"],
        &rows,
        &params,
    )
    .unwrap();
    assert!(bound.contains("'APAC''s'"));
}

#[test]
fn formula_skeleton_evaluates_a1_and_detects_cycles_and_unknown_functions() {
    let grid = vec![
        vec![CellVal::Number(10.0), CellVal::Number(20.0)],
        vec![CellVal::Number(30.0), CellVal::Number(1.005)],
    ];
    let mut formulas = BTreeMap::new();
    formulas.insert("C1".to_string(), "=SUM(A1:B1)".to_string());
    formulas.insert("C2".to_string(), "=ROUND(B2,2)".to_string());
    let out = eval_all_cell_formulas(&grid, &formulas).unwrap();
    assert_eq!(out["C1"], CellVal::Number(30.0));
    assert_eq!(out["C2"], CellVal::Number(1.01));

    let mut cyclic = BTreeMap::new();
    cyclic.insert("A1".to_string(), "=B1".to_string());
    cyclic.insert("B1".to_string(), "=A1".to_string());
    assert_eq!(
        eval_all_cell_formulas(&grid, &cyclic).unwrap_err().code,
        ErrorCode::ERR_FORMULA_CYCLE
    );

    assert_eq!(
        eval_scalar_formula("=UNKNOWNFUNC(1)", &grid, &BTreeMap::new())
            .unwrap_err()
            .code,
        ErrorCode::ERR_FORMULA_SYNTAX
    );
}

#[test]
fn sidecar_migrates_legacy_expr_sql() {
    let raw = r#"{
        "version": 0,
        "source_path": "sales.csv",
        "derived_columns": [{"name": "m", "expr_sql": "a/b"}],
        "extra_flag": true
    }"#;
    let (sc, status) = SheetSidecar::parse_str(raw).unwrap();
    assert_eq!(status, SchemaStatus::MigratedInMemory { from: 0, to: 1 });
    assert_eq!(sc.extra["derived_columns"][0]["legacy_expr_sql"], "a/b");
    assert_eq!(sc.extra["extra_flag"], true);
}

#[test]
fn xlsx_to_csv_handles_1900_dates_and_multisheet_workbook() {
    // 46016 = 2025-12-25 in Excel 1900 serial system (serial >= 60 uses 1899-12-30).
    assert_eq!(excel_1900_serial_to_iso_date(60.0), "1900-02-29");
    assert_eq!(excel_1900_serial_to_iso_date(61.0), "1900-03-01");
    assert_eq!(excel_1900_serial_to_iso_date(46016.0), "2025-12-25");

    let dir = tempfile::tempdir().unwrap();
    let xlsx_path = dir.path().join("budget.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s1 = wb.add_worksheet().set_name("Summary").unwrap();
    s1.write_string(0, 0, "metric").unwrap();
    s1.write_string(0, 1, "value").unwrap();
    s1.write_string(1, 0, "revenue").unwrap();
    s1.write_number(1, 1, 1234.5).unwrap();
    let s2 = wb.add_worksheet().set_name("Details").unwrap();
    s2.write_string(0, 0, "region").unwrap();
    s2.write_string(1, 0, "APAC").unwrap();
    wb.save(&xlsx_path).unwrap();

    let out_csv = dir.path().join("budget.csv");
    let res = xlsx_to_csv(&xlsx_path, &out_csv, None, true).unwrap();
    assert_eq!(res.sheets.len(), 2);
    assert_eq!(res.exported_files.len(), 2);
    assert!(res.workbook_manifest.as_ref().unwrap().exists());
    let first_bytes = std::fs::read(&res.exported_files[0]).unwrap();
    assert!(first_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
}
