//! 11-language CSV encoding/BOM/delimiter/line-ending sniffer and European
//! thousands-dot normalizer (Contract 01 §3, ADR-0010, ADR-0012).

use std::sync::OnceLock;

use encoding_rs::{EUC_KR, GB18030, SHIFT_JIS, UTF_8, WINDOWS_1251, WINDOWS_1252};
use regex::Regex;

use crate::error::{ErrorCode, RabenError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvDialect {
    pub encoding: String,
    pub has_bom: bool,
    /// `"lf"` or `"crlf"`.
    pub line_ending: String,
    pub delimiter: char,
    pub european_numbers: bool,
}

/// Whole-cell regex strictly matching European thousands-dot numbers (e.g. `1.234,56`,
/// `-12.345.678,9`) so dates (`25.12.2026`), versions (`1.2.3`), and IPs (`10.0.0.1`)
/// are never corrupted.
pub fn normalize_european_cell(cell: &str) -> String {
    static EU_NUM_RE: OnceLock<Regex> = OnceLock::new();
    let re = EU_NUM_RE.get_or_init(|| Regex::new(r"^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$").unwrap());
    let trimmed = cell.trim();
    if re.is_match(trimmed) {
        return trimmed.replace('.', "").replace(',', ".");
    }
    static EU_SIMPLE_DEC: OnceLock<Regex> = OnceLock::new();
    let dec = EU_SIMPLE_DEC.get_or_init(|| Regex::new(r"^[+-]?\d+,\d+$").unwrap());
    if dec.is_match(trimmed) {
        return trimmed.replace(',', ".");
    }
    cell.to_string()
}

/// True when a cell contains Tibetan digits `༠–༩` (`U+0F20..=U+0F29`).
/// Per ADR-0012 these are always treated as text, never coerced to numeric types.
pub fn contains_tibetan_digits(cell: &str) -> bool {
    cell.chars().any(|c| ('\u{0F20}'..='\u{0F29}').contains(&c))
}

/// Decode raw CSV bytes respecting BOM, strict UTF-8, and locale-specific legacy fallbacks.
pub fn sniff_and_decode_csv(
    bytes: &[u8],
    locale: &str,
) -> Result<(String, CsvDialect), RabenError> {
    let (encoding, has_bom, text) = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let rest = &bytes[3..];
        let s = std::str::from_utf8(rest).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_ENCODING_DECODE_FAILED,
                format!("invalid UTF-8 after BOM: {e}"),
            )
        })?;
        ("utf-8".to_string(), true, s.to_string())
    } else if let Ok(s) = std::str::from_utf8(bytes) {
        ("utf-8".to_string(), false, s.to_string())
    } else {
        // Strict Tibetan content never silently falls back to lossy single-byte decoding.
        let lower_loc = locale.to_ascii_lowercase();
        if lower_loc.starts_with("bo") {
            return Err(RabenError::new(
                ErrorCode::ERR_ENCODING_DECODE_FAILED,
                "invalid UTF-8 bytes in Tibetan CSV file",
            ));
        }
        let enc = match lower_loc.as_str() {
            "zh-cn" | "zh-tw" | "zh" => GB18030,
            "ja" => SHIFT_JIS,
            "ko" => EUC_KR,
            "ru" => WINDOWS_1251,
            "es" | "fr" | "de" | "pt" => WINDOWS_1252,
            _ => {
                // Probe common legacy encodings and pick UTF_8 error otherwise.
                let (decoded, _, had_errors) = WINDOWS_1252.decode(bytes);
                if had_errors {
                    return Err(RabenError::new(
                        ErrorCode::ERR_ENCODING_DECODE_FAILED,
                        "unable to decode CSV bytes with UTF-8 or locale fallback",
                    ));
                }
                let _ = UTF_8;
                let dialect = detect_dialect_from_text(&decoded, "windows-1252", false);
                return Ok((decoded.into_owned(), dialect));
            }
        };
        let (decoded, _, had_errors) = enc.decode(bytes);
        if had_errors {
            return Err(RabenError::new(
                ErrorCode::ERR_ENCODING_DECODE_FAILED,
                format!("failed to decode CSV bytes using {}", enc.name()),
            ));
        }
        let dialect = detect_dialect_from_text(&decoded, &enc.name().to_ascii_lowercase(), false);
        return Ok((decoded.into_owned(), dialect));
    };

    let dialect = detect_dialect_from_text(&text, &encoding, has_bom);
    Ok((text, dialect))
}

fn detect_dialect_from_text(text: &str, encoding: &str, has_bom: bool) -> CsvDialect {
    let line_ending = if text.contains("\r\n") { "crlf" } else { "lf" }.to_string();
    let sample_lines: Vec<&str> = text.lines().take(20).collect();

    let candidates = [',', ';', '\t', '|'];
    let mut best_delim = ',';
    let mut best_score = 0usize;
    for d in candidates {
        let counts: Vec<usize> = sample_lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.chars().filter(|c| *c == d).count())
            .collect();
        if counts.is_empty() {
            continue;
        }
        let total: usize = counts.iter().sum();
        if total > best_score && counts.iter().all(|&c| c > 0) {
            best_score = total;
            best_delim = d;
        }
    }

    let european_numbers = best_delim == ';'
        && sample_lines.iter().skip(1).any(|line| {
            line.split(';').any(|cell| {
                let norm = normalize_european_cell(cell);
                norm != cell && norm.parse::<f64>().is_ok()
            })
        });

    CsvDialect {
        encoding: encoding.to_string(),
        has_bom,
        line_ending,
        delimiter: best_delim,
        european_numbers,
    }
}

/// Re-encode normalized UTF-8 LF CSV text preserving the original BOM, encoding, and line ending.
pub fn encode_csv_preserving_dialect(utf8_lf: &str, dialect: &CsvDialect) -> Vec<u8> {
    let normalized = utf8_lf.replace("\r\n", "\n");
    let with_eol = if dialect.line_ending == "crlf" {
        normalized.replace('\n', "\r\n")
    } else {
        normalized
    };

    let enc_name = dialect.encoding.to_ascii_lowercase();
    let mut out = Vec::new();
    if enc_name == "utf-8" {
        if dialect.has_bom {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out.extend_from_slice(with_eol.as_bytes());
        return out;
    }

    let enc = match enc_name.as_str() {
        "gb18030" => GB18030,
        "shift_jis" | "shift-jis" => SHIFT_JIS,
        "euc-kr" | "euc_kr" => EUC_KR,
        "windows-1251" => WINDOWS_1251,
        "windows-1252" => WINDOWS_1252,
        _ => UTF_8,
    };
    let (encoded, _, _) = enc.encode(&with_eol);
    out.extend_from_slice(&encoded);
    out
}
