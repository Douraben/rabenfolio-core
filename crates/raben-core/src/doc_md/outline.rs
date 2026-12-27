//! Markdown AST outline extraction, Tibetan-safe slugging, LF-normalized
//! `section_sha` hashing, and bounded section slicing (`wasm32`-clean).

use std::collections::HashMap;

use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options, parse_document};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use crate::error::{ErrorCode, RabenError};

pub const MAX_SECTION_READ_BYTES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionInfo {
    pub section_id: String,
    pub level: u8,
    pub title: String,
    /// 1-based inclusive start line number.
    pub start_line: usize,
    /// 1-based inclusive end line number.
    pub end_line: usize,
    pub words: usize,
    pub estimated_tokens: usize,
    /// SHA-256 over UTF-8 text after `\r\n -> \n` normalization (`sha256:<hex>`).
    pub section_sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlineResult {
    pub sections: Vec<SectionInfo>,
    pub total_lines: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionSlice {
    pub section_id: String,
    pub content: String,
    pub offset: usize,
    pub total_bytes: usize,
    pub has_more: bool,
    pub section_sha: String,
}

/// Compute SHA-256 over UTF-8 bytes after `\r\n -> \n` normalization so hashes
/// stay identical across Windows CRLF and Unix LF checkouts.
pub fn lf_normalized_sha256(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let digest = Sha256::digest(normalized.as_bytes());
    let mut hex = String::with_capacity(7 + 64);
    hex.push_str("sha256:");
    for b in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// Build a GitHub-style slug with NFC applied ONLY to the slug side (never to body text),
/// preserving Unicode letters, combining marks (`\p{M}`), digits, and Tibetan tsheg `་`.
pub fn tibetan_safe_slug(title: &str) -> String {
    let mut out = String::new();
    for ch in title.nfc() {
        if ch.is_whitespace() || ch == '-' {
            if !out.ends_with('-') && !out.is_empty() {
                out.push('-');
            }
        } else if ch == '_' || ch == '\u{0F0B}' {
            out.push(ch);
        } else if ch.is_alphanumeric() || is_unicode_mark(ch) {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        }
    }
    out.trim_matches('-').to_string()
}

/// True for Unicode combining marks needed to keep Tibetan stacked syllables intact.
fn is_unicode_mark(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x0300..=0x036F
            | 0x0591..=0x05BD
            | 0x064B..=0x065F
            | 0x0900..=0x0903
            | 0x093A..=0x094F
            | 0x0F18..=0x0F19
            | 0x0F35
            | 0x0F37
            | 0x0F39
            | 0x0F3E..=0x0F3F
            | 0x0F71..=0x0F84
            | 0x0F86..=0x0F87
            | 0x0F8D..=0x0F97
            | 0x0F99..=0x0FBC
            | 0x0FC6
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

pub(crate) fn split_lines_keep_endings(content: &str) -> Vec<&str> {
    if content.is_empty() {
        return Vec::new();
    }
    content.split_inclusive('\n').collect()
}

pub(crate) fn find_frontmatter_end_line(lines: &[&str]) -> Option<usize> {
    let first = lines.first()?.trim_end_matches(['\r', '\n']);
    if first != "---" {
        return None;
    }
    for (idx, line) in lines.iter().enumerate().skip(1) {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == "---" || trimmed == "..." {
            return Some(idx + 1); // 1-based inclusive
        }
    }
    None
}

fn collect_plain_text<'a>(node: &'a AstNode<'a>, out: &mut String) {
    match &node.data.borrow().value {
        NodeValue::Text(t) => out.push_str(t),
        NodeValue::Code(c) => out.push_str(&c.literal),
        NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
        _ => {
            for child in node.children() {
                collect_plain_text(child, out);
            }
        }
    }
}

pub(crate) fn gfm_options() -> Options<'static> {
    let mut opts = Options::default();
    opts.extension.strikethrough = true;
    opts.extension.table = true;
    opts.extension.tasklist = true;
    opts.extension.footnotes = true;
    opts.extension.autolink = true;
    opts
}

/// Extract deterministic section outline (`@frontmatter`, `@preamble`, `h<lvl>:<slug>#<occ>`).
pub fn md_get_outline(content: &str) -> OutlineResult {
    let lines = split_lines_keep_endings(content);
    let total_lines = lines.len();
    if total_lines == 0 {
        return OutlineResult {
            sections: Vec::new(),
            total_lines: 0,
        };
    }

    let mut sections = Vec::new();
    let fm_end = find_frontmatter_end_line(&lines);
    if let Some(end_line) = fm_end {
        let body = lines[0..end_line].concat();
        sections.push(make_section(
            "@frontmatter",
            0,
            "Frontmatter",
            1,
            end_line,
            &body,
        ));
    }

    let body_start_idx = fm_end.unwrap_or(0);
    let body_text = lines[body_start_idx..].concat();

    let arena = Arena::new();
    let opts = gfm_options();
    let root = parse_document(&arena, &body_text, &opts);

    let mut headings: Vec<(u8, String, usize)> = Vec::new();
    for node in root.children() {
        let data = node.data.borrow();
        if let NodeValue::Heading(h) = &data.value {
            let mut title = String::new();
            for child in node.children() {
                collect_plain_text(child, &mut title);
            }
            // CommonMark (comrak) counts bare `\r` as a line break, whereas `split_lines_keep_endings`
            // splits on `\n` only. Clamp into `1..=total_lines` so malformed `\r\r\n` never panics.
            let abs_line = (body_start_idx + data.sourcepos.start.line).clamp(1, total_lines);
            headings.push((h.level, title.trim().to_string(), abs_line));
        }
    }

    if let Some(&(_, _, first_h_line)) = headings.first() {
        if first_h_line > body_start_idx + 1 {
            let pre_start = (body_start_idx + 1).min(total_lines);
            let pre_end = (first_h_line - 1).clamp(pre_start, total_lines);
            let pre_body = lines[pre_start - 1..pre_end].concat();
            if !pre_body.trim().is_empty() {
                sections.push(make_section(
                    "@preamble",
                    0,
                    "Preamble",
                    pre_start,
                    pre_end,
                    &pre_body,
                ));
            }
        }
    } else if !body_text.trim().is_empty() {
        sections.push(make_section(
            "@preamble",
            0,
            "Preamble",
            body_start_idx + 1,
            total_lines,
            &body_text,
        ));
    }

    let mut slug_counts: HashMap<String, usize> = HashMap::new();
    for (i, (level, title, start_line)) in headings.iter().enumerate() {
        let end_line = headings
            .iter()
            .skip(i + 1)
            .find(|(next_lvl, _, _)| *next_lvl <= *level)
            .map(|(_, _, next_line)| next_line.saturating_sub(1))
            .unwrap_or(total_lines)
            .max(*start_line);

        let slug = tibetan_safe_slug(title);
        let key = format!("h{level}:{slug}");
        let occ = slug_counts.entry(key.clone()).or_insert(0);
        let section_id = format!("{key}#{occ}");
        *occ += 1;

        let safe_start = (*start_line).clamp(1, total_lines);
        let safe_end = end_line.clamp(safe_start, total_lines);
        let slice_text = lines[safe_start - 1..safe_end].concat();
        sections.push(make_section(
            &section_id,
            *level,
            title,
            safe_start,
            safe_end,
            &slice_text,
        ));
    }

    OutlineResult {
        sections,
        total_lines,
    }
}

fn make_section(
    section_id: &str,
    level: u8,
    title: &str,
    start_line: usize,
    end_line: usize,
    text: &str,
) -> SectionInfo {
    let words = text.split_whitespace().count();
    // Conservative token heuristic across Latin, CJK, and Tibetan scripts.
    let estimated_tokens = text.chars().count().div_ceil(4);
    SectionInfo {
        section_id: section_id.to_string(),
        level,
        title: title.to_string(),
        start_line,
        end_line,
        words,
        estimated_tokens,
        section_sha: lf_normalized_sha256(text),
    }
}

/// Read a bounded UTF-8 slice of a section (hard-capped at `64 KB`).
pub fn md_read_section(
    content: &str,
    section_id: &str,
    offset: usize,
    max_bytes: usize,
) -> Result<SectionSlice, RabenError> {
    let outline = md_get_outline(content);
    let sec = outline
        .sections
        .iter()
        .find(|s| s.section_id == section_id)
        .ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_SECTION_NOT_FOUND,
                format!("section not found: {section_id}"),
            )
            .with_detail("section_id", section_id)
        })?;

    let lines = split_lines_keep_endings(content);
    let full = lines[sec.start_line - 1..sec.end_line].concat();
    let total_bytes = full.len();
    let cap = max_bytes.min(MAX_SECTION_READ_BYTES);

    let start = floor_char_boundary(&full, offset.min(total_bytes));
    let raw_end = start.saturating_add(cap).min(total_bytes);
    let end = floor_char_boundary(&full, raw_end);
    let has_more = end < total_bytes;

    Ok(SectionSlice {
        section_id: sec.section_id.clone(),
        content: full[start..end].to_string(),
        offset: start,
        total_bytes,
        has_more,
        section_sha: sec.section_sha.clone(),
    })
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}
