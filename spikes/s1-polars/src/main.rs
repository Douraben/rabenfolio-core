mod eu_csv;
mod sql_sandbox;

#[cfg(feature = "use-mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use polars_core::df;
use polars_core::prelude::*;
use polars_io::prelude::*;
use polars_lazy::prelude::*;
use polars_sql::SQLContext;
use serde::Serialize;
use sql_sandbox::{
    ERR_SQL_FORBIDDEN_CONSTRUCT, SqlParam, SqlSandboxError, TableMeta, validate_and_bind_sql,
};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const VERSION: &str = "s1-polars 0.1.0";
const DEFAULT_MAX_MEMORY_MB: u64 = 1_024;

#[derive(Debug, Serialize)]
struct ColumnProfile {
    name: String,
    dtype: String,
    null_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mean: Option<f64>,
}

#[derive(Debug, Serialize)]
struct ProfileOutput {
    engine: &'static str,
    allocator: &'static str,
    rows: usize,
    cols: usize,
    elapsed_ms: f64,
    peak_rss_kib: Option<u64>,
    columns: Vec<ColumnProfile>,
}

#[derive(Debug, Serialize)]
struct SqlCompatItem {
    id: usize,
    name: &'static str,
    ok: bool,
    rows: usize,
    elapsed_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn allocator_name() -> &'static str {
    if cfg!(feature = "use-mimalloc") {
        "mimalloc"
    } else {
        "default"
    }
}

fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
}

/// Conservative pre-load RAM guardrail for eager CSV materialization (~3.5x raw file bytes).
pub fn check_eager_memory_budget(
    file_bytes: u64,
    max_memory_bytes: u64,
) -> Result<(), SqlSandboxError> {
    let estimated_bytes = file_bytes.saturating_mul(7) / 2;
    if estimated_bytes > max_memory_bytes {
        return Err(SqlSandboxError::file_too_large(
            file_bytes,
            estimated_bytes,
            max_memory_bytes,
        ));
    }
    Ok(())
}

fn mb_to_bytes(mb: u64) -> u64 {
    mb.saturating_mul(1024 * 1024)
}

fn read_csv_frame(
    path: &Path,
    europe: bool,
    max_memory_bytes: u64,
) -> Result<DataFrame, SqlSandboxError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| SqlSandboxError::syntax(format!("failed to stat {}: {e}", path.display())))?;
    check_eager_memory_budget(meta.len(), max_memory_bytes)?;

    if europe {
        let raw = std::fs::read(path).map_err(|e| {
            SqlSandboxError::syntax(format!("failed to read {}: {e}", path.display()))
        })?;
        let normalized = eu_csv::preprocess_europe_csv(&raw).map_err(SqlSandboxError::syntax)?;
        CsvReadOptions::default()
            .with_has_header(true)
            .with_parse_options(CsvParseOptions::default().with_try_parse_dates(false))
            .into_reader_with_file_handle(Cursor::new(normalized))
            .finish()
            .map_err(|e| SqlSandboxError::syntax(format!("CSV read error: {e}")))
    } else {
        CsvReadOptions::default()
            .with_has_header(true)
            .with_parse_options(CsvParseOptions::default().with_try_parse_dates(false))
            .try_into_reader_with_file_path(Some(path.to_path_buf()))
            .map_err(|e| SqlSandboxError::syntax(format!("CSV open error: {e}")))?
            .finish()
            .map_err(|e| SqlSandboxError::syntax(format!("CSV read error: {e}")))
    }
}

fn scan_csv_lazy(
    path: &Path,
    europe: bool,
    max_memory_bytes: u64,
) -> Result<(LazyFrame, u64), SqlSandboxError> {
    let df = read_csv_frame(path, europe, max_memory_bytes)?;
    let rows = df.height() as u64;
    Ok((df.lazy(), rows))
}

fn build_regions_df() -> PolarsResult<DataFrame> {
    df! {
        "region" => &["APAC", "EMEA", "AMER", "LATAM", "TIBET-CN"],
        "region_label" => &["Asia-Pacific", "Europe/ME/Africa", "Americas", "Latin America", "Tibet-CN"],
        "fx_rate" => &[1.0_f64, 1.08, 1.0, 0.92, 1.05],
    }
}

pub fn run_with_timeout<T, F>(timeout_ms: u64, f: F) -> Result<T, SqlSandboxError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = f();
        let _ = tx.send(res);
    });
    match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
        Ok(Ok(val)) => Ok(val),
        Ok(Err(msg)) => Err(SqlSandboxError::syntax(msg)),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(SqlSandboxError::timeout(timeout_ms)),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(SqlSandboxError::syntax(
            "SQL worker thread terminated unexpectedly",
        )),
    }
}

fn profile_csv(
    path: &Path,
    europe: bool,
    max_memory_bytes: u64,
) -> Result<ProfileOutput, SqlSandboxError> {
    let t0 = Instant::now();
    let mut lf = read_csv_frame(path, europe, max_memory_bytes)?.lazy();

    let schema = lf
        .collect_schema()
        .map_err(|e| SqlSandboxError::syntax(format!("schema error: {e}")))?;
    let cols = schema.len();
    let mut exprs = Vec::with_capacity(1 + cols * 4);
    exprs.push(len().alias("__rows"));

    let mut col_meta: Vec<(String, DataType, bool)> = Vec::with_capacity(cols);
    for (i, (name, dtype)) in schema.iter().enumerate() {
        let is_num = dtype.is_primitive_numeric();
        exprs.push(col(name.clone()).null_count().alias(format!("__null_{i}")));
        if is_num {
            exprs.push(
                col(name.clone())
                    .min()
                    .cast(DataType::Float64)
                    .alias(format!("__min_{i}")),
            );
            exprs.push(
                col(name.clone())
                    .max()
                    .cast(DataType::Float64)
                    .alias(format!("__max_{i}")),
            );
            exprs.push(
                col(name.clone())
                    .mean()
                    .cast(DataType::Float64)
                    .alias(format!("__mean_{i}")),
            );
        }
        col_meta.push((name.to_string(), dtype.clone(), is_num));
    }

    let stats = lf
        .select(exprs)
        .collect()
        .map_err(|e| SqlSandboxError::syntax(format!("profile collect error: {e}")))?;

    let rows = stats
        .column("__rows")
        .ok()
        .and_then(|c| c.cast(&DataType::UInt64).ok())
        .and_then(|c| c.u64().ok().and_then(|ca| ca.get(0)))
        .unwrap_or(0) as usize;

    let get_f64 = |alias: &str| -> Option<f64> { stats.column(alias).ok()?.f64().ok()?.get(0) };

    let mut columns = Vec::with_capacity(cols);
    for (i, (name, dtype, is_num)) in col_meta.into_iter().enumerate() {
        let null_count = stats
            .column(&format!("__null_{i}"))
            .ok()
            .and_then(|c| c.cast(&DataType::UInt64).ok())
            .and_then(|c| c.u64().ok().and_then(|ca| ca.get(0)))
            .unwrap_or(0) as usize;
        let (min, max, mean) = if is_num {
            (
                get_f64(&format!("__min_{i}")),
                get_f64(&format!("__max_{i}")),
                get_f64(&format!("__mean_{i}")),
            )
        } else {
            (None, None, None)
        };
        columns.push(ColumnProfile {
            name,
            dtype: format!("{dtype:?}"),
            null_count,
            min,
            max,
            mean,
        });
    }

    Ok(ProfileOutput {
        engine: "polars",
        allocator: allocator_name(),
        rows,
        cols,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        peak_rss_kib: peak_rss_kib(),
        columns,
    })
}

fn parse_param_arg(spec: &str) -> Result<(String, SqlParam), String> {
    let (key, rhs) = spec
        .split_once('=')
        .ok_or_else(|| format!("invalid --param '{spec}', expected key=type:val"))?;
    let (ty, val) = rhs.split_once(':').unwrap_or(("str", rhs));
    let param = match ty {
        "str" | "string" => SqlParam::String(val.to_owned()),
        "int" => SqlParam::Int(val.parse().map_err(|e| format!("bad int param: {e}"))?),
        "float" => SqlParam::Float(val.parse().map_err(|e| format!("bad float param: {e}"))?),
        "bool" => SqlParam::Bool(val.parse().map_err(|e| format!("bad bool param: {e}"))?),
        "date" => SqlParam::Date(val.to_owned()),
        "null" => SqlParam::Null,
        other => return Err(format!("unknown param type '{other}'")),
    };
    Ok((key.to_owned(), param))
}

fn run_sql_query(
    path: &Path,
    extra_tables: &[(String, String)],
    sql: &str,
    params: &HashMap<String, SqlParam>,
    timeout_ms: u64,
    europe: bool,
    max_memory_bytes: u64,
) -> Result<(DataFrame, f64), SqlSandboxError> {
    let (self_lf, self_rows) = scan_csv_lazy(path, europe, max_memory_bytes)?;
    let mut table_meta = HashMap::new();
    table_meta.insert(
        "self".to_owned(),
        TableMeta {
            row_count: Some(self_rows),
        },
    );
    let mut table_lfs = vec![("self".to_owned(), self_lf)];

    for (alias, tpath) in extra_tables {
        let (lf, rows) = scan_csv_lazy(Path::new(tpath), europe, max_memory_bytes)?;
        table_meta.insert(
            alias.clone(),
            TableMeta {
                row_count: Some(rows),
            },
        );
        table_lfs.push((alias.clone(), lf));
    }

    let bound_sql = validate_and_bind_sql(sql, &table_meta, params)?;
    let t0 = Instant::now();
    let df = run_with_timeout(timeout_ms, move || {
        let mut ctx = SQLContext::new();
        for (alias, lf) in table_lfs {
            ctx.register(&alias, lf);
        }
        let lf = ctx.execute(&bound_sql).map_err(|e| format!("{e}"))?;
        lf.collect().map_err(|e| format!("{e}"))
    })?;
    Ok((df, t0.elapsed().as_secs_f64() * 1000.0))
}

fn sql_compat_queries() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "select_where_param_limit",
            "SELECT order_id, region, revenue FROM self WHERE region = $region LIMIT 5",
        ),
        (
            "group_by_agg_order",
            "SELECT region, COUNT(*) AS cnt, SUM(revenue) AS total_rev, AVG(margin) AS avg_margin, MIN(qty) AS min_qty, MAX(unit_price) AS max_price FROM self GROUP BY region ORDER BY total_rev DESC",
        ),
        (
            "group_by_having",
            "SELECT region, channel, SUM(revenue) AS total_rev FROM self GROUP BY region, channel HAVING SUM(revenue) > 1000000 ORDER BY total_rev DESC",
        ),
        (
            "select_distinct_limit",
            "SELECT DISTINCT region, country FROM self ORDER BY region, country LIMIT 10",
        ),
        (
            "case_when_bucket",
            "SELECT CASE WHEN revenue >= 5000 THEN 'high' WHEN revenue >= 1000 THEN 'mid' ELSE 'low' END AS bucket, COUNT(*) AS cnt FROM self GROUP BY bucket ORDER BY cnt DESC",
        ),
        (
            "coalesce_agg",
            "SELECT region, AVG(COALESCE(discount_rate, 0.0)) AS avg_disc FROM self GROUP BY region ORDER BY region",
        ),
        (
            "cast_arith_round_abs",
            "SELECT ROUND(SUM(CAST(qty AS DOUBLE) * unit_price), 2) AS gross_sum, ROUND(AVG(ABS(revenue - cost)), 2) AS avg_abs_profit FROM self",
        ),
        (
            "string_funcs_like",
            "SELECT UPPER(region) AS r_up, LOWER(channel) AS ch_lo, COUNT(*) AS cnt FROM self WHERE sku LIKE 'RF-P%' AND LENGTH(sku) = 10 GROUP BY r_up, ch_lo LIMIT 10",
        ),
        (
            "in_list_and_is_null",
            "SELECT region, COUNT(*) AS null_dates FROM self WHERE region IN ('APAC', 'TIBET-CN') AND order_date IS NULL GROUP BY region ORDER BY region",
        ),
        (
            "inner_join_regions",
            "SELECT r.region_label, SUM(self.revenue * r.fx_rate) AS fx_rev FROM self INNER JOIN regions r ON self.region = r.region GROUP BY r.region_label ORDER BY fx_rev DESC",
        ),
        (
            "left_join_regions",
            "SELECT r.region, COUNT(*) AS cnt FROM self LEFT JOIN regions r ON self.region = r.region GROUP BY r.region ORDER BY r.region",
        ),
        (
            "single_cte",
            "WITH regional AS (SELECT region, SUM(revenue) AS rev FROM self GROUP BY region) SELECT region, rev FROM regional ORDER BY rev DESC",
        ),
        (
            "multi_cte",
            "WITH base AS (SELECT region, channel, SUM(revenue) AS rev FROM self GROUP BY region, channel), ranked AS (SELECT region, channel, rev FROM base WHERE rev > 5000000) SELECT region, COUNT(*) AS ch_cnt FROM ranked GROUP BY region ORDER BY region",
        ),
        (
            "union_all",
            "SELECT 'APAC' AS grp, COUNT(*) AS cnt FROM self WHERE region = 'APAC' UNION ALL SELECT 'EMEA' AS grp, COUNT(*) AS cnt FROM self WHERE region = 'EMEA'",
        ),
        (
            "window_row_number",
            "WITH rc AS (SELECT region, channel, SUM(revenue) AS rev FROM self GROUP BY region, channel) SELECT region, channel, rev, ROW_NUMBER() OVER (PARTITION BY region ORDER BY rev DESC) AS rn FROM rc ORDER BY region, rn",
        ),
        (
            "window_rank",
            "WITH rc AS (SELECT region, SUM(revenue) AS rev FROM self GROUP BY region) SELECT region, rev, RANK() OVER (ORDER BY rev DESC) AS rnk FROM rc ORDER BY rnk",
        ),
        (
            "window_sum_partition",
            "WITH rc AS (SELECT region, channel, SUM(revenue) AS rev FROM self GROUP BY region, channel) SELECT region, channel, rev, SUM(rev) OVER (PARTITION BY region) AS reg_total FROM rc ORDER BY region, channel",
        ),
        (
            "window_avg_global",
            "WITH rc AS (SELECT region, SUM(revenue) AS rev FROM self GROUP BY region) SELECT region, rev, AVG(rev) OVER () AS global_avg FROM rc ORDER BY region",
        ),
        (
            "subquery_in",
            "SELECT COUNT(*) AS cnt FROM self WHERE region IN (SELECT region FROM regions WHERE fx_rate >= 1.0)",
        ),
        (
            "guarded_small_cross_join",
            "SELECT COUNT(*) AS pairs FROM regions a CROSS JOIN regions b",
        ),
    ]
}

fn security_negative_cases() -> Vec<(&'static str, &'static str, HashMap<String, SqlParam>)> {
    let mut inj = HashMap::new();
    inj.insert(
        "region".to_owned(),
        SqlParam::String("' OR '1'='1".to_owned()),
    );
    vec![
        (
            "read_csv_escape",
            "SELECT * FROM read_csv('/etc/passwd')",
            HashMap::new(),
        ),
        (
            "read_parquet_escape",
            "SELECT * FROM read_parquet('/etc/passwd')",
            HashMap::new(),
        ),
        (
            "scalar_read_csv",
            "SELECT read_csv('/etc/passwd') FROM self LIMIT 1",
            HashMap::new(),
        ),
        (
            "quoted_read_csv",
            "SELECT \"read_csv\"('/etc/passwd') FROM self LIMIT 1",
            HashMap::new(),
        ),
        (
            "qualified_read_csv",
            "SELECT main.read_csv('/etc/passwd') FROM self LIMIT 1",
            HashMap::new(),
        ),
        ("copy_to", "COPY self TO '/tmp/leak.csv'", HashMap::new()),
        ("drop_table", "DROP TABLE self", HashMap::new()),
        ("create_table", "CREATE TABLE evil (a INT)", HashMap::new()),
        ("insert_stmt", "INSERT INTO self VALUES (1)", HashMap::new()),
        ("delete_stmt", "DELETE FROM self", HashMap::new()),
        ("pragma_stmt", "PRAGMA table_info('self')", HashMap::new()),
        (
            "multi_stmt",
            "SELECT 1 FROM self LIMIT 1; DROP TABLE self",
            HashMap::new(),
        ),
        (
            "unregistered_table",
            "SELECT * FROM secret_table",
            HashMap::new(),
        ),
        (
            "large_cross_join",
            "SELECT * FROM self CROSS JOIN regions",
            HashMap::new(),
        ),
        (
            "nested_cross_join",
            "SELECT * FROM (self CROSS JOIN regions)",
            HashMap::new(),
        ),
        (
            "implicit_comma_cross",
            "SELECT * FROM self, regions",
            HashMap::new(),
        ),
        ("param_table_name", "SELECT * FROM $region", inj),
    ]
}

fn run_sql_compat(sales_path: &Path, europe_path: &Path) -> Result<(), String> {
    let max_mem = mb_to_bytes(DEFAULT_MAX_MEMORY_MB);
    let sales_df = read_csv_frame(sales_path, false, max_mem).map_err(|e| format!("{e}"))?;
    let sales_rows = sales_df.height() as u64;
    let regions_df = build_regions_df().map_err(|e| format!("{e}"))?;
    let regions_rows = regions_df.height() as u64;

    let mut meta = HashMap::new();
    meta.insert(
        "self".to_owned(),
        TableMeta {
            row_count: Some(sales_rows),
        },
    );
    meta.insert(
        "regions".to_owned(),
        TableMeta {
            row_count: Some(regions_rows),
        },
    );

    let mut params = HashMap::new();
    params.insert("region".to_owned(), SqlParam::String("APAC".to_owned()));

    let mut results = Vec::new();
    for (idx, (name, sql)) in sql_compat_queries().into_iter().enumerate() {
        let t0 = Instant::now();
        let outcome = (|| -> Result<usize, String> {
            let bound = validate_and_bind_sql(sql, &meta, &params).map_err(|e| e.to_string())?;
            let mut ctx = SQLContext::new();
            ctx.register("self", sales_df.clone().lazy());
            ctx.register("regions", regions_df.clone().lazy());
            let lf = ctx.execute(&bound).map_err(|e| format!("{e}"))?;
            let out = lf.collect().map_err(|e| format!("{e}"))?;
            Ok(out.height())
        })();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        match outcome {
            Ok(rows) => results.push(SqlCompatItem {
                id: idx + 1,
                name,
                ok: true,
                rows,
                elapsed_ms: ms,
                error: None,
            }),
            Err(err) => results.push(SqlCompatItem {
                id: idx + 1,
                name,
                ok: false,
                rows: 0,
                elapsed_ms: ms,
                error: Some(err),
            }),
        }
    }

    let passed = results.iter().filter(|r| r.ok).count();
    let total = results.len();

    // Security negative cases
    let mut blocked = 0usize;
    let sec_cases = security_negative_cases();
    let sec_total = sec_cases.len();
    let mut sec_details = Vec::with_capacity(sec_total);
    for (name, sql, p) in &sec_cases {
        match validate_and_bind_sql(sql, &meta, p) {
            Err(err)
                if err.code == ERR_SQL_FORBIDDEN_CONSTRUCT
                    || (*name == "param_table_name" && err.code == sql_sandbox::ERR_SQL_SYNTAX) =>
            {
                blocked += 1;
                sec_details.push(serde_json::json!({
                    "name": name,
                    "blocked": true,
                    "code": err.code,
                    "node": err.node,
                }));
            }
            other => {
                return Err(format!("security case '{name}' failed to block: {other:?}"));
            }
        }
    }

    // EU CSV ingestion check + dual-layer hashing (Contract 01 §2.5)
    let eu_raw_bytes = std::fs::read(europe_path).map_err(|e| format!("EU read failed: {e}"))?;
    let eu_raw_sha = eu_csv::raw_sha256(&eu_raw_bytes);
    let eu_text = std::str::from_utf8(&eu_raw_bytes).map_err(|e| format!("EU utf8 failed: {e}"))?;
    let eu_lf_sha12 = eu_csv::logical_lf_sha256(eu_text)[..12].to_owned();
    let eu_df =
        read_csv_frame(europe_path, true, max_mem).map_err(|e| format!("EU CSV failed: {e}"))?;
    let eu_amt_dtype = eu_df
        .column("amount_eur")
        .map_err(|e| format!("{e}"))?
        .dtype()
        .clone();
    let eu_date_val = eu_df
        .column("invoice_date")
        .map_err(|e| format!("{e}"))?
        .get(0)
        .map_err(|e| format!("{e}"))?;

    let summary = serde_json::json!({
        "engine": "polars",
        "allocator": allocator_name(),
        "sql_compat_passed": passed,
        "sql_compat_total": total,
        "sql_compat_pct": (passed as f64 / total as f64) * 100.0,
        "security_blocked": blocked,
        "security_total": sec_total,
        "security_details": sec_details,
        "eu_csv_rows": eu_df.height(),
        "eu_amount_dtype": format!("{eu_amt_dtype:?}"),
        "eu_first_invoice_date": format!("{eu_date_val}"),
        "eu_raw_sha256": eu_raw_sha,
        "eu_logical_lf_sha12": eu_lf_sha12,
        "queries": results,
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
    Ok(())
}

fn print_err_json_and_exit(e: &SqlSandboxError) -> ! {
    let out = serde_json::json!({
        "ok": false,
        "code": e.code,
        "node": e.node,
        "message": e.message,
    });
    eprintln!("{}", serde_json::to_string_pretty(&out).unwrap());
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args[1] == "--version" || args[1] == "-V" {
        println!("{VERSION} (allocator={})", allocator_name());
        return;
    }

    match args[1].as_str() {
        "profile" => {
            if args.len() < 3 {
                eprintln!(
                    "usage: s1-polars profile <csv_path> [--europe] [--max-memory-mb 1024] [--json]"
                );
                std::process::exit(2);
            }
            let path = Path::new(&args[2]);
            let mut europe = false;
            let mut json_out = false;
            let mut max_memory_mb = DEFAULT_MAX_MEMORY_MB;
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "--europe" => {
                        europe = true;
                        i += 1;
                    }
                    "--json" => {
                        json_out = true;
                        i += 1;
                    }
                    "--max-memory-mb" => {
                        max_memory_mb = args
                            .get(i + 1)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or_else(|| {
                                eprintln!("ERROR: invalid --max-memory-mb value");
                                std::process::exit(2);
                            });
                        i += 2;
                    }
                    other => {
                        eprintln!("unknown flag: {other}");
                        std::process::exit(2);
                    }
                }
            }
            match profile_csv(path, europe, mb_to_bytes(max_memory_mb)) {
                Ok(prof) => {
                    if json_out {
                        println!("{}", serde_json::to_string_pretty(&prof).unwrap());
                    } else {
                        println!(
                            "engine={} allocator={} rows={} cols={} elapsed_ms={:.2} peak_rss_kib={:?}",
                            prof.engine,
                            prof.allocator,
                            prof.rows,
                            prof.cols,
                            prof.elapsed_ms,
                            prof.peak_rss_kib
                        );
                    }
                }
                Err(e) => {
                    if json_out {
                        print_err_json_and_exit(&e);
                    } else {
                        eprintln!("ERROR: {e}");
                        std::process::exit(1);
                    }
                }
            }
        }
        "query" => {
            if args.len() < 3 {
                eprintln!(
                    "usage: s1-polars query <csv_path> --sql <SQL> [--table alias=path]... [--param k=t:v]... [--timeout-ms 5000] [--max-memory-mb 1024] [--europe]"
                );
                std::process::exit(2);
            }
            let path = Path::new(&args[2]);
            let mut sql = String::new();
            let mut tables = Vec::new();
            let mut params = HashMap::new();
            let mut timeout_ms = 5_000u64;
            let mut max_memory_mb = DEFAULT_MAX_MEMORY_MB;
            let mut europe = false;
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "--sql" => {
                        sql = args.get(i + 1).cloned().unwrap_or_default();
                        i += 2;
                    }
                    "--table" => {
                        let spec = args.get(i + 1).cloned().unwrap_or_default();
                        if let Some((a, p)) = spec.split_once('=') {
                            tables.push((a.to_owned(), p.to_owned()));
                        }
                        i += 2;
                    }
                    "--param" => {
                        let spec = args.get(i + 1).cloned().unwrap_or_default();
                        match parse_param_arg(&spec) {
                            Ok((k, v)) => {
                                params.insert(k, v);
                            }
                            Err(e) => {
                                eprintln!("ERROR: {e}");
                                std::process::exit(2);
                            }
                        }
                        i += 2;
                    }
                    "--timeout-ms" => {
                        timeout_ms = args
                            .get(i + 1)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(5_000);
                        i += 2;
                    }
                    "--max-memory-mb" => {
                        max_memory_mb = args
                            .get(i + 1)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or_else(|| {
                                eprintln!("ERROR: invalid --max-memory-mb value");
                                std::process::exit(2);
                            });
                        i += 2;
                    }
                    "--europe" => {
                        europe = true;
                        i += 1;
                    }
                    "--json" => {
                        i += 1;
                    }
                    other => {
                        eprintln!("unknown flag: {other}");
                        std::process::exit(2);
                    }
                }
            }
            match run_sql_query(
                path,
                &tables,
                &sql,
                &params,
                timeout_ms,
                europe,
                mb_to_bytes(max_memory_mb),
            ) {
                Ok((df, ms)) => {
                    let out = serde_json::json!({
                        "ok": true,
                        "engine": "polars",
                        "allocator": allocator_name(),
                        "rows": df.height(),
                        "cols": df.width(),
                        "elapsed_ms": ms,
                        "peak_rss_kib": peak_rss_kib(),
                    });
                    println!("{}", serde_json::to_string_pretty(&out).unwrap());
                }
                Err(e) => print_err_json_and_exit(&e),
            }
        }
        "sql-compat" => {
            if args.len() < 4 {
                eprintln!("usage: s1-polars sql-compat <sales_1m.csv> <europe_semicolon_crlf.csv>");
                std::process::exit(2);
            }
            if let Err(e) = run_sql_compat(Path::new(&args[2]), Path::new(&args[3])) {
                eprintln!("ERROR: {e}");
                std::process::exit(1);
            }
        }
        other => {
            eprintln!("unknown command: {other}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_tables(self_rows: u64, other_rows: u64) -> HashMap<String, TableMeta> {
        let mut m = HashMap::new();
        m.insert(
            "self".to_owned(),
            TableMeta {
                row_count: Some(self_rows),
            },
        );
        m.insert(
            "other".to_owned(),
            TableMeta {
                row_count: Some(other_rows),
            },
        );
        m
    }

    #[test]
    fn blocks_table_functions_ddl_dml_and_multi_statements() {
        let tables = test_tables(100, 10);
        let cases = [
            "SELECT * FROM read_csv('/etc/passwd')",
            "SELECT * FROM read_parquet('/tmp/secret.parquet')",
            "SELECT read_csv('/etc/passwd') FROM self",
            "SELECT \"read_csv\"('/etc/passwd') FROM self",
            "SELECT main.read_csv('/etc/passwd') FROM self",
            "SELECT main.\"READ_CSV\"('/etc/passwd') FROM self",
            "COPY self TO '/tmp/out.csv'",
            "DROP TABLE self",
            "CREATE TABLE t (id INT)",
            "INSERT INTO self VALUES (1)",
            "UPDATE self SET a = 1",
            "DELETE FROM self",
            "PRAGMA table_info('self')",
            "SELECT * FROM self; DROP TABLE self",
            "SELECT * FROM unregistered_table",
            "SELECT * INTO other FROM self",
        ];
        for sql in cases {
            let err = validate_and_bind_sql(sql, &tables, &HashMap::new())
                .expect_err(&format!("expected rejection for: {sql}"));
            assert_eq!(
                err.code, ERR_SQL_FORBIDDEN_CONSTRUCT,
                "sql={sql}, err={err}"
            );
        }
    }

    #[test]
    fn enforces_exact_cross_join_product_boundary() {
        let empty = HashMap::new();
        // Rejected: 1_000_000 * 5 > 1_000_000
        let err1 = validate_and_bind_sql(
            "SELECT * FROM self CROSS JOIN other",
            &test_tables(1_000_000, 5),
            &empty,
        )
        .unwrap_err();
        assert_eq!(err1.code, ERR_SQL_FORBIDDEN_CONSTRUCT);

        // Rejected: 1_001 * 1_000 > 1_000_000
        let err2 = validate_and_bind_sql(
            "SELECT * FROM self CROSS JOIN other",
            &test_tables(1_001, 1_000),
            &empty,
        )
        .unwrap_err();
        assert_eq!(err2.code, ERR_SQL_FORBIDDEN_CONSTRUCT);

        // Allowed: exact boundary 1_000 * 1_000 == 1_000_000
        assert!(
            validate_and_bind_sql(
                "SELECT * FROM self CROSS JOIN other",
                &test_tables(1_000, 1_000),
                &empty,
            )
            .is_ok()
        );

        // Allowed: implicit comma join 500 * 500 <= 1_000_000
        assert!(
            validate_and_bind_sql("SELECT * FROM self, other", &test_tables(500, 500), &empty,)
                .is_ok()
        );

        // Rejected: implicit comma join 1_000_000 * 5 > 1_000_000
        let err3 = validate_and_bind_sql(
            "SELECT * FROM self, other",
            &test_tables(1_000_000, 5),
            &empty,
        )
        .unwrap_err();
        assert_eq!(err3.code, ERR_SQL_FORBIDDEN_CONSTRUCT);

        // Rejected: parenthesized NestedJoin CROSS JOIN 1_000_000 * 5 > 1_000_000
        let err4 = validate_and_bind_sql(
            "SELECT * FROM (self CROSS JOIN other)",
            &test_tables(1_000_000, 5),
            &empty,
        )
        .unwrap_err();
        assert_eq!(err4.code, ERR_SQL_FORBIDDEN_CONSTRUCT);

        // Allowed: parenthesized NestedJoin CROSS JOIN 500 * 500 <= 1_000_000
        assert!(
            validate_and_bind_sql(
                "SELECT * FROM (self CROSS JOIN other)",
                &test_tables(500, 500),
                &empty,
            )
            .is_ok()
        );

        // Rejected: NestedJoin inside INNER JOIN RHS 1_000_000 * 5 > 1_000_000
        let err5 = validate_and_bind_sql(
            "SELECT * FROM self INNER JOIN (self CROSS JOIN other) ON self.region = other.region",
            &test_tables(1_000_000, 5),
            &empty,
        )
        .unwrap_err();
        assert_eq!(err5.code, ERR_SQL_FORBIDDEN_CONSTRUCT);

        // Allowed: INNER JOIN with ON on 1_000_000 * 5
        assert!(
            validate_and_bind_sql(
                "SELECT * FROM self INNER JOIN other ON self.region = other.region",
                &test_tables(1_000_000, 5),
                &empty,
            )
            .is_ok()
        );
    }

    #[test]
    fn binds_typed_scalar_params_and_blocks_sql_injection() {
        let tables = test_tables(10, 5);
        let mut params = HashMap::new();
        params.insert(
            "region".to_owned(),
            SqlParam::String("' OR '1'='1".to_owned()),
        );
        let bound = validate_and_bind_sql(
            "SELECT region FROM self WHERE region = $region",
            &tables,
            &params,
        )
        .unwrap();
        // sqlparser escapes embedded single quotes by doubling them inside a single string literal.
        assert!(
            bound.contains("''' OR ''1''=''1'"),
            "unexpected bound SQL: {bound}"
        );

        // Execute against real Polars DataFrame and confirm 0 rows matched (injection neutralized).
        let df = df! {
            "region" => &["APAC", "EMEA", "AMER"],
        }
        .unwrap();
        let mut ctx = SQLContext::new();
        ctx.register("self", df.lazy());
        let out = ctx.execute(&bound).unwrap().collect().unwrap();
        assert_eq!(out.height(), 0);

        // Reject invalid date injection payload.
        let mut bad_date = HashMap::new();
        bad_date.insert(
            "d".to_owned(),
            SqlParam::Date("2026-12-25'; DROP TABLE self; --".to_owned()),
        );
        assert!(
            validate_and_bind_sql(
                "SELECT * FROM self WHERE order_date = $d",
                &tables,
                &bad_date,
            )
            .is_err()
        );

        // Reject placeholder as table name (rejected at parser or AST layer).
        let table_param_err =
            validate_and_bind_sql("SELECT * FROM $region", &tables, &params).unwrap_err();
        assert!(
            table_param_err.code == ERR_SQL_FORBIDDEN_CONSTRUCT
                || table_param_err.code == sql_sandbox::ERR_SQL_SYNTAX,
            "unexpected error: {table_param_err}"
        );
    }

    #[test]
    fn enforces_sql_timeout_error_code() {
        let err = run_with_timeout(50, || {
            std::thread::sleep(Duration::from_millis(200));
            Ok(42usize)
        })
        .unwrap_err();
        assert_eq!(err.code, sql_sandbox::ERR_SQL_TIMEOUT);
    }

    #[test]
    fn enforces_eager_memory_budget_guardrail() {
        assert!(check_eager_memory_budget(100, 350).is_ok());
        let err = check_eager_memory_budget(101, 350).unwrap_err();
        assert_eq!(err.code, sql_sandbox::ERR_FILE_TOO_LARGE);

        let fixture_path = Path::new("../fixtures/europe_semicolon_crlf.csv");
        let err2 = read_csv_frame(fixture_path, true, 1024).unwrap_err();
        assert_eq!(err2.code, sql_sandbox::ERR_FILE_TOO_LARGE);
    }

    #[test]
    fn normalizes_eu_thousands_without_corrupting_dates_versions_or_ips() {
        // Positive cases
        assert_eq!(eu_csv::normalize_cell("1.234,56"), "1234.56");
        assert_eq!(eu_csv::normalize_cell("-12.345.678,9"), "-12345678.9");
        assert_eq!(eu_csv::normalize_cell("+987.654,321"), "+987654.321");
        assert_eq!(eu_csv::normalize_cell("1.000"), "1000");
        assert_eq!(eu_csv::normalize_cell("1234,56"), "1234.56");
        assert_eq!(eu_csv::normalize_cell("-0,75"), "-0.75");

        // Negative cases (Review Focus #1) — must remain strictly untouched
        for untouched in [
            "25.12.2026",
            "1.2.3",
            "10.0.0.1",
            "12.34,56",
            "1234.567,89",
            "1.234.56",
            "42.19.5",
            "0.00.1",
            "45.67.8",
        ] {
            assert_eq!(eu_csv::normalize_cell(untouched), untouched);
        }
    }

    #[test]
    fn does_not_corrupt_comma_csv_decimals_when_europe_flag_set() {
        let comma_csv = b"id,val\n1,1.000\n2,2.500\n";
        let out = eu_csv::preprocess_europe_csv(comma_csv).expect("preprocess comma CSV");
        let text = std::str::from_utf8(&out).unwrap();
        assert_eq!(text, "id,val\n1,1.000\n2,2.500\n");
    }

    #[test]
    fn ingests_europe_semicolon_crlf_fixture_and_checks_dual_hash() {
        let fixture_path = Path::new("../fixtures/europe_semicolon_crlf.csv");
        let raw_crlf = std::fs::read(fixture_path).expect("europe fixture exists");
        let text_crlf = std::str::from_utf8(&raw_crlf).unwrap();
        let text_lf = text_crlf.replace("\r\n", "\n");

        // Dual-layer hashing invariant (Contract 01 §2.5):
        // raw byte hashes differ on CRLF vs LF, while logical LF hashes match identically.
        assert_ne!(
            eu_csv::raw_sha256(&raw_crlf),
            eu_csv::raw_sha256(text_lf.as_bytes())
        );
        assert_eq!(
            eu_csv::logical_lf_sha256(text_crlf),
            eu_csv::logical_lf_sha256(&text_lf)
        );

        let df = read_csv_frame(fixture_path, true, mb_to_bytes(DEFAULT_MAX_MEMORY_MB))
            .expect("parse EU CSV");
        assert_eq!(df.height(), 28);
        assert_eq!(df.width(), 11);
        assert_eq!(df.column("amount_eur").unwrap().dtype(), &DataType::Float64);
        assert_eq!(df.column("tax_eur").unwrap().dtype(), &DataType::Float64);
        assert_eq!(df.column("rate_pct").unwrap().dtype(), &DataType::Float64);
        assert_eq!(
            df.column("invoice_date").unwrap().dtype(),
            &DataType::String
        );
        assert_eq!(df.column("app_version").unwrap().dtype(), &DataType::String);
        assert_eq!(df.column("server_ip").unwrap().dtype(), &DataType::String);
        assert_eq!(df.column("raw_code").unwrap().dtype(), &DataType::String);

        let amt0 = df
            .column("amount_eur")
            .unwrap()
            .f64()
            .unwrap()
            .get(0)
            .unwrap();
        let amt1 = df
            .column("amount_eur")
            .unwrap()
            .f64()
            .unwrap()
            .get(1)
            .unwrap();
        assert!((amt0 - 1234.56).abs() < 1e-9);
        assert!((amt1 - (-12_345_678.9)).abs() < 1e-6);
        assert_eq!(
            df.column("invoice_date").unwrap().str().unwrap().get(0),
            Some("25.12.2026")
        );
        assert_eq!(
            df.column("app_version").unwrap().str().unwrap().get(0),
            Some("1.2.3")
        );
        assert_eq!(
            df.column("server_ip").unwrap().str().unwrap().get(0),
            Some("10.0.0.1")
        );
    }
}
