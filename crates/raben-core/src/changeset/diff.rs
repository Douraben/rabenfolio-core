//! Security-focused ChangeSet diff summaries: zero-width & bidi control character
//! highlighting, active-content/external-URL counts, `blob_output` provenance, and
//! automatic large-table structured CSV diffs (Contract 02 §6).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::changeset::ChangeSet;
use crate::deck_html::scan_active_content;
use crate::sheet_csv::SheetSidecar;
use crate::workspace::Workspace;

pub const LARGE_CSV_ROW_THRESHOLD: usize = 1_000;
pub const LARGE_CSV_BYTE_THRESHOLD: usize = 2 * 1024 * 1024;
pub const MAX_DIFF_SAMPLE_ROWS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspiciousCharHit {
    pub path: String,
    pub codepoint: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarFormulaDelta {
    pub target: String,
    pub old_formula: Option<String>,
    pub new_formula: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NumericColDelta {
    pub column: String,
    pub old_sum: f64,
    pub new_sum: f64,
    pub old_avg: f64,
    pub new_avg: f64,
    pub old_null_rate: f64,
    pub new_null_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobProvenanceSummary {
    pub op_id: String,
    pub path: String,
    pub depends_on: Vec<String>,
    pub invalidated: bool,
    pub source_preview: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LargeTableDiff {
    pub path: String,
    pub added_columns: Vec<String>,
    pub removed_columns: Vec<String>,
    pub row_delta: i64,
    #[serde(default)]
    pub dtype_changes: Vec<String>,
    #[serde(default)]
    pub sidecar_formula_deltas: Vec<SidecarFormulaDelta>,
    #[serde(default)]
    pub numeric_deltas: Vec<NumericColDelta>,
    pub sample_diff_rows: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeSetDiffView {
    pub changeset_id: String,
    pub file_count: usize,
    pub script_hits: usize,
    pub external_url_hits: usize,
    pub suspicious_chars: Vec<SuspiciousCharHit>,
    pub provenance_ops: Vec<String>,
    #[serde(default)]
    pub blob_sources: Vec<BlobProvenanceSummary>,
    pub large_table_diffs: Vec<LargeTableDiff>,
}

fn is_suspicious_invisible_or_bidi(ch: char) -> bool {
    let cp = ch as u32;
    matches!(cp, 0x200B..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069)
}

fn scan_text_risks(
    path: &str,
    text: &str,
    script_hits: &mut usize,
    external_url_hits: &mut usize,
    suspicious_chars: &mut Vec<SuspiciousCharHit>,
) {
    let active = scan_active_content(text);
    for w in active {
        if let Some(m) = w.details.get("matches").and_then(|v| v.as_u64()) {
            *script_hits += m as usize;
        }
    }
    *external_url_hits += text.matches("http://").count() + text.matches("https://").count();

    let mut counts = BTreeMap::new();
    for ch in text.chars() {
        if is_suspicious_invisible_or_bidi(ch) {
            *counts
                .entry(format!("U+{:04X}", ch as u32))
                .or_insert(0usize) += 1;
        }
    }
    for (codepoint, count) in counts {
        suspicious_chars.push(SuspiciousCharHit {
            path: path.to_string(),
            codepoint,
            count,
        });
    }
}

fn infer_column_dtype(rows: &[Vec<String>], col_idx: usize) -> &'static str {
    let mut saw_non_empty = false;
    let mut all_int = true;
    let mut all_float = true;
    let mut all_bool = true;

    for row in rows {
        let val = row.get(col_idx).map(|s| s.trim()).unwrap_or("");
        if val.is_empty() {
            continue;
        }
        saw_non_empty = true;
        if val.parse::<i64>().is_err() {
            all_int = false;
        }
        if val.parse::<f64>().is_err() {
            all_float = false;
        }
        let lower = val.to_ascii_lowercase();
        if !matches!(lower.as_str(), "true" | "false") {
            all_bool = false;
        }
    }

    if !saw_non_empty {
        "null"
    } else if all_int {
        "i64"
    } else if all_float {
        "f64"
    } else if all_bool {
        "bool"
    } else {
        "str"
    }
}

fn parse_csv_simple(text: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.as_bytes());
    let mut all_rows: Vec<Vec<String>> = Vec::new();
    for rec in rdr.records().flatten() {
        all_rows.push(rec.iter().map(ToString::to_string).collect());
    }
    if all_rows.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let header = all_rows.remove(0);
    (header, all_rows)
}

fn compute_col_numeric_stats(rows: &[Vec<String>], col_idx: usize) -> Option<(f64, f64, f64)> {
    if rows.is_empty() {
        return None;
    }
    let mut nulls = 0usize;
    let mut sum = 0.0f64;
    let mut count = 0usize;
    let mut non_numeric = false;

    for row in rows {
        let val = row.get(col_idx).map(|s| s.trim()).unwrap_or("");
        if val.is_empty() {
            nulls += 1;
            continue;
        }
        match val.parse::<f64>() {
            Ok(n) if n.is_finite() => {
                sum += n;
                count += 1;
            }
            _ => {
                non_numeric = true;
                break;
            }
        }
    }
    if non_numeric || count == 0 {
        return None;
    }
    let avg = sum / (count as f64);
    let null_rate = (nulls as f64) / (rows.len() as f64);
    Some((sum, avg, null_rate))
}

fn compute_sidecar_formula_deltas(
    ws: &Workspace,
    meta_path: Option<&str>,
    new_meta_content: Option<&str>,
) -> Vec<SidecarFormulaDelta> {
    let Some(new_raw) = new_meta_content else {
        return Vec::new();
    };
    let Ok((new_sc, _)) = SheetSidecar::parse_str(new_raw) else {
        return Vec::new();
    };
    let old_sc = meta_path.and_then(|mp| {
        let abs = ws.root().join(mp);
        SheetSidecar::load(&abs).ok().map(|(s, _)| s)
    });

    let mut deltas = Vec::new();
    let mut all_cell_keys = BTreeSet::new();
    if let Some(ref osc) = old_sc {
        all_cell_keys.extend(osc.cell_formulas.keys().cloned());
    }
    all_cell_keys.extend(new_sc.cell_formulas.keys().cloned());
    for k in all_cell_keys {
        let o = old_sc
            .as_ref()
            .and_then(|s| s.cell_formulas.get(&k))
            .cloned();
        let n = new_sc.cell_formulas.get(&k).cloned();
        if o != n {
            deltas.push(SidecarFormulaDelta {
                target: k,
                old_formula: o,
                new_formula: n,
            });
        }
    }

    let mut all_col_keys = BTreeSet::new();
    if let Some(ref osc) = old_sc {
        all_col_keys.extend(osc.column_formulas.keys().cloned());
    }
    all_col_keys.extend(new_sc.column_formulas.keys().cloned());
    for k in all_col_keys {
        let o = old_sc
            .as_ref()
            .and_then(|s| s.column_formulas.get(&k))
            .cloned();
        let n = new_sc.column_formulas.get(&k).cloned();
        if o != n {
            deltas.push(SidecarFormulaDelta {
                target: format!("col:{k}"),
                old_formula: o,
                new_formula: n,
            });
        }
    }

    deltas
}

pub fn build_diff_view(ws: &Workspace, cs: &ChangeSet) -> ChangeSetDiffView {
    let mut unique_paths = BTreeSet::new();
    let mut script_hits = 0usize;
    let mut external_url_hits = 0usize;
    let mut suspicious_chars = Vec::new();
    let mut provenance_ops = Vec::new();
    let mut blob_sources = Vec::new();
    let mut large_table_diffs = Vec::new();

    for op in &cs.operations {
        unique_paths.insert(op.path.as_str());

        let is_blob = op.kind == "blob_output" || op.blob_rel_path.is_some();
        if !op.depends_on.is_empty() || is_blob {
            if !op.depends_on.is_empty() {
                provenance_ops.push(op.op_id.clone());
            }
            if is_blob {
                let preview = op
                    .blob_rel_path
                    .clone()
                    .or_else(|| {
                        op.content
                            .as_deref()
                            .map(|c| c.chars().take(120).collect::<String>())
                    })
                    .unwrap_or_default();
                blob_sources.push(BlobProvenanceSummary {
                    op_id: op.op_id.clone(),
                    path: op.path.clone(),
                    depends_on: op.depends_on.clone(),
                    invalidated: op.invalidated,
                    source_preview: preview,
                });
            }
        }

        if let Some(patch_text) = &op.patch_content {
            scan_text_risks(
                &op.path,
                patch_text,
                &mut script_hits,
                &mut external_url_hits,
                &mut suspicious_chars,
            );
        }

        let Some(new_text) = &op.content else {
            continue;
        };

        scan_text_risks(
            &op.path,
            new_text,
            &mut script_hits,
            &mut external_url_hits,
            &mut suspicious_chars,
        );

        // Automatically switch large CSV changes to structured diff summary.
        if op.path.ends_with(".csv") {
            let old_text = std::fs::read_to_string(ws.root().join(&op.path)).unwrap_or_default();
            let old_lines: Vec<&str> = old_text.lines().collect();
            let new_lines: Vec<&str> = new_text.lines().collect();
            let max_rows = old_lines.len().max(new_lines.len());
            if max_rows > LARGE_CSV_ROW_THRESHOLD
                || new_text.len() > LARGE_CSV_BYTE_THRESHOLD
                || old_text.len() > LARGE_CSV_BYTE_THRESHOLD
            {
                let (old_hdr, old_rows) = parse_csv_simple(&old_text);
                let (new_hdr, new_rows) = parse_csv_simple(new_text);

                let added_columns = new_hdr
                    .iter()
                    .filter(|c| !old_hdr.contains(c))
                    .cloned()
                    .collect();
                let removed_columns = old_hdr
                    .iter()
                    .filter(|c| !new_hdr.contains(c))
                    .cloned()
                    .collect();

                let mut dtype_changes = Vec::new();
                let mut numeric_deltas = Vec::new();
                for (new_idx, col_name) in new_hdr.iter().enumerate() {
                    if let Some(old_idx) = old_hdr.iter().position(|h| h == col_name) {
                        let old_dt = infer_column_dtype(&old_rows, old_idx);
                        let new_dt = infer_column_dtype(&new_rows, new_idx);
                        if old_dt != new_dt {
                            dtype_changes.push(format!("{col_name}: {old_dt} -> {new_dt}"));
                        }
                        if let (Some((o_sum, o_avg, o_nr)), Some((n_sum, n_avg, n_nr))) = (
                            compute_col_numeric_stats(&old_rows, old_idx),
                            compute_col_numeric_stats(&new_rows, new_idx),
                        ) && ((o_sum - n_sum).abs() > 1e-9
                            || (o_avg - n_avg).abs() > 1e-9
                            || (o_nr - n_nr).abs() > 1e-9)
                        {
                            numeric_deltas.push(NumericColDelta {
                                column: col_name.clone(),
                                old_sum: o_sum,
                                new_sum: n_sum,
                                old_avg: o_avg,
                                new_avg: n_avg,
                                old_null_rate: o_nr,
                                new_null_rate: n_nr,
                            });
                        }
                    }
                }

                let sidecar_formula_deltas = compute_sidecar_formula_deltas(
                    ws,
                    op.meta_path.as_deref(),
                    op.meta_content.as_deref(),
                );

                let mut sample_diff_rows = Vec::new();
                for idx in 1..max_rows {
                    let o = old_lines.get(idx).copied().unwrap_or("");
                    let n = new_lines.get(idx).copied().unwrap_or("");
                    if o != n {
                        sample_diff_rows.push(format!("row {idx}: -{o} | +{n}"));
                        if sample_diff_rows.len() >= MAX_DIFF_SAMPLE_ROWS {
                            break;
                        }
                    }
                }
                large_table_diffs.push(LargeTableDiff {
                    path: op.path.clone(),
                    added_columns,
                    removed_columns,
                    row_delta: new_lines.len() as i64 - old_lines.len() as i64,
                    dtype_changes,
                    sidecar_formula_deltas,
                    numeric_deltas,
                    sample_diff_rows,
                });
            }
        }
    }

    ChangeSetDiffView {
        changeset_id: cs.id.clone(),
        file_count: unique_paths.len(),
        script_hits,
        external_url_hits,
        suspicious_chars,
        provenance_ops,
        blob_sources,
        large_table_diffs,
    }
}
