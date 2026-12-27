//! Deck HTML semantic DOM inspection, targeted patching, and preview sanitization.

pub mod sanitize;

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RabenError, Warning};
pub use sanitize::{STRICT_PREVIEW_CSP, scan_active_content, strip_scripts_for_preview};

pub const MAX_DOM_DEPTH: usize = 6;
pub const MAX_DOM_NODES: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomNodeSummary {
    pub tag: String,
    pub block_id: Option<String>,
    pub id: Option<String>,
    pub depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomSummary {
    pub nodes: Vec<DomNodeSummary>,
    pub block_ids: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum HtmlTarget {
    BlockId(String),
    CssSelector(String),
}

/// Produce a bounded semantic DOM summary (hard cap depth `6` / `400` nodes).
pub fn html_inspect_dom(html: &str, selector: Option<&str>, max_depth: usize) -> DomSummary {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    static BLOCK_RE: OnceLock<Regex> = OnceLock::new();
    static ID_RE: OnceLock<Regex> = OnceLock::new();

    let tag_re =
        TAG_RE.get_or_init(|| Regex::new(r"(?is)<\s*(/?)([a-z][a-z0-9-]*)\b([^>]*)>").unwrap());
    let block_re = BLOCK_RE
        .get_or_init(|| Regex::new(r#"(?is)\bdata-raben-block\s*=\s*["']([^"']+)["']"#).unwrap());
    let id_re = ID_RE.get_or_init(|| Regex::new(r#"(?is)\bid\s*=\s*["']([^"']+)["']"#).unwrap());

    let depth_cap = max_depth.min(MAX_DOM_DEPTH);
    let sel_filter = selector.map(|s| s.trim().to_ascii_lowercase());
    let mut nodes = Vec::new();
    let mut block_ids = Vec::new();
    let mut depth = 0usize;
    let mut truncated = false;

    let void_tags = [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ];

    for cap in tag_re.captures_iter(html) {
        let is_close = !cap[1].is_empty();
        let tag = cap[2].to_ascii_lowercase();
        let attrs = &cap[3];
        let self_closing = attrs.trim_end().ends_with('/') || void_tags.contains(&tag.as_str());

        if is_close {
            depth = depth.saturating_sub(1);
            continue;
        }

        if depth <= depth_cap {
            let block_id = block_re.captures(attrs).map(|c| c[1].to_string());
            let id = id_re.captures(attrs).map(|c| c[1].to_string());
            if let Some(ref bid) = block_id
                && !block_ids.contains(bid)
            {
                block_ids.push(bid.clone());
            }
            let matches_filter = match &sel_filter {
                None => true,
                Some(f) if f.starts_with('#') => id.as_deref() == Some(&f[1..]),
                Some(f) => tag == *f,
            };
            if matches_filter {
                if nodes.len() >= MAX_DOM_NODES {
                    truncated = true;
                    break;
                }
                nodes.push(DomNodeSummary {
                    tag: tag.clone(),
                    block_id,
                    id,
                    depth,
                });
            }
        }

        if !self_closing {
            depth += 1;
        }
    }

    DomSummary {
        nodes,
        block_ids,
        truncated,
    }
}

/// Replace the inner HTML of a targeted `data-raben-block` or simple `#id` / tag node.
pub fn html_apply_patch(
    html: &str,
    target: &HtmlTarget,
    fragment: &str,
) -> Result<(String, Vec<Warning>), RabenError> {
    let warnings = scan_active_content(fragment);
    let open_pattern = match target {
        HtmlTarget::BlockId(bid) => format!(
            r#"(?is)<\s*([a-z][a-z0-9-]*)\b[^>]*\bdata-raben-block\s*=\s*["']{}["'][^>]*>"#,
            regex::escape(bid)
        ),
        HtmlTarget::CssSelector(sel) => {
            let s = sel.trim();
            if let Some(id) = s.strip_prefix('#') {
                format!(
                    r#"(?is)<\s*([a-z][a-z0-9-]*)\b[^>]*\bid\s*=\s*["']{}["'][^>]*>"#,
                    regex::escape(id)
                )
            } else {
                format!(r#"(?is)<\s*({})\b[^>]*>"#, regex::escape(s))
            }
        }
    };

    let open_re = Regex::new(&open_pattern).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_SECTION_NOT_FOUND,
            format!("invalid HTML target selector: {e}"),
        )
    })?;
    let Some(caps) = open_re.captures(html) else {
        return Err(RabenError::new(
            ErrorCode::ERR_SECTION_NOT_FOUND,
            format!("HTML patch target not found: {target:?}"),
        ));
    };
    let open_match = caps.get(0).unwrap();
    let tag_name = caps[1].to_ascii_lowercase();
    let inner_start = open_match.end();

    // Scan forward counting nested same-name open/close tags so nested blocks stay intact.
    let pair_re = Regex::new(&format!(
        r"(?is)<\s*(/?){}\b([^>]*)>",
        regex::escape(&tag_name)
    ))
    .unwrap();
    let mut depth = 1usize;
    let mut inner_end: Option<usize> = None;
    for m in pair_re.captures_iter(&html[inner_start..]) {
        let full = m.get(0).unwrap();
        let is_close = !m[1].is_empty();
        let self_close = m[2].trim_end().ends_with('/');
        if is_close {
            depth -= 1;
            if depth == 0 {
                inner_end = Some(inner_start + full.start());
                break;
            }
        } else if !self_close {
            depth += 1;
        }
    }
    let inner_end = inner_end.ok_or_else(|| {
        RabenError::new(
            ErrorCode::ERR_SECTION_NOT_FOUND,
            format!("unclosed HTML element <{tag_name}> for target {target:?}"),
        )
    })?;

    let mut updated = String::with_capacity(html.len() + fragment.len());
    updated.push_str(&html[..inner_start]);
    updated.push_str(fragment);
    updated.push_str(&html[inner_end..]);

    Ok((updated, warnings))
}
