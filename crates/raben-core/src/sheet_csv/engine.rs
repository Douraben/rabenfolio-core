//! `AnalysisEngine` trait boundary (zero `polars::*` types leaked) and trimmed
//! Polars `0.55.2` adapter with Zero-PII redaction and query bounds (ADR-0003).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use polars_core::prelude::{AnyValue, DataFrame};
use polars_io::prelude::{CsvParseOptions, CsvReadOptions, SerReader};
use polars_lazy::prelude::IntoLazy;
use polars_sql::SQLContext;
use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RabenError};
use crate::sheet_csv::sniffer::{contains_tibetan_digits, sniff_and_decode_csv};
use crate::sheet_csv::sql_sandbox::{ScalarParam, validate_and_bind_sql};
use crate::workspace::config::PrivacyConfig;

pub const MAX_PROFILE_SAMPLE_ROWS: usize = 20;
pub const MAX_SQL_RESULT_ROWS: usize = 1_000;
pub const MAX_SQL_RESULT_BYTES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnProfile {
    pub name: String,
    pub dtype: String,
    pub null_count: u64,
    pub null_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CsvProfile {
    pub row_count: u64,
    pub col_count: usize,
    pub encoding: String,
    pub has_bom: bool,
    pub line_ending: String,
    pub delimiter: char,
    pub columns: Vec<ColumnProfile>,
    pub sample_rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SqlQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub truncated: bool,
}

/// Abstract CSV analysis engine keeping `polars::*` completely private to `raben-core`.
pub trait AnalysisEngine: Send + Sync {
    fn profile(
        &self,
        csv_path: &Path,
        locale: &str,
        sample_rows: usize,
        privacy: &PrivacyConfig,
    ) -> Result<CsvProfile, RabenError>;

    fn query_sql(
        &self,
        self_path: &Path,
        extra_tables: &BTreeMap<String, std::path::PathBuf>,
        sql: &str,
        params: &BTreeMap<String, ScalarParam>,
        limit: usize,
        timeout_ms: u64,
    ) -> Result<SqlQueryResult, RabenError>;
}

/// Trimmed Polars `0.55.2` implementation of `AnalysisEngine`.
#[derive(Debug, Default, Clone, Copy)]
pub struct PolarsAnalysisEngine;

fn wildcard_matches_ci(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn is_redacted_col(col_name: &str, patterns: &[String]) -> bool {
    patterns
        .iter()
        .any(|pat| wildcard_matches_ci(pat, col_name))
}

fn load_df_from_bytes(
    bytes: &[u8],
    locale: &str,
) -> Result<(DataFrame, crate::sheet_csv::sniffer::CsvDialect), RabenError> {
    let (decoded, dialect) = sniff_and_decode_csv(bytes, locale)?;
    let parse_opts = CsvParseOptions::default().with_separator(dialect.delimiter as u8);

    // Pre-scan columns containing Tibetan digits (U+0F20..=U+0F29) so Polars never
    // attempts to coerce them to i64 during schema inference (ADR-0012).
    let mut string_overrides = polars_core::prelude::Schema::default();
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(dialect.delimiter as u8)
        .from_reader(decoded.as_bytes());
    if let Ok(headers) = rdr.headers().cloned() {
        let mut bo_cols = vec![false; headers.len()];
        for record in rdr.records().take(1000).flatten() {
            for (idx, field) in record.iter().enumerate() {
                if idx < bo_cols.len() && !bo_cols[idx] && contains_tibetan_digits(field) {
                    bo_cols[idx] = true;
                }
            }
        }
        for (idx, is_bo) in bo_cols.into_iter().enumerate() {
            if is_bo && let Some(name) = headers.get(idx) {
                string_overrides.with_column(name.into(), polars_core::prelude::DataType::String);
            }
        }
    }

    let cursor = std::io::Cursor::new(decoded.into_bytes());
    let mut opts = CsvReadOptions::default()
        .with_has_header(true)
        .with_parse_options(parse_opts)
        .with_infer_schema_length(Some(1000));
    if !string_overrides.is_empty() {
        opts = opts.with_schema_overwrite(Some(std::sync::Arc::new(string_overrides)));
    }
    let df = opts
        .into_reader_with_file_handle(cursor)
        .finish()
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_ENCODING_DECODE_FAILED,
                format!("CSV parse failed: {e}"),
            )
        })?;
    Ok((df, dialect))
}

fn any_value_to_string(v: AnyValue<'_>) -> String {
    match v {
        AnyValue::Null => String::new(),
        AnyValue::String(s) => s.to_string(),
        AnyValue::StringOwned(s) => s.to_string(),
        AnyValue::Boolean(b) => if b { "true" } else { "false" }.to_string(),
        other => other.to_string(),
    }
}

impl AnalysisEngine for PolarsAnalysisEngine {
    fn profile(
        &self,
        csv_path: &Path,
        locale: &str,
        sample_rows: usize,
        privacy: &PrivacyConfig,
    ) -> Result<CsvProfile, RabenError> {
        let bytes = std::fs::read(csv_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read {}: {e}", csv_path.display()),
            )
        })?;
        let (df, dialect) = load_df_from_bytes(&bytes, locale)?;
        let row_count = df.height() as u64;
        let col_count = df.width();

        let mut columns = Vec::with_capacity(col_count);
        for col in df.columns() {
            let null_count = col.null_count() as u64;
            let null_rate = if row_count == 0 {
                0.0
            } else {
                null_count as f64 / row_count as f64
            };
            let has_tibetan_num = (0..df.height().min(20)).any(|r| {
                contains_tibetan_digits(&any_value_to_string(col.get(r).unwrap_or(AnyValue::Null)))
            });
            let dtype = if has_tibetan_num {
                "String".to_string()
            } else {
                format!("{:?}", col.dtype())
            };
            columns.push(ColumnProfile {
                name: col.name().to_string(),
                dtype,
                null_count,
                null_rate,
            });
        }

        let mut samples = Vec::new();
        if privacy.allow_sample_rows {
            let take = sample_rows.min(MAX_PROFILE_SAMPLE_ROWS).min(df.height());
            let redacted_flags: Vec<bool> = df
                .columns()
                .iter()
                .map(|c| is_redacted_col(c.name().as_str(), &privacy.redact_columns))
                .collect();
            for r in 0..take {
                let mut row = Vec::with_capacity(col_count);
                for (c_idx, col) in df.columns().iter().enumerate() {
                    if redacted_flags[c_idx] {
                        row.push("[REDACTED]".to_string());
                    } else {
                        row.push(any_value_to_string(col.get(r).unwrap_or(AnyValue::Null)));
                    }
                }
                samples.push(row);
            }
        }

        Ok(CsvProfile {
            row_count,
            col_count,
            encoding: dialect.encoding,
            has_bom: dialect.has_bom,
            line_ending: dialect.line_ending,
            delimiter: dialect.delimiter,
            columns,
            sample_rows: samples,
        })
    }

    fn query_sql(
        &self,
        self_path: &Path,
        extra_tables: &BTreeMap<String, std::path::PathBuf>,
        sql: &str,
        params: &BTreeMap<String, ScalarParam>,
        limit: usize,
        timeout_ms: u64,
    ) -> Result<SqlQueryResult, RabenError> {
        let self_bytes = std::fs::read(self_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read {}: {e}", self_path.display()),
            )
        })?;
        let (self_df, _) = load_df_from_bytes(&self_bytes, "auto")?;

        let mut table_rows = BTreeMap::new();
        table_rows.insert("self".to_string(), self_df.height() as u64);
        let mut loaded_extras = Vec::with_capacity(extra_tables.len());
        let mut allowed: Vec<String> = vec!["self".to_string()];

        for (alias, path) in extra_tables {
            let bytes = std::fs::read(path).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_NOT_FOUND,
                    format!("failed to read table @{alias}: {e}"),
                )
            })?;
            let (df, _) = load_df_from_bytes(&bytes, "auto")?;
            table_rows.insert(alias.to_ascii_lowercase(), df.height() as u64);
            allowed.push(alias.clone());
            loaded_extras.push((alias.clone(), df));
        }

        let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
        let bound_sql = validate_and_bind_sql(sql, &allowed_refs, &table_rows, params)?;

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut ctx = SQLContext::new();
            ctx.register("self", self_df.lazy());
            for (alias, df) in loaded_extras {
                ctx.register(&alias, df.lazy());
            }
            let res = ctx.execute(&bound_sql).and_then(|lf| lf.collect());
            let _ = tx.send(res);
        });

        let df = rx
            .recv_timeout(Duration::from_millis(timeout_ms.max(1)))
            .map_err(|_| {
                RabenError::new(
                    ErrorCode::ERR_SQL_TIMEOUT,
                    format!("SQL query exceeded timeout of {timeout_ms} ms"),
                )
            })?
            .map_err(|e| RabenError::new(ErrorCode::ERR_SQL_SYNTAX, format!("SQL error: {e}")))?;

        let columns: Vec<String> = df
            .get_column_names()
            .iter()
            .map(|n| n.to_string())
            .collect();
        let total_rows = df.height();
        let row_cap = limit.min(MAX_SQL_RESULT_ROWS);
        let mut rows = Vec::new();
        let mut bytes_used = 0usize;
        let mut truncated = total_rows > row_cap;

        for r in 0..total_rows.min(row_cap) {
            let mut row = Vec::with_capacity(columns.len());
            let mut row_bytes = 0usize;
            for col in df.columns() {
                let s = any_value_to_string(col.get(r).unwrap_or(AnyValue::Null));
                row_bytes += s.len() + 2;
                row.push(s);
            }
            if bytes_used + row_bytes > MAX_SQL_RESULT_BYTES {
                truncated = true;
                break;
            }
            bytes_used += row_bytes;
            rows.push(row);
        }

        Ok(SqlQueryResult {
            columns,
            rows,
            total_rows,
            truncated,
        })
    }
}

impl PolarsAnalysisEngine {
    /// Execute a sandboxed read-only SQL query against an in-memory dirty `SheetEditOverlay`
    /// so users can query uncommitted edits without writing to disk.
    pub fn query_sql_with_overlay(
        &self,
        overlay: &crate::sheet_csv::edit_overlay::SheetEditOverlay,
        extra_tables: &BTreeMap<String, std::path::PathBuf>,
        sql: &str,
        params: &BTreeMap<String, ScalarParam>,
        limit: usize,
        timeout_ms: u64,
    ) -> Result<SqlQueryResult, RabenError> {
        let self_bytes = overlay.materialize_csv_bytes()?;
        let (self_df, _) = load_df_from_bytes(&self_bytes, "auto")?;

        let mut table_rows = BTreeMap::new();
        table_rows.insert("self".to_string(), self_df.height() as u64);
        let mut loaded_extras = Vec::with_capacity(extra_tables.len());
        let mut allowed: Vec<String> = vec!["self".to_string()];

        for (alias, path) in extra_tables {
            let bytes = std::fs::read(path).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_NOT_FOUND,
                    format!("failed to read table @{alias}: {e}"),
                )
            })?;
            let (df, _) = load_df_from_bytes(&bytes, "auto")?;
            table_rows.insert(alias.to_ascii_lowercase(), df.height() as u64);
            allowed.push(alias.clone());
            loaded_extras.push((alias.clone(), df));
        }

        let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
        let bound_sql = validate_and_bind_sql(sql, &allowed_refs, &table_rows, params)?;

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut ctx = SQLContext::new();
            ctx.register("self", self_df.lazy());
            for (alias, df) in loaded_extras {
                ctx.register(&alias, df.lazy());
            }
            let res = ctx.execute(&bound_sql).and_then(|lf| lf.collect());
            let _ = tx.send(res);
        });

        let df = rx
            .recv_timeout(Duration::from_millis(timeout_ms.max(1)))
            .map_err(|_| {
                RabenError::new(
                    ErrorCode::ERR_SQL_TIMEOUT,
                    format!("SQL query exceeded timeout of {timeout_ms} ms"),
                )
            })?
            .map_err(|e| RabenError::new(ErrorCode::ERR_SQL_SYNTAX, format!("SQL error: {e}")))?;

        let columns: Vec<String> = df
            .get_column_names()
            .iter()
            .map(|n| n.to_string())
            .collect();
        let total_rows = df.height();
        let row_cap = limit.min(MAX_SQL_RESULT_ROWS);
        let mut rows = Vec::new();
        let mut bytes_used = 0usize;
        let mut truncated = total_rows > row_cap;

        for r in 0..total_rows.min(row_cap) {
            let mut row = Vec::with_capacity(columns.len());
            let mut row_bytes = 0usize;
            for col in df.columns() {
                let s = any_value_to_string(col.get(r).unwrap_or(AnyValue::Null));
                row_bytes += s.len() + 2;
                row.push(s);
            }
            if bytes_used + row_bytes > MAX_SQL_RESULT_BYTES {
                truncated = true;
                break;
            }
            bytes_used += row_bytes;
            rows.push(row);
        }

        Ok(SqlQueryResult {
            columns,
            rows,
            total_rows,
            truncated,
        })
    }
}
