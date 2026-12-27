//! Bidirectional `.xlsx <-> .csv` interop using `calamine` (import) and `rust_xlsxwriter`
//! (export) with cross-sheet formula rewriting, external/DDE formula quarantine
//! (`W_ACTIVE_CONTENT`), Excel 1900 leap-year date conversion, `print_page` setup, and
//! formula-injection protection via mandatory `write_string` on non-formula cells
//! (Contract 01 §4.1–§4.2, §6.2).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use calamine::{Data, Reader, open_workbook_auto};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RabenError, Warning, WarningCode};
use crate::formula::ast::{format_a1, parse_cell_ref, rewrite_sheet_refs};
use crate::schema::serialize_deterministic_json;
use crate::sheet_csv::{SheetSidecar, sniff_and_decode_csv};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XlsxImportResult {
    pub exported_files: Vec<PathBuf>,
    pub workbook_manifest: Option<PathBuf>,
    pub sheets: Vec<String>,
    pub total_rows: usize,
    #[serde(default)]
    pub formulas_extracted: usize,
    #[serde(default)]
    pub formulas_quarantined: usize,
    #[serde(default)]
    pub sidecars_written: Vec<PathBuf>,
    #[serde(default)]
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XlsxExportResult {
    pub output_path: PathBuf,
    pub sheets_written: Vec<String>,
    pub formulas_written: usize,
    pub text_cells_forced_string: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct WorkbookManifest {
    version: u32,
    source_path: String,
    sheets: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sheet_order: Vec<WorkbookSheetEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct WorkbookSheetEntry {
    index: usize,
    name: String,
    csv_file: String,
}

/// Convert an Excel 1900-system serial date number into an ISO-8601 `YYYY-MM-DD` string.
///
/// Accounts for Lotus 1-2-3's fictitious `1900-02-29` bug: `serial >= 60` counts from
/// `1899-12-30`, while `serial < 60` counts from `1899-12-31`.
pub fn excel_1900_serial_to_iso_date(serial: f64) -> String {
    let days = serial.floor() as i64;
    if days == 60 {
        return "1900-02-29".to_string();
    }
    let offset = if days > 60 { -25569 } else { -25568 };
    let z = days + offset + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// Return true if a formula contains dangerous external links, UNC paths, external
/// workbook refs (`[other.xlsx]Sheet!A1`), DDE pipes, or network/system functions that
/// must be quarantined (Contract 01 §4.2).
pub fn is_active_or_external_formula(formula: &str) -> bool {
    let lower = formula.to_ascii_lowercase();
    if lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("file://")
        || lower.contains("ftp://")
        || lower.contains("smb://")
        || lower.contains("\\\\")
        || lower.contains('|')
    {
        return true;
    }
    // External workbook bracket syntax `[other.xlsx]Sheet1!A1` (skip structured refs `[@col]`).
    let bytes = formula.as_bytes();
    let mut bi = 0;
    while bi < bytes.len() {
        if bytes[bi] == b'['
            && bytes.get(bi + 1) != Some(&b'@')
            && let Some(end_off) = formula[bi + 1..].find(']')
        {
            let inside = &formula[bi + 1..bi + 1 + end_off];
            if inside.contains('.') || inside.contains('/') || inside.contains('\\') {
                return true;
            }
        }
        bi += 1;
    }
    // Normalize whitespace before `(` so `WEBSERVICE ("...")` is also caught.
    let compact: String = formula
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    for forbidden in [
        "WEBSERVICE(",
        "FILTERXML(",
        "CALL(",
        "REGISTER.ID(",
        "HYPERLINK(",
        "RTD(",
        "DDE(",
        "EXEC(",
    ] {
        let mut search_from = 0usize;
        while let Some(pos) = compact[search_from..].find(forbidden) {
            let abs = search_from + pos;
            let prev_ok = abs == 0
                || (!compact.as_bytes()[abs - 1].is_ascii_alphanumeric()
                    && compact.as_bytes()[abs - 1] != b'_');
            if prev_ok {
                return true;
            }
            search_from = abs + forbidden.len();
        }
    }
    false
}

fn cell_to_csv_string(data: &Data) -> String {
    match data {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{f:.0}")
            } else {
                format!("{f}")
            }
        }
        Data::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Data::DateTime(dt) => excel_1900_serial_to_iso_date(dt.as_f64()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("{e:?}"),
    }
}

fn sanitize_sheet_filename(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "sheet".to_string()
    } else {
        out
    }
}

fn rel_to_ws(ws_root: &Path, abs: &Path) -> Result<String, RabenError> {
    let canon_root = std::fs::canonicalize(ws_root).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("invalid workspace root: {e}"),
        )
    })?;
    let canon_abs = std::fs::canonicalize(abs).unwrap_or_else(|_| abs.to_path_buf());
    let rel = canon_abs.strip_prefix(&canon_root).map_err(|_| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!(
                "path {} escapes workspace root {}",
                abs.display(),
                ws_root.display()
            ),
        )
    })?;
    Ok(rel.to_string_lossy().replace('\\', "/"))
}

fn resolve_manifest_csv_path(
    sheets_dir: &Path,
    csv_file: &str,
    workspace_root: Option<&Path>,
) -> Result<PathBuf, RabenError> {
    if csv_file.is_empty() || csv_file.starts_with('/') || csv_file.starts_with('\\') {
        return Err(RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("invalid csv_file path in workbook manifest: {csv_file}"),
        ));
    }
    for comp in Path::new(csv_file).components() {
        if matches!(
            comp,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return Err(RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("manifest csv_file escapes sheets dir: {csv_file}"),
            ));
        }
    }
    let canon_sheets = std::fs::canonicalize(sheets_dir).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("sheets dir missing {}: {e}", sheets_dir.display()),
        )
    })?;
    let candidate = canon_sheets.join(csv_file);
    let canon = std::fs::canonicalize(&candidate).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("manifest csv_file not found {csv_file}: {e}"),
        )
    })?;
    if !canon.starts_with(&canon_sheets) {
        return Err(RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("manifest csv_file escapes sheets dir: {csv_file}"),
        ));
    }
    if let Some(ws_root) = workspace_root {
        let canon_ws = std::fs::canonicalize(ws_root).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("invalid workspace root: {e}"),
            )
        })?;
        if !canon.starts_with(&canon_ws) {
            return Err(RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("manifest csv_file escapes workspace root: {csv_file}"),
            ));
        }
    }
    Ok(canon)
}

/// Export a single sheet or all sheets of an `.xlsx` workbook to values-only `.csv`
/// (Phase 1 compatible signature; does not write sidecars unless `xlsx_to_csv_with_formulas` is called).
pub fn xlsx_to_csv(
    input: &Path,
    output_path: &Path,
    sheet: Option<&str>,
    bom: bool,
) -> Result<XlsxImportResult, RabenError> {
    xlsx_to_csv_with_formulas(input, output_path, sheet, bom, None)
}

/// Export `.xlsx` to values-only `.csv` AND extract declarative formulas into `.raben/meta/sheets/`
/// sidecars (quarantining external/DDE/network formulas into `disabled_formulas` with `W_ACTIVE_CONTENT`).
pub fn xlsx_to_csv_with_formulas(
    input: &Path,
    output_path: &Path,
    sheet: Option<&str>,
    bom: bool,
    workspace_root: Option<&Path>,
) -> Result<XlsxImportResult, RabenError> {
    let mut workbook = open_workbook_auto(input).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to open xlsx {}: {e}", input.display()),
        )
    })?;

    let all_sheets = workbook.sheet_names();
    let targets: Vec<String> = match sheet {
        Some(name) => {
            if !all_sheets.iter().any(|s| s == name) {
                return Err(RabenError::new(
                    ErrorCode::ERR_FILE_NOT_FOUND,
                    format!("sheet not found in workbook: {name}"),
                ));
            }
            vec![name.to_string()]
        }
        None => all_sheets.clone(),
    };

    let multi = targets.len() > 1;
    let mut exported_files = Vec::new();
    let mut sidecars_written = Vec::new();
    let mut warnings = Vec::new();
    let mut sheet_map = BTreeMap::new();
    let mut sheet_order = Vec::new();
    let mut sheet_to_csv_filename = BTreeMap::new();
    let mut total_rows = 0usize;
    let mut formulas_extracted = 0usize;
    let mut formulas_quarantined = 0usize;

    let sheets_dir = if multi {
        let stem = output_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("workbook");
        let dir = output_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!("{stem}.sheets"));
        std::fs::create_dir_all(&dir).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create sheets dir: {e}"),
            )
        })?;
        Some(dir)
    } else {
        None
    };

    // Pre-compute sheet name -> exported CSV filename mapping for cross-sheet formula rewriting.
    for (idx, sheet_name) in targets.iter().enumerate() {
        let csv_name = if multi {
            format!("{:02}_{}.csv", idx + 1, sanitize_sheet_filename(sheet_name))
        } else {
            output_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        };
        sheet_to_csv_filename.insert(sheet_name.clone(), csv_name);
    }

    for (idx, sheet_name) in targets.iter().enumerate() {
        let range = workbook.worksheet_range(sheet_name).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read sheet '{sheet_name}': {e}"),
            )
        })?;
        let dest = if let Some(dir) = &sheets_dir {
            dir.join(&sheet_to_csv_filename[sheet_name])
        } else {
            output_path.to_path_buf()
        };
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to create output dir: {e}"),
                )
            })?;
        }

        let mut buf = Vec::new();
        if bom {
            buf.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        {
            let mut wtr = csv::Writer::from_writer(&mut buf);
            for row in range.rows() {
                total_rows += 1;
                let record: Vec<String> = row.iter().map(cell_to_csv_string).collect();
                wtr.write_record(&record).map_err(|e| {
                    RabenError::new(
                        ErrorCode::ERR_FILE_TOO_LARGE,
                        format!("CSV write error: {e}"),
                    )
                })?;
            }
            wtr.flush().map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_TOO_LARGE,
                    format!("CSV flush error: {e}"),
                )
            })?;
        }
        std::fs::write(&dest, buf).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write {}: {e}", dest.display()),
            )
        })?;

        // Extract formulas from the worksheet (values stay strictly in CSV; formulas go to sidecar).
        let mut cell_formulas = BTreeMap::new();
        let mut disabled_formulas = BTreeMap::new();
        if let Ok(frange) = workbook.worksheet_formula(sheet_name) {
            let start = frange.start().unwrap_or((0, 0));
            for (r_off, row) in frange.rows().enumerate() {
                for (c_off, raw_formula) in row.iter().enumerate() {
                    let f = raw_formula.trim();
                    if f.is_empty() {
                        continue;
                    }
                    let with_eq = if f.starts_with('=') {
                        f.to_string()
                    } else {
                        format!("={f}")
                    };
                    let coord = format_a1(start.1 as usize + c_off, start.0 as usize + r_off);
                    if is_active_or_external_formula(&with_eq) {
                        formulas_quarantined += 1;
                        disabled_formulas.insert(coord.clone(), with_eq.clone());
                        warnings.push(
                            Warning::new(
                                WarningCode::W_ACTIVE_CONTENT,
                                format!(
                                    "quarantined external/active formula at {sheet_name}!{coord}"
                                ),
                            )
                            .with_detail("sheet", sheet_name.clone())
                            .with_detail("cell", coord)
                            .with_detail("formula", with_eq),
                        );
                    } else {
                        let rewritten = rewrite_sheet_refs(&with_eq, |sh| {
                            sheet_to_csv_filename.get(sh).cloned()
                        })
                        .unwrap_or(with_eq);
                        formulas_extracted += 1;
                        cell_formulas.insert(coord, rewritten);
                    }
                }
            }
        }

        if let Some(ws_root) = workspace_root
            && (!cell_formulas.is_empty() || !disabled_formulas.is_empty())
        {
            let csv_rel = rel_to_ws(ws_root, &dest)?;
            let mut sidecar = SheetSidecar::new(&csv_rel);
            sidecar.has_bom = bom;
            sidecar.cell_formulas = cell_formulas;
            sidecar.disabled_formulas = disabled_formulas;
            let meta_abs = ws_root
                .join(".raben")
                .join("meta")
                .join("sheets")
                .join(format!("{csv_rel}.meta.json"));
            if let Some(parent) = meta_abs.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    RabenError::new(
                        ErrorCode::ERR_PATH_ESCAPE,
                        format!("failed to create sidecar dir: {e}"),
                    )
                })?;
            }
            std::fs::write(&meta_abs, sidecar.to_deterministic_json()?).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to write sidecar {}: {e}", meta_abs.display()),
                )
            })?;
            sidecars_written.push(meta_abs);
        }

        let csv_name = sheet_to_csv_filename[sheet_name].clone();
        sheet_map.insert(sheet_name.clone(), csv_name.clone());
        sheet_order.push(WorkbookSheetEntry {
            index: idx,
            name: sheet_name.clone(),
            csv_file: csv_name,
        });
        exported_files.push(dest);
    }

    let workbook_manifest = if multi {
        let manifest_path = output_path.with_extension("workbook.json");
        let manifest = WorkbookManifest {
            version: 1,
            source_path: input
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            sheets: sheet_map,
            sheet_order,
        };
        let manifest_json = serialize_deterministic_json(&manifest)?;
        std::fs::write(&manifest_path, manifest_json).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write workbook manifest: {e}"),
            )
        })?;
        Some(manifest_path)
    } else {
        None
    };

    Ok(XlsxImportResult {
        exported_files,
        workbook_manifest,
        sheets: targets,
        total_rows,
        formulas_extracted,
        formulas_quarantined,
        sidecars_written,
        warnings,
    })
}

fn load_sidecar_if_present(workspace_root: Option<&Path>, csv_path: &Path) -> Option<SheetSidecar> {
    let ws = workspace_root?;
    let rel = rel_to_ws(ws, csv_path).ok()?;
    let meta_path = ws
        .join(".raben")
        .join("meta")
        .join("sheets")
        .join(format!("{rel}.meta.json"));
    if meta_path.exists() {
        SheetSidecar::load(&meta_path).ok().map(|(sc, _)| sc)
    } else {
        None
    }
}

/// Export a single `.csv` or a multi-sheet `.workbook.json` back into an `.xlsx` workbook.
///
/// Restores declarative native Excel formulas from sidecars (rewriting CSV sheet qualifiers
/// back to worksheet names) and applies `print_page` settings. All non-formula text cells—
/// including cells beginning with `=`, `+`, `-`, or `@`—are forced through `write_string`
/// to prevent formula injection (Contract 01 §4.2).
pub fn csv_to_xlsx(
    input_path: &Path,
    output_xlsx: &Path,
    workspace_root: Option<&Path>,
) -> Result<XlsxExportResult, RabenError> {
    // Resolve sheet list from either a `.workbook.json` manifest or a single `.csv`.
    let sheets: Vec<(String, PathBuf)> = if input_path
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.ends_with(".workbook.json"))
    {
        let raw = std::fs::read_to_string(input_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!(
                    "failed to read workbook manifest {}: {e}",
                    input_path.display()
                ),
            )
        })?;
        let manifest: WorkbookManifest = serde_json::from_str(&raw).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("invalid workbook manifest: {e}"),
            )
        })?;
        let stem = input_path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|n| n.strip_suffix(".workbook.json"))
            .unwrap_or("workbook");
        let sheets_dir = input_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!("{stem}.sheets"));
        if !manifest.sheet_order.is_empty() {
            let mut ordered = manifest.sheet_order;
            ordered.sort_by_key(|e| e.index);
            let mut pairs = Vec::with_capacity(ordered.len());
            for e in ordered {
                let p = resolve_manifest_csv_path(&sheets_dir, &e.csv_file, workspace_root)?;
                pairs.push((e.name, p));
            }
            pairs
        } else {
            let mut pairs = Vec::with_capacity(manifest.sheets.len());
            for (name, file) in manifest.sheets {
                let p = resolve_manifest_csv_path(&sheets_dir, &file, workspace_root)?;
                pairs.push((name, p));
            }
            pairs
        }
    } else {
        let sheet_name = input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Sheet1")
            .chars()
            .take(31)
            .collect::<String>();
        vec![(sheet_name, input_path.to_path_buf())]
    };

    // Map CSV filenames back to Excel worksheet names for cross-sheet formula restoration.
    let mut csv_to_sheet: BTreeMap<String, String> = BTreeMap::new();
    for (sheet_name, csv_path) in &sheets {
        if let Some(fname) = csv_path.file_name().and_then(|s| s.to_str()) {
            csv_to_sheet.insert(fname.to_string(), sheet_name.clone());
        }
    }

    let mut workbook = Workbook::new();
    let mut sheets_written = Vec::new();
    let mut formulas_written = 0usize;
    let mut text_cells_forced_string = 0usize;

    for (sheet_name, csv_path) in &sheets {
        let raw_bytes = std::fs::read(csv_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read csv {}: {e}", csv_path.display()),
            )
        })?;
        let (decoded, dialect) = sniff_and_decode_csv(&raw_bytes, "auto")?;
        let sidecar = load_sidecar_if_present(workspace_root, csv_path);

        let safe_name: String = sheet_name.chars().take(31).collect();
        let ws = workbook.add_worksheet();
        ws.set_name(&safe_name).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("invalid Excel worksheet name '{safe_name}': {e}"),
            )
        })?;

        if let Some(sc) = &sidecar
            && let Some(pp) = &sc.print_page
        {
            if pp.landscape {
                ws.set_landscape();
            }
            if pp.fit_to_pages_wide.is_some() || pp.fit_to_pages_tall.is_some() {
                ws.set_print_fit_to_pages(
                    pp.fit_to_pages_wide.unwrap_or(1),
                    pp.fit_to_pages_tall.unwrap_or(0),
                );
            }
            if let Some(rep) = pp.repeat_header_rows
                && rep > 0
            {
                ws.set_repeat_rows(0, rep - 1).map_err(|e| {
                    RabenError::new(
                        ErrorCode::ERR_FILE_TOO_LARGE,
                        format!("failed to set repeat rows: {e}"),
                    )
                })?;
            }
        }

        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(false)
            .delimiter(dialect.delimiter as u8)
            .from_reader(decoded.as_bytes());
        for (r_idx, rec) in rdr.records().enumerate() {
            let record = rec.map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_ENCODING_DECODE_FAILED,
                    format!("CSV parse error in {}: {e}", csv_path.display()),
                )
            })?;
            for (c_idx, field) in record.iter().enumerate() {
                let row_u32 = r_idx as u32;
                let col_u16 = c_idx as u16;
                if field.is_empty() {
                    continue;
                }
                let coord = format_a1(c_idx, r_idx);
                let has_formula = sidecar
                    .as_ref()
                    .and_then(|sc| sc.cell_formulas.get(&coord))
                    .is_some();
                if has_formula {
                    continue;
                }
                let first_ch = field.chars().next();
                let dangerous_prefix = matches!(first_ch, Some('=' | '+' | '-' | '@'));
                let is_tibetan_num = crate::sheet_csv::contains_tibetan_digits(field);
                if dangerous_prefix || is_tibetan_num {
                    ws.write_string(row_u32, col_u16, field).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_FILE_TOO_LARGE,
                            format!("xlsx write_string failed at {coord}: {e}"),
                        )
                    })?;
                    if dangerous_prefix {
                        text_cells_forced_string += 1;
                    }
                } else if let Ok(n) = field.trim().parse::<f64>()
                    && n.is_finite()
                    && field
                        .trim()
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E'))
                    && !(field.trim().len() > 1
                        && field.trim().starts_with('0')
                        && !field.trim().starts_with("0."))
                {
                    ws.write_number(row_u32, col_u16, n).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_FILE_TOO_LARGE,
                            format!("xlsx write_number failed at {coord}: {e}"),
                        )
                    })?;
                } else {
                    ws.write_string(row_u32, col_u16, field).map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_FILE_TOO_LARGE,
                            format!("xlsx write_string failed at {coord}: {e}"),
                        )
                    })?;
                }
            }
        }

        if let Some(sc) = &sidecar {
            for (coord, raw_formula) in &sc.cell_formulas {
                let Some(cref) = parse_cell_ref(coord) else {
                    continue;
                };
                if is_active_or_external_formula(raw_formula) {
                    continue;
                }
                let excel_formula =
                    rewrite_sheet_refs(raw_formula, |q| csv_to_sheet.get(q).cloned())
                        .unwrap_or_else(|_| raw_formula.clone());
                ws.write_formula(cref.row as u32, cref.col as u16, excel_formula.as_str())
                    .map_err(|e| {
                        RabenError::new(
                            ErrorCode::ERR_FORMULA_SYNTAX,
                            format!("xlsx write_formula failed at {coord}: {e}"),
                        )
                    })?;
                formulas_written += 1;
            }
        }

        sheets_written.push(safe_name);
    }

    if let Some(parent) = output_xlsx.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create output dir: {e}"),
            )
        })?;
    }
    workbook.save(output_xlsx).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_TOO_LARGE,
            format!("failed to save xlsx {}: {e}", output_xlsx.display()),
        )
    })?;

    Ok(XlsxExportResult {
        output_path: output_xlsx.to_path_buf(),
        sheets_written,
        formulas_written,
        text_cells_forced_string,
    })
}
