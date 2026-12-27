use polars_core::chunked_array::ops::ChunkAgg;
use polars_io::prelude::*;
use s4_formula::pushdown::{eval_column_formula_polars, probe_polars_round_matches_excel};
use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 2 && args[1] == "probe-round" {
        let diffs = probe_polars_round_matches_excel();
        if diffs.is_empty() {
            println!("Polars RoundMode::HalfAwayFromZero matched all probed Excel decimal cases.");
        } else {
            for (val, digits, excel_v, polars_v) in diffs {
                println!("DIFF val={val} digits={digits}: excel={excel_v} polars={polars_v}");
            }
        }
        return;
    }

    if args.len() < 3 || args[1] != "bench-1m" {
        eprintln!("usage: s4-formula bench-1m <sales_1m.csv> | probe-round");
        std::process::exit(2);
    }
    let csv_path = Path::new(&args[2]);
    let df = CsvReadOptions::default()
        .with_has_header(true)
        .with_parse_options(CsvParseOptions::default().with_try_parse_dates(false))
        .try_into_reader_with_file_path(Some(csv_path.to_path_buf()))
        .expect("open CSV")
        .finish()
        .expect("read CSV");
    let rows = df.height();

    let formula = "=[@qty]*[@unit_price]";
    let mut times_ms = Vec::with_capacity(3);
    let mut sample_sum = 0.0;
    for _ in 0..3 {
        let t0 = Instant::now();
        let out =
            eval_column_formula_polars(df.clone(), formula, "gross").expect("eval column formula");
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        sample_sum = out
            .column("gross")
            .unwrap()
            .f64()
            .unwrap()
            .sum()
            .unwrap_or(0.0);
    }
    times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median_ms = times_ms[1];

    let round_diffs = probe_polars_round_matches_excel();
    println!(
        "{}",
        serde_json::json!({
            "rows": rows,
            "formula": formula,
            "runs_ms": times_ms,
            "median_ms": median_ms,
            "gross_sum": sample_sum,
            "round_probe_diffs": round_diffs.len(),
        })
    );
}
