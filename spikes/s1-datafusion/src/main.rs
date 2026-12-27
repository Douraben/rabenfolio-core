#[cfg(feature = "use-mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use datafusion::arrow::array::{Array, Float64Array, RecordBatch, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::datasource::MemTable;
use datafusion::prelude::*;
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

const VERSION: &str = "s1-datafusion 0.1.0";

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

fn register_regions(ctx: &SessionContext) -> datafusion::error::Result<()> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("region", DataType::Utf8, false),
        Field::new("region_label", DataType::Utf8, false),
        Field::new("fx_rate", DataType::Float64, false),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(vec![
                "APAC", "EMEA", "AMER", "LATAM", "TIBET-CN",
            ])),
            Arc::new(StringArray::from(vec![
                "Asia-Pacific",
                "Europe/ME/Africa",
                "Americas",
                "Latin America",
                "Tibet-CN",
            ])),
            Arc::new(Float64Array::from(vec![1.0, 1.08, 1.0, 0.92, 1.05])),
        ],
    )?;
    let table = MemTable::try_new(schema, vec![vec![batch]])?;
    ctx.register_table("regions", Arc::new(table))?;
    Ok(())
}

async fn profile_csv(path: &str) -> datafusion::error::Result<ProfileOutput> {
    let t0 = Instant::now();
    let ctx = SessionContext::new();
    ctx.register_csv("self", path, CsvReadOptions::new().has_header(true))
        .await?;
    let df_tbl = ctx.table("self").await?;
    let schema = df_tbl.schema().clone();
    let cols = schema.fields().len();

    let mut select_parts = vec!["COUNT(*) AS __rows".to_owned()];
    let mut is_num_flags = Vec::with_capacity(cols);
    for (i, field) in schema.fields().iter().enumerate() {
        let escaped = field.name().replace('"', "\"\"");
        let qcol = format!("\"{escaped}\"");
        select_parts.push(format!("COUNT(*) - COUNT({qcol}) AS __null_{i}"));
        let is_num = matches!(
            field.data_type(),
            DataType::Int8
                | DataType::Int16
                | DataType::Int32
                | DataType::Int64
                | DataType::UInt8
                | DataType::UInt16
                | DataType::UInt32
                | DataType::UInt64
                | DataType::Float32
                | DataType::Float64
        );
        is_num_flags.push(is_num);
        if is_num {
            select_parts.push(format!("MIN(CAST({qcol} AS DOUBLE)) AS __min_{i}"));
            select_parts.push(format!("MAX(CAST({qcol} AS DOUBLE)) AS __max_{i}"));
            select_parts.push(format!("AVG(CAST({qcol} AS DOUBLE)) AS __mean_{i}"));
        }
    }

    let sql = format!("SELECT {} FROM self", select_parts.join(", "));
    let batches = ctx.sql(&sql).await?.collect().await?;
    let batch = batches.first().ok_or_else(|| {
        datafusion::error::DataFusionError::Execution("empty profile batch".into())
    })?;

    let rows = batch
        .column_by_name("__rows")
        .and_then(|c| {
            c.as_any()
                .downcast_ref::<datafusion::arrow::array::Int64Array>()
        })
        .map(|a| a.value(0) as usize)
        .unwrap_or(0);

    let get_opt_f64 = |col_name: &str| -> Option<f64> {
        let arr = batch.column_by_name(col_name)?;
        let fa = arr.as_any().downcast_ref::<Float64Array>()?;
        if fa.is_null(0) {
            None
        } else {
            Some(fa.value(0))
        }
    };

    let mut columns = Vec::with_capacity(cols);
    for (i, field) in schema.fields().iter().enumerate() {
        let null_count = batch
            .column_by_name(&format!("__null_{i}"))
            .and_then(|c| {
                c.as_any()
                    .downcast_ref::<datafusion::arrow::array::Int64Array>()
            })
            .map(|a| a.value(0) as usize)
            .unwrap_or(0);
        let (min, max, mean) = if is_num_flags[i] {
            (
                get_opt_f64(&format!("__min_{i}")),
                get_opt_f64(&format!("__max_{i}")),
                get_opt_f64(&format!("__mean_{i}")),
            )
        } else {
            (None, None, None)
        };
        columns.push(ColumnProfile {
            name: field.name().clone(),
            dtype: format!("{:?}", field.data_type()),
            null_count,
            min,
            max,
            mean,
        });
    }

    Ok(ProfileOutput {
        engine: "datafusion",
        allocator: allocator_name(),
        rows,
        cols,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        peak_rss_kib: peak_rss_kib(),
        columns,
    })
}

fn sql_compat_queries() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "select_where_param_limit",
            "SELECT order_id, region, revenue FROM self WHERE region = 'APAC' LIMIT 5",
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

async fn run_sql_compat(sales_path: &str) -> datafusion::error::Result<()> {
    let ctx = SessionContext::new();
    ctx.register_csv("self", sales_path, CsvReadOptions::new().has_header(true))
        .await?;
    register_regions(&ctx)?;
    // Cache `self` in memory so apples-to-apples SQL compat mirrors s1-polars.
    let df_self = ctx.table("self").await?;
    let cached = df_self.cache().await?;
    ctx.deregister_table("self")?;
    ctx.register_table("self", cached.into_view())?;

    let mut results = Vec::new();
    for (idx, (name, sql)) in sql_compat_queries().into_iter().enumerate() {
        let t0 = Instant::now();
        let outcome = async {
            let df = ctx.sql(sql).await?;
            let batches = df.collect().await?;
            let rows: usize = batches.iter().map(|b| b.num_rows()).sum();
            Ok::<usize, datafusion::error::DataFusionError>(rows)
        }
        .await;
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
                error: Some(err.to_string()),
            }),
        }
    }

    let passed = results.iter().filter(|r| r.ok).count();
    let total = results.len();
    let summary = serde_json::json!({
        "engine": "datafusion",
        "allocator": allocator_name(),
        "sql_compat_passed": passed,
        "sql_compat_total": total,
        "sql_compat_pct": (passed as f64 / total as f64) * 100.0,
        "queries": results,
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args[1] == "--version" || args[1] == "-V" {
        println!("{VERSION} (allocator={})", allocator_name());
        return;
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    match args[1].as_str() {
        "profile" => {
            if args.len() < 3 {
                eprintln!("usage: s1-datafusion profile <csv_path> [--json]");
                std::process::exit(2);
            }
            let path = &args[2];
            if !Path::new(path).exists() {
                eprintln!("ERROR: file not found: {path}");
                std::process::exit(1);
            }
            let json_out = args.iter().any(|a| a == "--json");
            match rt.block_on(profile_csv(path)) {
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
                    eprintln!("ERROR: {e}");
                    std::process::exit(1);
                }
            }
        }
        "sql-compat" => {
            if args.len() < 3 {
                eprintln!("usage: s1-datafusion sql-compat <sales_1m.csv>");
                std::process::exit(2);
            }
            if let Err(e) = rt.block_on(run_sql_compat(&args[2])) {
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
