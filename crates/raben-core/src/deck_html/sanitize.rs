//! Active-content scanner and unconditional zero-script HTML preview sanitizer
//! (Contract 02 §6, Contract 03 §1.6, ADR-0010).

use std::sync::OnceLock;

use regex::Regex;

use crate::error::{Warning, WarningCode};

pub const STRICT_PREVIEW_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src data:;";

/// Scan HTML for scripts, frames, foreignObject, inline event handlers, javascript:
/// URLs, external stylesheets, or external CSS `url(...)`, returning `W_ACTIVE_CONTENT`.
pub fn scan_active_content(html: &str) -> Vec<Warning> {
    static ACTIVE_RE: OnceLock<Regex> = OnceLock::new();
    let re = ACTIVE_RE.get_or_init(|| {
        Regex::new(
            r#"(?is)<\s*(?:script|iframe|object|embed|foreignObject)\b|\bon[a-z]+\s*=|javascript\s*:|data\s*:\s*text/html|<\s*use\b[^>]*(?:xlink:)?href\s*=\s*["']?(?:https?:|//)|<\s*link\b[^>]*href\s*=\s*["']?(?:https?:|//)|url\s*\(\s*["']?(?:https?:|file:|//)"#,
        )
        .unwrap()
    });
    let count = re.find_iter(html).count();
    if count == 0 {
        return Vec::new();
    }
    vec![
        Warning::new(
            WarningCode::W_ACTIVE_CONTENT,
            format!("detected {count} active-content or external resource construct(s) in HTML"),
        )
        .with_detail("matches", count),
    ]
}

/// Unconditionally strip active content and inject `default-src 'none'` CSP `<meta>`.
///
/// Used by `raben://changeset/{id}/preview/{op_id}` even if the staged blob was built
/// with `--allow-scripts`.
pub fn strip_scripts_for_preview(html: &str) -> String {
    static SCRIPT_BLOCK: OnceLock<Regex> = OnceLock::new();
    static SCRIPT_UNCLOSED: OnceLock<Regex> = OnceLock::new();
    static FOREIGN_OBJ: OnceLock<Regex> = OnceLock::new();
    static EMBED_BLOCK: OnceLock<Regex> = OnceLock::new();
    static EMBED_VOID: OnceLock<Regex> = OnceLock::new();
    static EXT_USE: OnceLock<Regex> = OnceLock::new();
    static EXT_LINK: OnceLock<Regex> = OnceLock::new();
    static ON_ATTR: OnceLock<Regex> = OnceLock::new();
    static JS_URL: OnceLock<Regex> = OnceLock::new();
    static DATA_HTML_URL: OnceLock<Regex> = OnceLock::new();
    static CSS_EXT_URL: OnceLock<Regex> = OnceLock::new();
    static EXISTING_CSP: OnceLock<Regex> = OnceLock::new();
    static HEAD_TAG: OnceLock<Regex> = OnceLock::new();

    let script_re = SCRIPT_BLOCK
        .get_or_init(|| Regex::new(r"(?is)<\s*script\b[^>]*>.*?<\s*/\s*script\s*>").unwrap());
    let script_unclosed_re =
        SCRIPT_UNCLOSED.get_or_init(|| Regex::new(r"(?is)<\s*script\b.*$").unwrap());
    let foreign_re = FOREIGN_OBJ.get_or_init(|| {
        Regex::new(r"(?is)<\s*foreignObject\b[^>]*>.*?<\s*/\s*foreignObject\s*>").unwrap()
    });
    let embed_block_re = EMBED_BLOCK.get_or_init(|| {
        Regex::new(r"(?is)<\s*(iframe|object)\b[^>]*>.*?<\s*/\s*(?:iframe|object)\s*>").unwrap()
    });
    let embed_void_re = EMBED_VOID
        .get_or_init(|| Regex::new(r"(?is)<\s*(?:iframe|object|embed)\b[^>]*/?>").unwrap());
    let ext_use_re = EXT_USE.get_or_init(|| {
        Regex::new(
            r#"(?is)<\s*use\b[^>]*(?:xlink:)?href\s*=\s*["']?(?:https?:|//)[^>]*(?:/?>|>\s*<\s*/\s*use\s*>)"#,
        )
        .unwrap()
    });
    let ext_link_re = EXT_LINK.get_or_init(|| {
        Regex::new(r#"(?is)<\s*link\b[^>]*href\s*=\s*["']?(?:https?:|//)[^>]*/?>"#).unwrap()
    });
    let on_attr_re = ON_ATTR.get_or_init(|| {
        Regex::new(r#"(?is)\s+\bon[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#).unwrap()
    });
    let js_url_re = JS_URL.get_or_init(|| Regex::new(r"(?is)javascript\s*:").unwrap());
    let data_html_re =
        DATA_HTML_URL.get_or_init(|| Regex::new(r"(?is)data\s*:\s*text/html").unwrap());
    let css_url_re = CSS_EXT_URL
        .get_or_init(|| Regex::new(r#"(?is)url\s*\(\s*["']?(?:https?:|file:|//)[^)]*\)"#).unwrap());
    let existing_csp_re = EXISTING_CSP.get_or_init(|| {
        Regex::new(r#"(?is)<\s*meta\b[^>]*http-equiv\s*=\s*["']Content-Security-Policy["'][^>]*>"#)
            .unwrap()
    });
    let head_re = HEAD_TAG.get_or_init(|| Regex::new(r"(?is)<\s*head\b[^>]*>").unwrap());

    let mut s = script_re.replace_all(html, "").into_owned();
    s = script_unclosed_re.replace_all(&s, "").into_owned();
    s = foreign_re.replace_all(&s, "").into_owned();
    s = embed_block_re.replace_all(&s, "").into_owned();
    s = embed_void_re.replace_all(&s, "").into_owned();
    s = ext_use_re.replace_all(&s, "").into_owned();
    s = ext_link_re.replace_all(&s, "").into_owned();
    s = on_attr_re.replace_all(&s, "").into_owned();
    s = js_url_re.replace_all(&s, "blocked:").into_owned();
    s = data_html_re.replace_all(&s, "blocked:").into_owned();
    s = css_url_re.replace_all(&s, "none").into_owned();
    s = existing_csp_re.replace_all(&s, "").into_owned();

    let csp_meta =
        format!(r#"<meta http-equiv="Content-Security-Policy" content="{STRICT_PREVIEW_CSP}">"#);
    if let Some(m) = head_re.find(&s) {
        s.insert_str(m.end(), &csp_meta);
        s
    } else {
        format!("{csp_meta}{s}")
    }
}
