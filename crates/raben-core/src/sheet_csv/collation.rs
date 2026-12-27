//! Pure-Rust Tibetan (`bo`) root-letter collation without mutating source text (ADR-0012).
//!
//! Zero external ICU dependency keeps both native and `wasm32-unknown-unknown` builds tiny.
//! Orders syllables primarily by the 30 standard Tibetan consonants (`U+0F40..=U+0F6C`)
//! followed by vowel marks and subjoined letters, while ignoring tsheg (`U+0F0B`/`U+0F0C`)
//! for primary collation so source strings remain untouched on disk.

use std::cmp::Ordering;

/// Return a deterministic Tibetan root-letter collation rank for a codepoint.
fn tibetan_primary_rank(ch: char) -> Option<u16> {
    let cp = ch as u32;
    match cp {
        // Basic consonants: ka (ཀ U+0F40) .. a (ཨ U+0F68) + extended
        0x0F40..=0x0F6C => Some(100 + (cp - 0x0F40) as u16),
        // Subjoined consonants: mirror base consonant rank after primary letters
        0x0F90..=0x0FBC => Some(200 + (cp - 0x0F90) as u16),
        // Tibetan vowel signs: i, u, e, o
        0x0F71..=0x0F84 => Some(300 + (cp - 0x0F71) as u16),
        // Tibetan digits 0..9
        0x0F20..=0x0F29 => Some(40 + (cp - 0x0F20) as u16),
        // Tsheg / shad delimiters are ignored for primary letter ordering
        0x0F0B..=0x0F0E => None,
        _ => None,
    }
}

/// Compute a collation sort key without modifying or NFC-rewriting the source string.
pub fn tibetan_sort_key(text: &str) -> Vec<u32> {
    let mut key = Vec::with_capacity(text.len());
    let mut has_tibetan = false;
    for ch in text.chars() {
        let cp = ch as u32;
        if (0x0F00..=0x0FFF).contains(&cp) {
            has_tibetan = true;
            if let Some(rank) = tibetan_primary_rank(ch) {
                key.push(0x0001_0000 | (rank as u32));
            }
        } else {
            key.push(cp);
        }
    }
    if has_tibetan {
        // Tie-break deterministically by raw Unicode scalar values so identical primary
        // keys retain a stable, lossless total order without touching source text.
        key.push(0);
        for ch in text.chars() {
            key.push(ch as u32);
        }
    }
    key
}

/// Compare two strings using pure-Rust Tibetan root-letter collation (`bo`).
pub fn compare_tibetan_bo(a: &str, b: &str) -> Ordering {
    tibetan_sort_key(a).cmp(&tibetan_sort_key(b))
}

/// Sort rows in place by a target column index using either `"bo"` Tibetan collation
/// or standard Unicode lexical order.
pub fn sort_rows_with_collation(
    rows: &mut [Vec<String>],
    col_idx: usize,
    locale: &str,
    descending: bool,
) {
    let use_bo = locale.eq_ignore_ascii_case("bo") || locale.starts_with("bo-");
    rows.sort_by(|ra, rb| {
        let a = ra.get(col_idx).map(String::as_str).unwrap_or("");
        let b = rb.get(col_idx).map(String::as_str).unwrap_or("");
        let ord = if use_bo {
            compare_tibetan_bo(a, b)
        } else {
            a.cmp(b)
        };
        if descending { ord.reverse() } else { ord }
    });
}
