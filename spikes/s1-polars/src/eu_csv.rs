//! European CSV delimiter/number sniffing and dual-layer hashing (Contract 01 §2.5, §3.1).

use regex::Regex;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::io::Cursor;
use std::sync::OnceLock;

/// Strict whole-cell European thousands-dot + optional decimal-comma regex (Contract 01 §3.1).
/// Rejects European dates (`25.12.2026`), versions (`1.2.3`), IPv4 (`10.0.0.1`), and malformed groups.
pub fn eu_thousands_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$").expect("valid EU regex"))
}

/// Plain European decimal-comma regex without thousands dots (e.g. `1234,56`, `-0,75`).
pub fn eu_decimal_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[+-]?\d+,\d+$").expect("valid EU decimal regex"))
}

/// Plain ASCII integer regex (used only to allow integer cells inside European numeric columns).
fn plain_int_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[+-]?\d+$").expect("valid int regex"))
}

/// Normalize a single European numeric cell token into ASCII dot-decimal form.
/// Non-matching values (`25.12.2026`, `1.2.3`, `10.0.0.1`, etc.) are returned strictly untouched.
pub fn normalize_cell(cell: &str) -> Cow<'_, str> {
    if eu_thousands_re().is_match(cell) {
        let mut out = String::with_capacity(cell.len());
        for ch in cell.chars() {
            match ch {
                '.' => {}
                ',' => out.push('.'),
                other => out.push(other),
            }
        }
        Cow::Owned(out)
    } else if eu_decimal_re().is_match(cell) {
        Cow::Owned(cell.replacen(',', ".", 1))
    } else {
        Cow::Borrowed(cell)
    }
}

/// Inspect up to the first 64 non-empty lines to detect the most consistent delimiter.
pub fn detect_delimiter(sample: &[u8]) -> u8 {
    let text = String::from_utf8_lossy(strip_utf8_bom(sample));
    let candidates = *b",;\t|";
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(64)
        .collect();
    if lines.is_empty() {
        return b',';
    }

    let mut best_delim = b',';
    let mut best_score: (usize, usize) = (0, 0); // (consistency_count, col_count)

    for &delim in &candidates {
        let mut counts = Vec::with_capacity(lines.len());
        for line in &lines {
            let mut rdr = csv::ReaderBuilder::new()
                .has_headers(false)
                .delimiter(delim)
                .from_reader(line.as_bytes());
            if let Some(Ok(rec)) = rdr.records().next() {
                counts.push(rec.len());
            }
        }
        if counts.is_empty() {
            continue;
        }
        let first = counts[0];
        if first <= 1 {
            continue;
        }
        let matching = counts.iter().filter(|&&c| c == first).count();
        let score = (matching, first);
        if score > best_score {
            best_score = score;
            best_delim = delim;
        }
    }
    best_delim
}

fn strip_utf8_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)
}

/// Preprocess a European `;`-delimited CSV into clean `,`-delimited UTF-8 LF bytes for Polars.
/// Only columns where EVERY non-empty cell matches EU thousands-dot, EU decimal-comma, or plain integer
/// (and at least one cell matches an EU thousands/decimal pattern) are normalized.
pub fn preprocess_europe_csv(raw_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let clean = strip_utf8_bom(raw_bytes);
    let delim = detect_delimiter(clean);
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .delimiter(delim)
        .flexible(false)
        .from_reader(Cursor::new(clean));

    let headers = rdr
        .headers()
        .map_err(|e| format!("failed to parse CSV headers: {e}"))?
        .clone();
    let ncols = headers.len();

    let mut rows: Vec<Vec<String>> = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| format!("failed to parse CSV row: {e}"))?;
        rows.push(rec.iter().map(str::to_owned).collect());
    }

    let mut is_eu_numeric_col = vec![false; ncols];
    if delim == b';' {
        let int_re = plain_int_re();
        let th_re = eu_thousands_re();
        let dec_re = eu_decimal_re();

        for (col, flag) in is_eu_numeric_col.iter_mut().enumerate() {
            let mut all_valid = true;
            let mut saw_eu_pattern = false;
            for row in &rows {
                let val = row[col].trim();
                if val.is_empty() {
                    continue;
                }
                if th_re.is_match(val) || dec_re.is_match(val) {
                    saw_eu_pattern = true;
                } else if int_re.is_match(val) {
                    // Allowed alongside EU decimals/thousands in the same numeric column.
                } else {
                    all_valid = false;
                    break;
                }
            }
            *flag = all_valid && saw_eu_pattern;
        }
    }

    let mut out = Vec::with_capacity(clean.len());
    {
        let mut wtr = csv::WriterBuilder::new()
            .delimiter(b',')
            .terminator(csv::Terminator::Any(b'\n'))
            .from_writer(&mut out);

        wtr.write_record(headers.iter())
            .map_err(|e| format!("failed to write CSV header: {e}"))?;

        for row in &rows {
            let converted: Vec<Cow<'_, str>> = row
                .iter()
                .enumerate()
                .map(|(col, cell)| {
                    if is_eu_numeric_col[col] {
                        normalize_cell(cell.trim())
                    } else {
                        Cow::Borrowed(cell.as_str())
                    }
                })
                .collect();
            wtr.write_record(converted.iter().map(|c| c.as_ref()))
                .map_err(|e| format!("failed to write CSV row: {e}"))?;
        }
        wtr.flush()
            .map_err(|e| format!("failed to flush CSV: {e}"))?;
    }
    Ok(out)
}

/// Local optimistic-concurrency hash over raw disk bytes (Contract 01 §2.5).
pub fn raw_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    to_hex(&digest)
}

/// Cross-machine semantic hash over UTF-8 text after `\r\n -> \n` normalization (Contract 01 §2.5).
pub fn logical_lf_sha256(utf8_text: &str) -> String {
    let normalized = utf8_text.replace("\r\n", "\n");
    let digest = Sha256::digest(normalized.as_bytes());
    to_hex(&digest)
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0F) as usize] as char);
    }
    s
}
