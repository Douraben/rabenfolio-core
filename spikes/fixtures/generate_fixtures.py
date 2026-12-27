#!/usr/bin/env python3
"""Deterministic Phase 0 benchmark fixture generator & verifier for RabenFolio.

Generates `spikes/fixtures/sales_1m.csv` (1,000,000 data rows x 18 columns by default,
UTF-8 no BOM, LF line endings) using a pure-integer SplitMix64 PRNG so repeated runs
with the same `--seed` produce byte-for-byte identical SHA-256 digests.

With `--verify`, performs:
1. Two-pass determinism check + on-disk readback audit on `sales_1m.csv`
2. Structural/encoding/regex checks on `europe_semicolon_crlf.csv`
3. Element/formula/directive checks on `sample-report.md`
4. Tibetan codepoint/stack/digit/table checks on `tibetan-corpus.md`
5. Coverage/JSON/error-code/rounding checks on `formula-corpus.csv`
6. Pinned SHA-256 verification for any staged OFL `.ttf` fonts in `fonts/`
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import io
import json
import re
import sys
import time
import unicodedata
from collections import Counter, deque
from pathlib import Path

FIXTURES_DIR = Path(__file__).resolve().parent
SALES_CSV = FIXTURES_DIR / "sales_1m.csv"
EUROPE_CSV = FIXTURES_DIR / "europe_semicolon_crlf.csv"
SAMPLE_REPORT_MD = FIXTURES_DIR / "sample-report.md"
TIBETAN_CORPUS_MD = FIXTURES_DIR / "tibetan-corpus.md"
FORMULA_CORPUS_CSV = FIXTURES_DIR / "formula-corpus.csv"
FONTS_DIR = FIXTURES_DIR / "fonts"
FONTS_README = FONTS_DIR / "README.md"

MASK64 = (1 << 64) - 1
EU_THOUSANDS_RE = re.compile(r"^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$")

SALES_HEADERS = (
    "order_id",
    "order_date",
    "created_at",
    "region",
    "country",
    "channel",
    "category",
    "sku",
    "customer_name",
    "qty",
    "unit_price",
    "discount_rate",
    "revenue",
    "cost",
    "margin",
    "is_priority",
    "tibetan_code",
    "notes",
)
SALES_HEADER_LINE = ",".join(SALES_HEADERS) + "\n"

REGIONS = ("APAC", "EMEA", "AMER", "LATAM", "TIBET-CN")
COUNTRIES_BY_REGION = (
    ("JP", "CN", "SG", "KR", "AU"),
    ("DE", "FR", "GB", "CH", "NL"),
    ("US", "CA", "MX"),
    ("BR", "AR", "CL", "CO"),
    ("CN-XZ", "CN-QH", "CN-SC"),
)
CHANNELS = ("Direct", "Partner", "Online", "Enterprise", "Edu")
CATEGORIES = ("Analytics", "Publishing", "Storage", "License", "Services", "Hardware")
SKUS = (
    "RF-PRO-001", "RF-ENT-002", "RF-CLI-003", "RF-DOC-004", "RF-SHT-005",
    "RF-DCK-006", "RF-PDF-007", "RF-BO-008", "RF-BRK-009", "RF-SUP-010",
    "RF-TMP-011", "RF-MCP-012",
)
CUSTOMERS = (
    "Apex Analytics",
    "Nordic Print AB",
    "Helvetia Systems",
    "Pacifica Corp",
    "Meridian Labs",
    "星辰科技",
    "東京データ株式会社",
    "서울데이터",
    "བོད་ལྗོངས་བསྒྲུབས་ཚོགས་པ",
    "ལྷ་ས་སྤྲུལ་སྐུ་དཔེ་མཛོད",
    "ཧཱུྃ་བསྒྲུབས་པའི་ཡིག་ཆ",
    "Alpine Logistics",
)
_TB_TRANS = str.maketrans("0123456789", "༠༡༢༣༤༥༦༧༨༩")

NOTES_POOL = (
    "",
    "",
    "",
    "Standard renewal",
    "Priority fulfillment",
    "Multi-year agreement",
    '"Q4 review, APAC"',
    '"Follow-up, EMEA billing"',
    "CJK 备注 2026 季度结算",
    "བསྒྲུབས་པའི་སྤྲུལ་སྐུ་དཔེ་མཛོད",
    "ཧཱུྃ་ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ",
    "Auto-reconciled via CSV",
    "Export checked",
    "Volume discount applied",
    "Tibetan tsheg་wrap check",
    "Cross-sheet cascade verified",
)

# Precompute ISO date/timestamp tables (365 days of 2026)
_MONTH_DAYS = (31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31)
DATES_2026 = tuple(
    f"2026-{m:02d}-{d:02d}"
    for m, mdays in enumerate(_MONTH_DAYS, start=1)
    for d in range(1, mdays + 1)
)
UNIT_PRICES = (
    12.50, 19.99, 29.00, 49.50, 75.00, 99.00, 120.00, 149.95,
    199.00, 249.50, 320.00, 450.00, 599.00, 799.00, 1200.00, 2499.00,
)
DISCOUNT_RATES = (0.0, 0.0, 0.0, 0.05, 0.08, 0.10, 0.12, 0.15, 0.20, 0.25)
DISCOUNT_STRS = ("0.00", "0.00", "0.00", "0.05", "0.08", "0.10", "0.12", "0.15", "0.20", "0.25")
COST_RATIOS = (0.32, 0.38, 0.42, 0.45, 0.50, 0.55, 0.60, 0.64)

PHASE15_FUNCTIONS = (
    "SUM", "AVERAGE", "COUNT", "COUNTA", "MIN", "MAX", "ROUND", "ABS",
    "IF", "AND", "OR", "NOT", "IFERROR", "SUMIF", "COUNTIF",
    "VLOOKUP", "INDEX", "MATCH", "CONCAT", "LEN", "TRIM",
)
ERROR_CODES = ("#REF!", "#DIV/0!", "#VALUE!", "#NAME?", "#N/A", "#NUM!", "#CYCLE!")
PINNED_FONTS = {
    "NotoSerifTibetan-Regular.ttf": "3dd3876c670008cef5e29a79392fc8874d9bb9e349fc54755b2861c050c0fd7c",
    "Jomolhari-Regular.ttf": "4507597ac6d8faad3908c06a4698167f8204a1101d38bf32b04582cc2d22e86c",
}
REQUIRED_TIBETAN_STACKS = ("བསྒྲུབས", "བསྐྱེད", "སྤྲུལ", "ཧཱུྃ")
CHUNK_ROWS = 10_000


def _splitmix64_next(state: int) -> tuple[int, int]:
    state = (state + 0x9E3779B97F4A7C15) & MASK64
    z = state
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK64
    z = z ^ (z >> 31)
    return state, z


def generate_sales_csv(seed: int, rows: int, out_path: Path | None) -> str:
    """Stream deterministic 18-column CSV bytes; optionally write to disk; return SHA-256 hex."""
    hasher = hashlib.sha256()
    header_bytes = SALES_HEADER_LINE.encode("utf-8")
    hasher.update(header_bytes)

    fh = out_path.open("wb") if out_path is not None else None
    try:
        if fh is not None:
            fh.write(header_bytes)

        state = seed & MASK64
        chunk: list[str] = []
        append = chunk.append
        regions = REGIONS
        countries_by_r = COUNTRIES_BY_REGION
        channels = CHANNELS
        categories = CATEGORIES
        skus = SKUS
        customers = CUSTOMERS
        dates = DATES_2026
        n_dates = len(dates)
        prices = UNIT_PRICES
        disc_rates = DISCOUNT_RATES
        disc_strs = DISCOUNT_STRS
        cost_ratios = COST_RATIOS
        notes_pool = NOTES_POOL
        tb_trans = _TB_TRANS
        n_notes = len(notes_pool)
        n_cust = len(customers)
        n_skus = len(skus)
        n_cats = len(categories)
        n_chan = len(channels)
        n_prices = len(prices)
        n_disc = len(disc_rates)
        n_cost = len(cost_ratios)
        n_regions = len(regions)

        for i in range(1, rows + 1):
            state, r1 = _splitmix64_next(state)
            state, r2 = _splitmix64_next(state)

            r_idx = r1 % n_regions
            region = regions[r_idx]
            ctry_pool = countries_by_r[r_idx]
            country = ctry_pool[(r1 >> 4) % len(ctry_pool)]
            channel = channels[(r1 >> 8) % n_chan]
            category = categories[(r1 >> 12) % n_cats]
            sku = skus[(r1 >> 16) % n_skus]
            customer = customers[(r1 >> 20) % n_cust]

            date_slot = (r1 >> 26) % n_dates
            d_str = dates[date_slot]
            # ~1% empty order_date
            order_date = "" if (r2 % 100) == 0 else d_str
            hh = (r2 >> 8) % 24
            mm = (r2 >> 14) % 60
            ss = (r2 >> 20) % 60
            created_at = f"{d_str}T{hh:02d}:{mm:02d}:{ss:02d}Z"

            qty = ((r1 >> 36) % 50) + 1
            unit_price = prices[(r1 >> 44) % n_prices]

            # ~3% empty discount_rate (treated as 0.0 for revenue computation)
            if ((r2 >> 26) % 100) < 3:
                discount_str = ""
                discount_val = 0.0
            else:
                d_idx = (r2 >> 33) % n_disc
                discount_str = disc_strs[d_idx]
                discount_val = disc_rates[d_idx]

            gross = qty * unit_price
            revenue = round(gross * (1.0 - discount_val), 2)
            cost = round(gross * cost_ratios[(r2 >> 39) % n_cost], 2)
            margin = round((revenue - cost) / revenue, 4) if revenue > 0.0 else 0.0
            is_priority = "true" if ((r2 >> 44) & 7) == 0 else "false"

            # ~20% populated Tibetan digits (tests mixed 26px / >=32px row heights in S2)
            if ((r2 >> 48) % 5) == 0:
                code_num = (i % 9000) + 1000
                tibetan_code = f"BO-{code_num}".translate(tb_trans)
            else:
                tibetan_code = ""

            notes = notes_pool[(r2 >> 56) % n_notes]

            append(
                f"ORD-{i:07d},{order_date},{created_at},{region},{country},"
                f"{channel},{category},{sku},{customer},{qty},{unit_price:.2f},"
                f"{discount_str},{revenue:.2f},{cost:.2f},{margin:.4f},"
                f"{is_priority},{tibetan_code},{notes}\n"
            )

            if len(chunk) >= CHUNK_ROWS:
                blob = "".join(chunk).encode("utf-8")
                hasher.update(blob)
                if fh is not None:
                    fh.write(blob)
                chunk.clear()

        if chunk:
            blob = "".join(chunk).encode("utf-8")
            hasher.update(blob)
            if fh is not None:
                fh.write(blob)
            chunk.clear()
    finally:
        if fh is not None:
            fh.close()

    return hasher.hexdigest()


def verify_sales_csv(path: Path, expected_rows: int, sha_pass1: str, sha_pass2: str) -> None:
    if sha_pass1 != sha_pass2:
        raise AssertionError(f"Non-deterministic PRNG output: {sha_pass1} != {sha_pass2}")

    hasher = hashlib.sha256()
    line_count = 0
    header_line = ""
    sample_lines: list[tuple[int, str]] = []
    tail_ring: deque[tuple[int, bytes]] = deque(maxlen=100)
    saw_null_date = saw_null_discount = saw_null_notes = False
    saw_cjk = saw_tb_stack = saw_tb_digits = saw_quoted_comma = False
    regions_seen: set[str] = set()

    with path.open("rb") as fh:
        first_chunk = True
        for raw_line in fh:
            if first_chunk:
                if raw_line.startswith(b"\xef\xbb\xbf"):
                    raise AssertionError("sales_1m.csv must not have UTF-8 BOM")
                first_chunk = False
            if b"\r" in raw_line:
                raise AssertionError(f"sales_1m.csv contains CR at line {line_count + 1}")
            hasher.update(raw_line)
            line_count += 1
            if line_count == 1:
                header_line = raw_line.decode("utf-8").rstrip("\n")
            else:
                if line_count <= 101 or (line_count % 5000) == 0:
                    sample_lines.append((line_count, raw_line.decode("utf-8").rstrip("\n")))
                tail_ring.append((line_count, raw_line))

    sha_disk = hasher.hexdigest()
    if sha_disk != sha_pass1:
        raise AssertionError(f"Disk SHA-256 mismatch: disk={sha_disk} vs mem={sha_pass1}")
    expected_lines = expected_rows + 1
    if line_count != expected_lines:
        raise AssertionError(f"Expected {expected_lines} lines, got {line_count}")

    parsed_header = next(csv.reader([header_line]))
    if len(parsed_header) != 18 or tuple(parsed_header) != SALES_HEADERS:
        raise AssertionError(f"Unexpected header ({len(parsed_header)} cols): {parsed_header}")

    tail_decoded = [(ln, raw.decode("utf-8").rstrip("\n")) for ln, raw in tail_ring]
    checked = sample_lines + tail_decoded
    for lineno, text in checked:
        fields = next(csv.reader([text]))
        if len(fields) != 18:
            raise AssertionError(f"Line {lineno} has {len(fields)} columns (expected 18): {text}")
        regions_seen.add(fields[3])
        if fields[1] == "":
            saw_null_date = True
        if fields[11] == "":
            saw_null_discount = True
        if fields[17] == "":
            saw_null_notes = True
        if any(ord("\u4e00") <= ord(c) <= ord("\u9fff") for c in fields[8]):
            saw_cjk = True
        if "བསྒྲུབས" in fields[8] or "ཧཱུྃ" in fields[8]:
            saw_tb_stack = True
        if any("\u0f20" <= c <= "\u0f29" for c in fields[16]):
            saw_tb_digits = True
        if "," in fields[17]:
            saw_quoted_comma = True

    if expected_rows >= 1000:
        for flag_name, flag in (
            ("null_date", saw_null_date),
            ("null_discount", saw_null_discount),
            ("null_notes", saw_null_notes),
            ("cjk", saw_cjk),
            ("tibetan_stack", saw_tb_stack),
            ("tibetan_digits", saw_tb_digits),
            ("quoted_comma", saw_quoted_comma),
        ):
            if not flag:
                raise AssertionError(f"Sampled rows missing expected feature: {flag_name}")
        if not set(REGIONS).issubset(regions_seen):
            raise AssertionError(f"Missing regions: {set(REGIONS) - regions_seen}")

    print(
        f"[OK] sales_1m.csv: {line_count:,} lines ({expected_rows:,} data rows x 18 cols), "
        f"bytes={path.stat().st_size:,}, sha256={sha_disk}"
    )


def verify_europe_csv(path: Path) -> None:
    raw = path.read_bytes()
    if raw.startswith(b"\xef\xbb\xbf"):
        raise AssertionError("europe_semicolon_crlf.csv must not have UTF-8 BOM")
    if b"\r\n" not in raw:
        raise AssertionError("europe_semicolon_crlf.csv must use CRLF line endings")
    if raw.replace(b"\r\n", b"").find(b"\n") != -1:
        raise AssertionError("europe_semicolon_crlf.csv contains bare LF")
    text = raw.decode("utf-8")
    reader = csv.reader(io.StringIO(text, newline=""), delimiter=";")
    rows = list(reader)
    if len(rows) < 20:
        raise AssertionError(f"europe_semicolon_crlf.csv too few rows: {len(rows)}")
    ncols = len(rows[0])
    if ncols != 11:
        raise AssertionError(f"Expected 11 columns in europe_semicolon_crlf.csv, got {ncols}")
    for i, r in enumerate(rows[1:], start=2):
        if len(r) != ncols:
            raise AssertionError(f"Row {i} has {len(r)} cols, expected {ncols}")

    for must_have in ("1.234,56", "-12.345.678,9", "25.12.2026", "1.2.3", "10.0.0.1"):
        if must_have not in text:
            raise AssertionError(f"europe_semicolon_crlf.csv missing token: {must_have}")

    for pos in ("1.234,56", "-12.345.678,9"):
        if not EU_THOUSANDS_RE.fullmatch(pos):
            raise AssertionError(f"EU regex failed to match positive case: {pos}")
    for neg in ("25.12.2026", "1.2.3", "10.0.0.1"):
        if EU_THOUSANDS_RE.fullmatch(neg):
            raise AssertionError(f"EU regex wrongly matched negative case: {neg}")

    header_idx = {name: idx for idx, name in enumerate(rows[0])}
    for col in ("invoice_date", "app_version", "server_ip", "raw_code"):
        ci = header_idx[col]
        for row_num, r in enumerate(rows[1:], start=2):
            if EU_THOUSANDS_RE.fullmatch(r[ci]):
                raise AssertionError(
                    f"europe_semicolon_crlf.csv row {row_num} negative col '{col}' matched EU regex: {r[ci]}"
                )
    amt_idx = header_idx["amount_eur"]
    pos_hits = sum(1 for r in rows[1:] if EU_THOUSANDS_RE.fullmatch(r[amt_idx]))
    if pos_hits < 5:
        raise AssertionError(f"Expected >= 5 EU thousands-dot matches in amount_eur, got {pos_hits}")

    print(
        f"[OK] europe_semicolon_crlf.csv: {len(rows) - 1} data rows x {ncols} cols, "
        f"strict CRLF, {pos_hits} positive matches, 0 negative-col hits"
    )


def verify_sample_report(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    assert any("\u4e00" <= c <= "\u9fff" for c in text), "sample-report.md missing Chinese"
    assert re.search(r"[A-Za-z]{4,}", text), "sample-report.md missing English"
    assert any("\u0f00" <= c <= "\u0fff" for c in text), "sample-report.md missing Tibetan"
    assert "```mermaid\nflowchart " in text, "sample-report.md missing Mermaid flowchart"
    assert "```mermaid\nsequenceDiagram" in text, "sample-report.md missing Mermaid sequenceDiagram"
    assert "<!-- page: landscape -->" in text and "<!-- page: portrait -->" in text
    assert "<div style=" in text, "sample-report.md missing over-whitelist <div style=...>"
    assert "{{page}}" in text and "{{total_pages}}" in text
    assert "| --- |" in text, "sample-report.md missing GFM tables"
    assert '#read("../../etc/passwd")' in text, "sample-report.md missing Typst escaping test"

    display_blocks = [m.strip() for m in re.findall(r"^\$\$\n(.*?)\n\$\$", text, flags=re.M | re.S)]
    distinct = set(display_blocks)
    if len(distinct) < 200:
        raise AssertionError(f"Expected >= 200 distinct display LaTeX formulas, got {len(distinct)}")
    print(f"[OK] sample-report.md: {len(distinct)} distinct display LaTeX formulas, trilingual + Mermaid + landscape")


def verify_tibetan_corpus(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    assert 'lang: "bo"' in text, "tibetan-corpus.md missing lang: bo"
    for token in REQUIRED_TIBETAN_STACKS:
        if token not in text:
            raise AssertionError(f"tibetan-corpus.md missing stack: {token}")
    assert "\u0f0b" in text, "tibetan-corpus.md missing tsheg U+0F0B"
    for cp in range(0x0F20, 0x0F2A):
        if chr(cp) not in text:
            raise AssertionError(f"tibetan-corpus.md missing Tibetan digit U+{cp:04X}")
    assert "\u0f67\u0f75\u0f83" in text, "tibetan-corpus.md missing non-NFC ཧཱུྃ (U+0F67 U+0F75 U+0F83)"
    assert "\u0f67\u0f74\u0f71\u0f83" in text, "tibetan-corpus.md missing non-NFC ཧཱུྃ (U+0F67 U+0F74 U+0F71 U+0F83)"
    assert text != unicodedata.normalize("NFC", text), "tibetan-corpus.md must preserve non-NFC sequences verbatim"

    table_lines = [ln for ln in text.splitlines() if ln.startswith("| BO-")]
    if len(table_lines) < 15:
        raise AssertionError(f"tibetan-corpus.md wide table expected >= 15 rows, got {len(table_lines)}")
    header_line = next(ln for ln in text.splitlines() if ln.startswith("| ཨང་རྟགས"))
    ncols = header_line.count("|") - 1
    if ncols < 7:
        raise AssertionError(f"tibetan-corpus.md wide table expected >= 7 cols, got {ncols}")
    print(
        f"[OK] tibetan-corpus.md: stacks + non-NFC + U+0F0B + U+0F20..U+0F29 + "
        f"wide table ({len(table_lines)} rows x {ncols} cols)"
    )


def verify_formula_corpus(path: Path) -> None:
    with path.open("r", encoding="utf-8", newline="") as fh:
        rows = list(csv.DictReader(fh))
    if len(rows) < 500:
        raise AssertionError(f"Expected >= 500 formula cases, got {len(rows)}")

    expected_round_cases = {
        "=ROUND(-2.5,0)": "-3",
        "=ROUND(1235,-1)": "1240",
        "=ROUND(-1235,-1)": "-1240",
        "=ROUND(1250,-2)": "1300",
        "=ROUND(1500,-3)": "2000",
        "=ROUND(1499,-3)": "1000",
        "=ROUND(125,-1.9)": "130",
    }
    seen_ids: set[str] = set()
    fn_counts: Counter[str] = Counter()
    fn_nums: dict[str, list[int]] = {}
    errors_seen: set[str] = set()
    found_round: dict[str, str] = {}

    for r in rows:
        cid = r["case_id"]
        if cid in seen_ids:
            raise AssertionError(f"Duplicate case_id: {cid}")
        seen_ids.add(cid)
        fn_counts[r["function"]] += 1

        prefix, sep, num_str = cid.rpartition("-")
        if not sep or not num_str.isdigit() or prefix != r["function"]:
            raise AssertionError(f"Malformed case_id '{cid}' for function '{r['function']}'")
        fn_nums.setdefault(prefix, []).append(int(num_str))

        cells = json.loads(r["cells_json"])
        if not isinstance(cells, dict):
            raise AssertionError(f"cells_json not JSON object in {cid}")
        if not r["formula"].startswith("="):
            raise AssertionError(f"Formula must start with '=' in {cid}: {r['formula']}")
        if r["expected_type"] == "error":
            if r["expected_value"] not in ERROR_CODES:
                raise AssertionError(f"Unknown error code in {cid}: {r['expected_value']}")
            errors_seen.add(r["expected_value"])
        if r["formula"] in expected_round_cases:
            found_round[r["formula"]] = r["expected_value"]

    for prefix, nums in fn_nums.items():
        expected_seq = list(range(1, len(nums) + 1))
        if sorted(nums) != expected_seq:
            raise AssertionError(f"Non-sequential case_ids for {prefix}: got {sorted(nums)}")

    for fn in PHASE15_FUNCTIONS:
        if fn_counts[fn] < 15:
            raise AssertionError(f"Function {fn} has only {fn_counts[fn]} cases (need >= 15)")
    missing_errs = set(ERROR_CODES) - errors_seen
    if missing_errs:
        raise AssertionError(f"Missing error codes in expected_value: {sorted(missing_errs)}")
    if "ERRORS-030" not in seen_ids:
        raise AssertionError("Expected sequential ERRORS-030 in formula-corpus.csv")
    for expr, want in expected_round_cases.items():
        got = found_round.get(expr)
        if got != want:
            raise AssertionError(f"ROUND check failed for {expr}: got={got!r}, expected={want!r}")

    print(
        f"[OK] formula-corpus.csv: {len(rows)} cases, {len(PHASE15_FUNCTIONS)}/21 functions (>=15 each), "
        f"sequential IDs, 7/7 error codes, {len(expected_round_cases)}/{len(expected_round_cases)} ROUND checks"
    )


def verify_fonts() -> None:
    if not FONTS_README.is_file():
        raise AssertionError(f"Missing {FONTS_README}")
    checked = 0
    for fname, expected_sha in PINNED_FONTS.items():
        fpath = FONTS_DIR / fname
        if fpath.is_file():
            h = hashlib.sha256(fpath.read_bytes()).hexdigest()
            if h != expected_sha:
                raise AssertionError(f"Font SHA-256 mismatch for {fname}: {h} != {expected_sha}")
            checked += 1
    print(f"[OK] fonts/: README present, {checked}/{len(PINNED_FONTS)} staged local TTFs verified")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Generate & verify Phase 0 RabenFolio fixtures.")
    parser.add_argument("--seed", type=int, default=20261225, help="Deterministic PRNG seed (default: 20261225)")
    parser.add_argument("--rows", type=int, default=1_000_000, help="Data rows for sales_1m.csv (default: 1000000)")
    parser.add_argument("--verify", action="store_true", help="Verify two-pass determinism and all static fixtures")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if args.rows < 1:
        print("ERROR: --rows must be >= 1", file=sys.stderr)
        return 2

    t0 = time.perf_counter()
    sha1 = generate_sales_csv(args.seed, args.rows, SALES_CSV)
    elapsed1 = time.perf_counter() - t0
    print(f"Generated {SALES_CSV} ({args.rows:,} rows x 18 cols) in {elapsed1:.2f}s — sha256={sha1}")

    if args.verify:
        t1 = time.perf_counter()
        sha2 = generate_sales_csv(args.seed, args.rows, None)
        elapsed2 = time.perf_counter() - t1
        print(f"Pass 2 in-memory determinism check completed in {elapsed2:.2f}s — sha256={sha2}")
        verify_sales_csv(SALES_CSV, args.rows, sha1, sha2)
        verify_europe_csv(EUROPE_CSV)
        verify_sample_report(SAMPLE_REPORT_MD)
        verify_tibetan_corpus(TIBETAN_CORPUS_MD)
        verify_formula_corpus(FORMULA_CORPUS_CSV)
        verify_fonts()
        print("All Phase 0 fixture checks PASSED.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
