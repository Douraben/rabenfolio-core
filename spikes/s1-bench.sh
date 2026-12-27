#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SALES_CSV="$ROOT/spikes/fixtures/sales_1m.csv"
EUROPE_CSV="$ROOT/spikes/fixtures/europe_semicolon_crlf.csv"
OUT_DIR="$ROOT/spikes/s1-polars/target/bench-bins"
RESULTS_FILE="$ROOT/spikes/s1-polars/target/bench-results.txt"
STAGE="${1:-all}"

if [[ ! -f "$SALES_CSV" ]]; then
  echo "ERROR: missing $SALES_CSV (run python3 -B spikes/fixtures/generate_fixtures.py --seed 20261225 --verify)" >&2
  exit 1
fi
if [[ ! -f "$EUROPE_CSV" ]]; then
  echo "ERROR: missing $EUROPE_CSV" >&2
  exit 1
fi

export CC_x86_64_unknown_linux_musl=musl-gcc
mkdir -p "$OUT_DIR"

run_test_gnu() {
  echo "=== [test-gnu] Running s1-polars release unit tests ===" | tee "$RESULTS_FILE"
  cargo test --manifest-path spikes/s1-polars/Cargo.toml --release | tee -a "$RESULTS_FILE"
}

run_build_gnu() {
  echo "=== [build-gnu] Building s1-polars-gnu-mimalloc (fat LTO) ==="
  cargo build --manifest-path spikes/s1-polars/Cargo.toml --release
  cp spikes/s1-polars/target/release/s1-polars "$OUT_DIR/s1-polars-gnu-mimalloc"
  ls -lh "$OUT_DIR/s1-polars-gnu-mimalloc"
}

run_build_musl_mimalloc() {
  echo "=== [build-musl-mimalloc] Building s1-polars-musl-mimalloc (fat LTO) ==="
  cargo build --manifest-path spikes/s1-polars/Cargo.toml --release --target x86_64-unknown-linux-musl
  cp spikes/s1-polars/target/x86_64-unknown-linux-musl/release/s1-polars "$OUT_DIR/s1-polars-musl-mimalloc"
  ls -lh "$OUT_DIR/s1-polars-musl-mimalloc"
}

run_build_musl_default() {
  echo "=== [build-musl-default] Building s1-polars-musl-default (fat LTO, no mimalloc) ==="
  cargo build --manifest-path spikes/s1-polars/Cargo.toml --release --target x86_64-unknown-linux-musl --no-default-features
  cp spikes/s1-polars/target/x86_64-unknown-linux-musl/release/s1-polars "$OUT_DIR/s1-polars-musl-default"
  ls -lh "$OUT_DIR/s1-polars-musl-default"
}

run_build_datafusion_musl() {
  echo "=== [build-datafusion-musl] Building s1-datafusion-musl-mimalloc (fat LTO) ==="
  cargo build --manifest-path spikes/s1-datafusion/Cargo.toml --release --target x86_64-unknown-linux-musl
  cp spikes/s1-datafusion/target/x86_64-unknown-linux-musl/release/s1-datafusion "$OUT_DIR/s1-datafusion-musl-mimalloc"
  ls -lh "$OUT_DIR/s1-datafusion-musl-mimalloc"
}

run_measure() {
  echo "=== [measure] Sizes, cold start, 1M profile, musl malloc vs mimalloc GROUP BY, SQL compat ===" | tee "$RESULTS_FILE"
  python3 -B - "$OUT_DIR" "$SALES_CSV" "$EUROPE_CSV" <<'PY' | tee -a "$RESULTS_FILE"
import json
import statistics
import subprocess
import sys
import time
from pathlib import Path

out_dir = Path(sys.argv[1])
sales_csv = sys.argv[2]
europe_csv = sys.argv[3]

bins = [
    ("s1-polars-musl-mimalloc", out_dir / "s1-polars-musl-mimalloc"),
    ("s1-polars-musl-default", out_dir / "s1-polars-musl-default"),
    ("s1-polars-gnu-mimalloc", out_dir / "s1-polars-gnu-mimalloc"),
    ("s1-datafusion-musl-mimalloc", out_dir / "s1-datafusion-musl-mimalloc"),
]
umbrella = out_dir / "s1-polars-umbrella-gnu-mimalloc"
report_bins = list(bins)
if umbrella.is_file():
    report_bins.insert(0, ("s1-polars-umbrella-gnu", umbrella))

missing = [str(p) for _, p in bins if not p.is_file()]
if missing:
    raise SystemExit(f"ERROR: missing binaries: {missing}")

print("\n--- Binary Sizes & Cold Start (--version, 20 runs) ---")
for label, path in report_bins:
    raw_bytes = path.stat().st_size
    gz_bytes = len(subprocess.check_output(["gzip", "-9", "-c", str(path)]))
    raw_mib = raw_bytes / (1024 * 1024)
    raw_mb = raw_bytes / 1_000_000
    gz_mib = gz_bytes / (1024 * 1024)

    times_ms = []
    for _ in range(20):
        t0 = time.perf_counter()
        subprocess.run([str(path), "--version"], stdout=subprocess.DEVNULL, check=True)
        times_ms.append((time.perf_counter() - t0) * 1000.0)
    times_ms.sort()
    med = statistics.median(times_ms)
    p95 = times_ms[int(len(times_ms) * 0.95) - 1]
    print(f"{label:28s} raw={raw_bytes:10d}B ({raw_mib:5.2f} MiB / {raw_mb:5.2f} MB) gz={gz_mib:5.2f} MiB | cold med={med:5.2f}ms p95={p95:5.2f}ms")

print("\n--- 1M x 18 CSV profile (median of 3 runs, max RSS) ---")
for label, path in bins:
    wall_ms = []
    inner_ms = []
    rss_kib = []
    rows = 0
    cols = 0
    for _ in range(3):
        t0 = time.perf_counter()
        cp = subprocess.run([str(path), "profile", sales_csv, "--json"], capture_output=True, text=True, check=True)
        wall_ms.append((time.perf_counter() - t0) * 1000.0)
        res = json.loads(cp.stdout)
        inner_ms.append(res["elapsed_ms"])
        rss_kib.append(res["peak_rss_kib"] or 0)
        rows = res["rows"]
        cols = res["cols"]
    med_wall = statistics.median(wall_ms)
    med_inner = statistics.median(inner_ms)
    max_rss_mib = max(rss_kib) / 1024.0
    print(
        f"{label:28s} wall_med={med_wall:7.1f}ms inner_med={med_inner:7.1f}ms "
        f"rows={rows} cols={cols} peak_rss_max={max_rss_mib:6.1f} MiB"
    )

print("\n--- Heavy 1M GROUP BY: musl default malloc vs mimalloc (median of 3 runs, max RSS) ---")
gb_sql = (
    "SELECT region, channel, category, COUNT(*) AS cnt, SUM(revenue) AS rev, AVG(margin) AS avg_m "
    "FROM self GROUP BY region, channel, category ORDER BY rev DESC"
)
for label in ("s1-polars-musl-default", "s1-polars-musl-mimalloc", "s1-polars-gnu-mimalloc"):
    path = out_dir / label
    wall_ms = []
    sql_ms = []
    rss_kib = []
    rows = 0
    for _ in range(3):
        t0 = time.perf_counter()
        cp = subprocess.run(
            [str(path), "query", sales_csv, "--sql", gb_sql],
            capture_output=True,
            text=True,
            check=True,
        )
        wall_ms.append((time.perf_counter() - t0) * 1000.0)
        res = json.loads(cp.stdout)
        sql_ms.append(res["elapsed_ms"])
        rss_kib.append(res["peak_rss_kib"] or 0)
        rows = res["rows"]
    med_wall = statistics.median(wall_ms)
    med_sql = statistics.median(sql_ms)
    max_rss_mib = max(rss_kib) / 1024.0
    print(
        f"{label:28s} wall_med={med_wall:7.1f}ms sql_med={med_sql:7.1f}ms "
        f"rows={rows} peak_rss_max={max_rss_mib:6.1f} MiB"
    )

print("\n--- Memory Budget Guardrail Check (--max-memory-mb 1) ---")
cp_mem = subprocess.run(
    [str(out_dir / "s1-polars-musl-mimalloc"), "profile", sales_csv, "--max-memory-mb", "1", "--json"],
    capture_output=True,
    text=True,
)
if cp_mem.returncode != 0 and "ERR_FILE_TOO_LARGE" in cp_mem.stderr:
    print(f"PASS: blocked with ERR_FILE_TOO_LARGE (exit={cp_mem.returncode})")
else:
    raise SystemExit(
        f"FAIL: expected ERR_FILE_TOO_LARGE, exit={cp_mem.returncode}, stderr={cp_mem.stderr}"
    )

print("\n--- Europe ';' CRLF CSV profile (--europe) ---")
cp = subprocess.run(
    [str(out_dir / "s1-polars-musl-mimalloc"), "profile", europe_csv, "--europe", "--json"],
    capture_output=True,
    text=True,
    check=True,
)
eu = json.loads(cp.stdout)
dtypes = {c["name"]: c["dtype"] for c in eu["columns"]}
print(f"rows={eu['rows']} cols={eu['cols']} dtypes={json.dumps(dtypes)}")

print("\n--- 20-Query SQL Compatibility Matrix (Polars musl+mimalloc) ---")
cp_p = subprocess.run(
    [str(out_dir / "s1-polars-musl-mimalloc"), "sql-compat", sales_csv, europe_csv],
    capture_output=True,
    text=True,
    check=True,
)
print(cp_p.stdout)

print("\n--- 20-Query SQL Compatibility Matrix (DataFusion musl+mimalloc) ---")
cp_d = subprocess.run(
    [str(out_dir / "s1-datafusion-musl-mimalloc"), "sql-compat", sales_csv],
    capture_output=True,
    text=True,
    check=True,
)
print(cp_d.stdout)
PY
  echo "=== [measure] Done. Raw output saved to $RESULTS_FILE ==="
}

case "$STAGE" in
  test-gnu) run_test_gnu ;;
  build-gnu) run_build_gnu ;;
  build-musl-mimalloc) run_build_musl_mimalloc ;;
  build-musl-default) run_build_musl_default ;;
  build-datafusion-musl) run_build_datafusion_musl ;;
  measure) run_measure ;;
  all)
    run_test_gnu
    run_build_gnu
    run_build_musl_mimalloc
    run_build_musl_default
    run_build_datafusion_musl
    run_measure
    ;;
  *)
    echo "usage: $0 [all|test-gnu|build-gnu|build-musl-mimalloc|build-musl-default|build-datafusion-musl|measure]" >&2
    exit 2
    ;;
esac
