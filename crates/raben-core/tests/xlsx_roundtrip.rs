use std::collections::BTreeMap;

use calamine::{Data, Reader, open_workbook_auto};
use raben_core::compat_io::{
    csv_to_xlsx, is_active_or_external_formula, xlsx_to_csv_with_formulas,
};
use raben_core::error::WarningCode;
use raben_core::sheet_csv::{PrintPageConfig, SheetSidecar};
use rust_xlsxwriter::{Formula, Workbook};

#[test]
fn xlsx_formula_quarantine_and_cross_sheet_rewrite() {
    assert!(is_active_or_external_formula(
        "=WEBSERVICE(\"https://evil.test\")"
    ));
    assert!(is_active_or_external_formula("=cmd|' /C calc'!A0"));
    assert!(is_active_or_external_formula(
        "='\\\\server\\share\\[book.xlsx]S1'!A1"
    ));
    assert!(!is_active_or_external_formula("=SUM(A1:A5)"));
    assert!(!is_active_or_external_formula("=RECALL(A1)"));

    let dir = tempfile::tempdir().unwrap();
    let xlsx_in = dir.path().join("book.xlsx");
    let mut wb = Workbook::new();
    let s1 = wb.add_worksheet().set_name("Summary").unwrap();
    s1.write_string(0, 0, "metric").unwrap();
    s1.write_string(0, 1, "val").unwrap();
    s1.write_string(1, 0, "total").unwrap();
    s1.write_formula(1, 1, Formula::new("=APAC!B2*2").set_result("200"))
        .unwrap();
    s1.write_formula(
        2,
        1,
        Formula::new("=WEBSERVICE(\"https://attacker.example\")").set_result("0"),
    )
    .unwrap();

    let s2 = wb.add_worksheet().set_name("APAC").unwrap();
    s2.write_string(0, 0, "region").unwrap();
    s2.write_string(0, 1, "sales").unwrap();
    s2.write_string(1, 0, "Tokyo").unwrap();
    s2.write_number(1, 1, 100.0).unwrap();
    wb.save(&xlsx_in).unwrap();

    let csv_out = dir.path().join("book.csv");
    let res = xlsx_to_csv_with_formulas(&xlsx_in, &csv_out, None, false, Some(dir.path())).unwrap();
    assert_eq!(res.sheets.len(), 2);
    assert_eq!(res.formulas_extracted, 1);
    assert_eq!(res.formulas_quarantined, 1);
    assert!(
        res.warnings
            .iter()
            .any(|w| w.code == WarningCode::W_ACTIVE_CONTENT)
    );

    // Disk CSV contains ONLY evaluated cached value, never raw `=APAC!B2*2`.
    let summary_csv = std::fs::read_to_string(&res.exported_files[0]).unwrap();
    assert!(summary_csv.contains("total,200"));
    assert!(!summary_csv.contains("=APAC"));
    assert!(!summary_csv.contains("WEBSERVICE"));

    // Sidecar carries rewritten cross-sheet formula AND quarantined disabled_formulas.
    let meta_path = dir
        .path()
        .join(".raben/meta/sheets/book.sheets/01_Summary.csv.meta.json");
    let (sc, _) = SheetSidecar::load(&meta_path).unwrap();
    assert_eq!(
        sc.cell_formulas.get("B2").map(String::as_str),
        Some("='02_APAC.csv'!B2 * 2")
    );
    assert!(sc.disabled_formulas.contains_key("B3"));

    // Round-trip back to .xlsx restores native Excel cross-sheet formula.
    let manifest_path = res.workbook_manifest.unwrap();
    let xlsx_roundtrip = dir.path().join("roundtrip.xlsx");
    let exp = csv_to_xlsx(&manifest_path, &xlsx_roundtrip, Some(dir.path())).unwrap();
    assert_eq!(exp.sheets_written, vec!["Summary", "APAC"]);
    assert_eq!(exp.formulas_written, 1);

    let mut reopened = open_workbook_auto(&xlsx_roundtrip).unwrap();
    let frange = reopened.worksheet_formula("Summary").unwrap();
    let f_b2 = frange.get_value((1, 1)).cloned().unwrap_or_default();
    assert!(
        f_b2.contains("APAC!B2") || f_b2.contains("APAC'!B2"),
        "unexpected round-tripped formula: {f_b2}"
    );
}

#[test]
fn csv_to_xlsx_blocks_formula_injection_via_write_string() {
    let dir = tempfile::tempdir().unwrap();
    let csv_in = dir.path().join("notes.csv");
    std::fs::write(
        &csv_in,
        "item,note\n1,\"=1+1\"\n2,\"+cmd|'/C calc'!A0\"\n3,\"-10+20\"\n4,\"@SUM(1,2)\"\n",
    )
    .unwrap();

    // Sidecar has NO formula for column B, only print_page config.
    let meta_dir = dir.path().join(".raben/meta/sheets");
    std::fs::create_dir_all(&meta_dir).unwrap();
    let mut sc = SheetSidecar::new("notes.csv");
    sc.cell_formulas = BTreeMap::new();
    sc.print_page = Some(PrintPageConfig {
        landscape: true,
        fit_to_pages_wide: Some(1),
        fit_to_pages_tall: Some(0),
        repeat_header_rows: Some(1),
    });
    std::fs::write(
        meta_dir.join("notes.csv.meta.json"),
        sc.to_deterministic_json().unwrap(),
    )
    .unwrap();

    let xlsx_out = dir.path().join("notes.xlsx");
    let exp = csv_to_xlsx(&csv_in, &xlsx_out, Some(dir.path())).unwrap();
    assert_eq!(exp.formulas_written, 0);
    assert_eq!(exp.text_cells_forced_string, 4);

    let mut wb = open_workbook_auto(&xlsx_out).unwrap();
    let range = wb.worksheet_range("notes").unwrap();
    assert_eq!(range.get((1, 1)), Some(&Data::String("=1+1".to_string())));
    assert_eq!(
        range.get((2, 1)),
        Some(&Data::String("+cmd|'/C calc'!A0".to_string()))
    );
    assert_eq!(range.get((3, 1)), Some(&Data::String("-10+20".to_string())));
    assert_eq!(
        range.get((4, 1)),
        Some(&Data::String("@SUM(1,2)".to_string()))
    );
    // [I11] Expanded active/external formula quarantine checks.
    assert!(is_active_or_external_formula(
        "=RTD(\"prog\",\"\",\"topic\")"
    ));
    assert!(is_active_or_external_formula(
        "=WEBSERVICE (\"https://evil.test\")"
    ));
    assert!(is_active_or_external_formula("='[other.xlsx]Sheet1'!A1"));
    assert!(is_active_or_external_formula(
        "=HYPERLINK(\"ftp://evil.test\")"
    ));

    // [C4] rewrite_sheet_refs preserves operator precedence.
    let rewritten =
        raben_core::formula::rewrite_sheet_refs("=('Summary'!A1+'Summary'!B1)*2", |s| {
            Some(format!("{s}.csv"))
        })
        .unwrap();
    assert_eq!(rewritten, "=('Summary.csv'!A1 + 'Summary.csv'!B1) * 2");
    assert_eq!(
        raben_core::formula::rewrite_sheet_refs("=-(1+2)", |_| None).unwrap(),
        "=-(1 + 2)"
    );
    assert_eq!(
        raben_core::formula::rewrite_sheet_refs("=(1+2)%", |_| None).unwrap(),
        "=(1 + 2)%"
    );

    // [C2] .workbook.json manifest path traversal must return ERR_PATH_ESCAPE.
    let dir = tempfile::tempdir().unwrap();
    let manifest = dir.path().join("evil.workbook.json");
    std::fs::create_dir_all(dir.path().join("evil.sheets")).unwrap();
    std::fs::write(
        &manifest,
        r#"{"version":1,"source_path":"evil.xlsx","sheets":{"S":"../secret.csv"}}"#,
    )
    .unwrap();
    let err = csv_to_xlsx(&manifest, &dir.path().join("out.xlsx"), Some(dir.path())).unwrap_err();
    assert_eq!(err.code, raben_core::error::ErrorCode::ERR_PATH_ESCAPE);

    // And worksheet_formula must be completely empty (zero injected formulas).
    if let Ok(frange) = wb.worksheet_formula("notes") {
        let non_empty: Vec<_> = frange
            .rows()
            .flat_map(|r| r.iter())
            .filter(|s| !s.trim().is_empty())
            .collect();
        assert!(non_empty.is_empty(), "unexpected formulas: {non_empty:?}");
    }
}
