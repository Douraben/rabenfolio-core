//! Full single-file offline HTML delivery compiler with `raben-view` SVG charts,
//! `data-raben-cite` digital lineage, Frontmatter `params:`, dark-theme `lapis-sand`
//! paper remapping, §1.6 sanitization, and deterministic `--reproducible` /
//! `SOURCE_DATE_EPOCH` CSP nonces (Contract 03 §1.1–§1.6).

use std::collections::BTreeMap;

use comrak::{Options, markdown_to_html};

use crate::deck_html::sanitize::{scan_active_content, strip_scripts_for_preview};
use crate::error::{ErrorCode, RabenError, Warning};
use crate::pipeline::raben_view::{
    CitationEntry, ExpandedViewFragment, expand_raben_views_with_fragments,
};
use crate::sheet_csv::ScalarParam;
use crate::workspace::Workspace;

const EMBEDDED_TOKENS_CSS: &str = include_str!("./generated_tokens.css");

/// Three-slot header/footer text band (`page.header` / `page.footer`, Contract 03 §1.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageBand {
    pub left: Option<String>,
    pub center: Option<String>,
    pub right: Option<String>,
}

impl PageBand {
    pub fn is_empty(&self) -> bool {
        self.left.is_none() && self.center.is_none() && self.right.is_none()
    }
}

/// Parsed frontmatter metadata for document mode, header/footer primitives, and single logo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageChrome {
    pub mode: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub date: Option<String>,
    pub header: Option<PageBand>,
    pub footer: Option<PageBand>,
    pub logo: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct DeliveryHtmlOptions {
    pub theme_id: String,
    pub params: BTreeMap<String, ScalarParam>,
    pub reproducible: bool,
    pub strict: bool,
    /// `None` honors frontmatter `mode: slides`; `Some(true)` forces slide runtime.
    pub slides_mode: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct DeliveryHtmlResult {
    pub html: String,
    pub csp_nonce: String,
    pub reproducible: bool,
    pub citations: Vec<CitationEntry>,
    pub warnings: Vec<Warning>,
}

/// Pure-Rust standard Base64 encoder (zero extra crate dependency).
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Determine whether reproducible build mode is enabled via flag or `SOURCE_DATE_EPOCH`.
pub fn is_reproducible_mode(flag: bool) -> bool {
    flag || std::env::var_os("SOURCE_DATE_EPOCH").is_some()
}

/// Compute CSP nonce:
/// - Reproducible mode: `BLAKE3_keyed("raben-csp-nonce", inputs_digest)[0..16]` Base64.
/// - Default mode: 16 cryptographically random bytes via OS CSPRNG (`getrandom`).
pub fn compute_csp_nonce(inputs: &[u8], reproducible: bool) -> String {
    if is_reproducible_mode(reproducible) {
        let mut key = [0u8; 32];
        let tag = b"raben-csp-nonce";
        key[..tag.len()].copy_from_slice(tag);
        let hash = blake3::keyed_hash(&key, inputs);
        base64_encode(&hash.as_bytes()[..16])
    } else {
        let mut buf = [0u8; 16];
        getrandom::fill(&mut buf).expect("OS CSPRNG unavailable for CSP nonce");
        base64_encode(&buf)
    }
}

fn escape_html_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Strip YAML frontmatter from Markdown body without mutating body line endings.
fn strip_frontmatter(md: &str) -> &str {
    let Some(rest) = md
        .strip_prefix("---\n")
        .or_else(|| md.strip_prefix("---\r\n"))
    else {
        return md;
    };
    if let Some(idx) = rest.find("\n---\n") {
        &rest[idx + 5..]
    } else if let Some(idx) = rest.find("\r\n---\r\n") {
        &rest[idx + 7..]
    } else {
        md
    }
}

fn extract_frontmatter_str(md: &str) -> Option<&str> {
    let rest = md
        .strip_prefix("---\n")
        .or_else(|| md.strip_prefix("---\r\n"))?;
    let idx = rest.find("\n---\n").or_else(|| rest.find("\r\n---\r\n"))?;
    Some(&rest[..idx])
}

fn unquote_yaml_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parse `mode`, `title`, `author`, `date`, `page.header`, `page.footer`, and `page.logo`
/// from YAML frontmatter without pulling in an extra YAML crate.
pub fn parse_page_chrome(md: &str) -> PageChrome {
    let mut chrome = PageChrome::default();
    let Some(fm) = extract_frontmatter_str(md) else {
        return chrome;
    };

    let mut in_page = false;
    let mut page_indent: usize = 0;
    let mut current_band: Option<&'static str> = None;
    let mut band_indent: usize = 0;

    for raw_line in fm.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len() - raw_line.trim_start().len();

        if current_band.is_some() && indent <= band_indent {
            current_band = None;
        }
        if in_page && indent <= page_indent {
            in_page = false;
            current_band = None;
        }

        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();

        if let Some(band_name) = current_band {
            let band = match band_name {
                "header" => chrome.header.get_or_insert_with(PageBand::default),
                _ => chrome.footer.get_or_insert_with(PageBand::default),
            };
            let parsed = unquote_yaml_value(val);
            if !parsed.is_empty() {
                match key {
                    "left" => band.left = Some(parsed),
                    "center" => band.center = Some(parsed),
                    "right" => band.right = Some(parsed),
                    _ => {}
                }
            }
            continue;
        }

        if in_page {
            match key {
                "logo" if !val.is_empty() => {
                    chrome.logo = Some(unquote_yaml_value(val));
                }
                "header" => {
                    if val.is_empty() {
                        current_band = Some("header");
                        band_indent = indent;
                    } else {
                        chrome.header = Some(PageBand {
                            center: Some(unquote_yaml_value(val)),
                            ..Default::default()
                        });
                    }
                }
                "footer" => {
                    if val.is_empty() {
                        current_band = Some("footer");
                        band_indent = indent;
                    } else {
                        chrome.footer = Some(PageBand {
                            center: Some(unquote_yaml_value(val)),
                            ..Default::default()
                        });
                    }
                }
                _ => {}
            }
            continue;
        }

        match key {
            "mode" if !val.is_empty() => chrome.mode = Some(unquote_yaml_value(val)),
            "title" if !val.is_empty() => chrome.title = Some(unquote_yaml_value(val)),
            "author" if !val.is_empty() => chrome.author = Some(unquote_yaml_value(val)),
            "date" if !val.is_empty() => chrome.date = Some(unquote_yaml_value(val)),
            "page" if val.is_empty() => {
                in_page = true;
                page_indent = indent;
            }
            _ => {}
        }
    }

    chrome
}

fn substitute_chrome_vars(
    template: &str,
    chrome: &PageChrome,
    page: &str,
    total_pages: &str,
) -> String {
    template
        .replace("{{title}}", chrome.title.as_deref().unwrap_or("RabenFolio"))
        .replace("{{author}}", chrome.author.as_deref().unwrap_or(""))
        .replace("{{section}}", "")
        .replace("{{date}}", chrome.date.as_deref().unwrap_or(""))
        .replace("{{page}}", page)
        .replace("{{total_pages}}", total_pages)
}

fn resolve_logo_data_uri(ws: &Workspace, logo_rel: &str) -> Result<String, RabenError> {
    let resolved = ws.resolve_read(logo_rel)?;
    let raw = std::fs::read(resolved.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read page.logo '{logo_rel}': {e}"),
        )
    })?;
    let lower = logo_rel.to_ascii_lowercase();
    if lower.ends_with(".svg") {
        let svg_text = String::from_utf8_lossy(&raw);
        let mut sanitized = strip_scripts_for_preview(&svg_text);
        if let Some(pos) = sanitized.find("<meta http-equiv=\"Content-Security-Policy\"")
            && let Some(end) = sanitized[pos..].find('>')
        {
            sanitized.replace_range(pos..=pos + end, "");
        }
        return Ok(format!(
            "data:image/svg+xml;base64,{}",
            base64_encode(sanitized.as_bytes())
        ));
    }
    let mime = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        return Err(RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("unsupported page.logo image format: '{logo_rel}'"),
        ));
    };
    Ok(format!("data:{mime};base64,{}", base64_encode(&raw)))
}

fn render_band_html(band: &PageBand, chrome: &PageChrome, logo_uri: Option<&str>) -> String {
    let render_slot = |raw: Option<&String>| -> String {
        raw.map(|s| escape_html_attr(&substitute_chrome_vars(s, chrome, "1", "1")))
            .unwrap_or_default()
    };
    let logo_html = logo_uri
        .map(|u| format!(r#"<img class="rf-chrome-logo" src="{u}" alt="logo" /> "#))
        .unwrap_or_default();
    let left = render_slot(band.left.as_ref());
    let center = render_slot(band.center.as_ref());
    let right = render_slot(band.right.as_ref());
    format!(
        r#"<span class="rf-band-left">{logo_html}{left}</span><span class="rf-band-center">{center}</span><span class="rf-band-right">{right}</span>"#
    )
}

fn split_html_slides(body_html: &str) -> Vec<String> {
    let mut slides = Vec::new();
    let mut current = String::new();
    let mut rest = body_html;
    while let Some(pos) = rest.find("<hr") {
        let after_tag = &rest[pos..];
        let Some(end_rel) = after_tag.find('>') else {
            break;
        };
        let tag = &after_tag[..=end_rel];
        let tag_lower = tag.to_ascii_lowercase();
        if tag_lower == "<hr>" || tag_lower == "<hr/>" || tag_lower == "<hr />" {
            current.push_str(&rest[..pos]);
            let trimmed = current.trim().to_string();
            if !trimmed.is_empty() {
                slides.push(trimmed);
            }
            current.clear();
            rest = &after_tag[end_rel + 1..];
        } else {
            current.push_str(&rest[..pos + end_rel + 1]);
            rest = &after_tag[end_rel + 1..];
        }
    }
    current.push_str(rest);
    let trimmed = current.trim().to_string();
    if !trimmed.is_empty() {
        slides.push(trimmed);
    }
    if slides.is_empty() {
        slides.push(String::new());
    }
    slides
}

fn slides_css() -> &'static str {
    r#"
.rf-deck { max-width: none; padding: 0; }
.rf-slide {
  display: none;
  min-height: 100vh;
  box-sizing: border-box;
  padding: 3rem 4rem;
  flex-direction: column;
  justify-content: center;
}
.rf-slide.rf-active { display: flex; }
.rf-overview .rf-slide {
  display: flex;
  min-height: 180px;
  border: 1px solid var(--rf-border-subtle);
  border-radius: 8px;
  padding: 1rem;
  cursor: pointer;
}
.rf-overview {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 1rem;
  padding: 1.5rem;
}
.rf-blank-overlay {
  display: none;
  position: fixed;
  inset: 0;
  z-index: 900;
}
.rf-blank-overlay.rf-black { display: block; background: #000000; }
.rf-blank-overlay.rf-white { display: block; background: #ffffff; }
.rf-laser {
  display: none;
  position: fixed;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: #e11d48;
  box-shadow: 0 0 10px #e11d48;
  pointer-events: none;
  transform: translate(-50%, -50%);
  z-index: 950;
}
.rf-notes-drawer {
  display: none;
  position: fixed;
  inset-inline: 0;
  bottom: 0;
  padding: 0.75rem 1.5rem;
  background: var(--rf-bg-canvas);
  border-top: 1px solid var(--rf-border-subtle);
  font-size: 13px;
  z-index: 800;
}
.rf-notes-drawer.rf-open { display: block; }
@page { size: A4 landscape; margin: 12mm; }
@media print {
  .rf-slide { display: flex !important; min-height: auto; break-after: page; page-break-after: always; }
  .rf-blank-overlay, .rf-laser, .rf-notes-drawer { display: none !important; }
}
"#
}

fn slides_runtime_script(nonce: &str) -> String {
    format!(
        r#"<script nonce="{nonce}">
(function(){{
  var deck=document.querySelector('.rf-deck');
  var slides=Array.prototype.slice.call(document.querySelectorAll('.rf-slide'));
  var overlay=document.querySelector('.rf-blank-overlay');
  var laser=document.querySelector('.rf-laser');
  var notes=document.querySelector('.rf-notes-drawer');
  var idx=0,laserOn=false;
  function show(i){{
    if(!slides.length)return;
    idx=Math.max(0,Math.min(slides.length-1,i));
    slides.forEach(function(s,n){{s.classList.toggle('rf-active',n===idx);}});
  }}
  show(0);
  slides.forEach(function(s,n){{
    s.addEventListener('click',function(){{
      if(deck&&deck.classList.contains('rf-overview')){{deck.classList.remove('rf-overview');show(n);}}
    }});
  }});
  document.addEventListener('mousemove',function(e){{
    if(laserOn&&laser){{laser.style.left=e.clientX+'px';laser.style.top=e.clientY+'px';}}
  }});
  document.addEventListener('keydown',function(e){{
    var k=e.key;
    if(k==='ArrowRight'||k===' '||k==='PageDown'){{show(idx+1);e.preventDefault();}}
    else if(k==='ArrowLeft'||k==='PageUp'){{show(idx-1);e.preventDefault();}}
    else if(k==='Home'){{show(0);}}
    else if(k==='End'){{show(slides.length-1);}}
    else if(k==='b'||k==='B'){{if(overlay){{overlay.classList.remove('rf-white');overlay.classList.toggle('rf-black');}}}}
    else if(k==='w'||k==='W'){{if(overlay){{overlay.classList.remove('rf-black');overlay.classList.toggle('rf-white');}}}}
    else if(k==='g'||k==='G'){{if(deck){{deck.classList.toggle('rf-overview');}}}}
    else if(k==='l'||k==='L'){{laserOn=!laserOn;if(laser){{laser.style.display=laserOn?'block':'none';}}}}
    else if(k==='s'||k==='S'){{if(notes){{notes.classList.toggle('rf-open');}}}}
  }});
}})();
</script>"#
    )
}

/// Compile `MD + CSV` (`raben-view` / `{{raben: ...}}`) into a single offline HTML document
/// with `data-raben-cite` lineage, strict CSP with nonce, and deterministic reproducible output.
pub fn build_delivery_html(
    ws: &Workspace,
    md: &str,
    opts: &DeliveryHtmlOptions,
) -> Result<DeliveryHtmlResult, RabenError> {
    let noop = crate::NoopProvider;
    build_delivery_html_with_providers(ws, md, opts, &noop, &noop, &noop)
}

fn render_brand_cover_html(brand: &serde_json::Value, title_escaped: &str) -> String {
    let template = brand
        .get("cover_template")
        .and_then(|v| v.as_str())
        .unwrap_or("executive");
    let company = escape_html_attr(
        brand
            .get("company_name")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    let primary_logo = brand
        .get("primary_logo_data_uri")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("data:image/"))
        .map(escape_html_attr);
    let secondary_logo = brand
        .get("secondary_logo_data_uri")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("data:image/"))
        .map(escape_html_attr);

    let mut logos_html = String::new();
    if let Some(u) = primary_logo {
        logos_html.push_str(&format!(
            r#"<img class="rf-brand-logo-primary" src="{u}" alt="primary logo" />"#
        ));
    }
    if let Some(u) = secondary_logo {
        logos_html.push_str(&format!(
            r#"<img class="rf-brand-logo-secondary" src="{u}" alt="secondary logo" />"#
        ));
    }

    match template {
        "editorial" => format!(
            r#"<section class="rf-brand-cover rf-cover-editorial" data-cover-template="editorial"><div class="rf-cover-logos">{logos_html}</div><h1 class="rf-cover-title">{title_escaped}</h1><p class="rf-cover-company">{company}</p></section>"#
        ),
        "minimal" => format!(
            r#"<section class="rf-brand-cover rf-cover-minimal" data-cover-template="minimal"><div class="rf-cover-logos">{logos_html}</div><p class="rf-cover-company">{company}</p></section>"#
        ),
        "board" => format!(
            r#"<section class="rf-brand-cover rf-cover-board" data-cover-template="board"><div class="rf-cover-bar"></div><div class="rf-cover-logos">{logos_html}</div><h1 class="rf-cover-title">{title_escaped}</h1><p class="rf-cover-company">{company}</p></section>"#
        ),
        _ => format!(
            r#"<section class="rf-brand-cover rf-cover-executive" data-cover-template="executive"><div class="rf-cover-logos">{logos_html}</div><h1 class="rf-cover-title">{title_escaped}</h1><p class="rf-cover-company">{company}</p></section>"#
        ),
    }
}

/// Compile `MD + CSV` into an offline HTML document with optional host-injected
/// `ThemeProvider`, `BrandProvider`, and `DeliveryHook` (zero license checks in `raben-core`).
pub fn build_delivery_html_with_providers(
    ws: &Workspace,
    md: &str,
    opts: &DeliveryHtmlOptions,
    theme_provider: &dyn crate::ThemeProvider,
    brand_provider: &dyn crate::BrandProvider,
    delivery_hook: &dyn crate::DeliveryHook,
) -> Result<DeliveryHtmlResult, RabenError> {
    let theme_attr = if opts.theme_id.trim().is_empty() {
        "lapis-sand"
    } else {
        opts.theme_id.trim()
    };
    let safe_theme_attr = escape_html_attr(theme_attr);
    let export_ctx = crate::ExportContext {
        theme_id: theme_attr.to_string(),
        format: "html".to_string(),
    };
    let extra_theme_css = theme_provider
        .resolve_theme_css(theme_attr)
        .unwrap_or_default();
    let brand_json = brand_provider.resolve_brand_json(&export_ctx);

    let chrome = parse_page_chrome(md);
    let is_slides = opts
        .slides_mode
        .unwrap_or_else(|| chrome.mode.as_deref() == Some("slides"));
    let logo_uri = match chrome.logo.as_deref() {
        Some(path) => Some(resolve_logo_data_uri(ws, path)?),
        None => None,
    };

    let expanded =
        expand_raben_views_with_fragments(ws, md, theme_attr, &opts.params, opts.strict)?;
    let mut warnings = expanded.warnings;
    let citations = expanded.citations;
    let body_md = strip_frontmatter(&expanded.tokenized_markdown);

    let contains_bo = body_md
        .chars()
        .any(|c| ('\u{0F00}'..='\u{0FFF}').contains(&c));
    let html_lang = if contains_bo { "bo" } else { "en" };

    // Convert cross-engine landscape directives to semantic sections.
    let with_landscape = body_md
        .replace(
            "<!-- page: landscape -->",
            "\n\nRABEN_PAGE_LANDSCAPE_START\n\n",
        )
        .replace(
            "<!-- page: portrait -->",
            "\n\nRABEN_PAGE_LANDSCAPE_END\n\n",
        );

    let mut cm_opts = Options::default();
    cm_opts.extension.strikethrough = true;
    cm_opts.extension.table = true;
    cm_opts.extension.tasklist = true;
    cm_opts.extension.footnotes = true;
    cm_opts.extension.autolink = true;
    cm_opts.render.r#unsafe = false;

    let raw_html = markdown_to_html(&with_landscape, &cm_opts);
    warnings.extend(scan_active_content(&raw_html));
    let mut safe_body = strip_scripts_for_preview(&raw_html);
    if let Some(pos) = safe_body.find("<meta http-equiv=\"Content-Security-Policy\"")
        && let Some(end) = safe_body[pos..].find('>')
    {
        safe_body.replace_range(pos..=pos + end, "");
    }

    // Only restore trusted compiler-generated fragments keyed by unguessable tokens;
    // any raw `<figure class="rf-view"><script>...` typed by an attacker in Markdown was
    // escaped by comrak and stripped by `strip_scripts_for_preview`.
    for (token, frag) in &expanded.fragments {
        let html = match frag {
            ExpandedViewFragment::Block { html, .. }
            | ExpandedViewFragment::Inline { html, .. }
            | ExpandedViewFragment::Error { html, .. } => html,
        };
        safe_body = safe_body.replace(&format!("<p>{token}</p>"), html);
        safe_body = safe_body.replace(token, html);
    }
    safe_body = safe_body
        .replace(
            "<p>RABEN_PAGE_LANDSCAPE_START</p>",
            r#"<section class="rf-page-landscape">"#,
        )
        .replace("<p>RABEN_PAGE_LANDSCAPE_END</p>", "</section>");

    let reproducible = is_reproducible_mode(opts.reproducible);
    let mut nonce_inputs = Vec::with_capacity(safe_body.len() + 64);
    nonce_inputs.extend_from_slice(theme_attr.as_bytes());
    nonce_inputs.extend_from_slice(safe_body.as_bytes());
    for c in &citations {
        nonce_inputs.extend_from_slice(c.cite_attr.as_bytes());
    }
    let csp_nonce = compute_csp_nonce(&nonce_inputs, reproducible);
    let csp = format!(
        "default-src 'none'; img-src data: blob:; style-src 'unsafe-inline'; font-src data:; script-src 'nonce-{csp_nonce}'"
    );

    let title_text = escape_html_attr(chrome.title.as_deref().unwrap_or("RabenFolio Report"));
    let header_html = if let Some(ref h) = chrome.header {
        format!(
            r#"<header class="rf-page-header">{}</header>"#,
            render_band_html(h, &chrome, logo_uri.as_deref())
        )
    } else if let Some(ref uri) = logo_uri {
        format!(
            r#"<header class="rf-page-header"><span class="rf-band-left"><img class="rf-chrome-logo" src="{uri}" alt="logo" /></span><span class="rf-band-center"></span><span class="rf-band-right"></span></header>"#
        )
    } else {
        String::new()
    };
    let footer_html = if let Some(ref f) = chrome.footer {
        format!(
            r#"<footer class="rf-page-footer">{}</footer>"#,
            render_band_html(f, &chrome, None)
        )
    } else {
        String::new()
    };
    let chrome_css = if !header_html.is_empty() || !footer_html.is_empty() {
        ".rf-page-header, .rf-page-footer { display: flex; justify-content: space-between; align-items: center; gap: 1rem; font-size: 12px; color: var(--rf-text-muted); }\n.rf-page-header { border-bottom: 1px solid var(--rf-border-subtle); padding-bottom: 0.5rem; margin-bottom: 1rem; }\n.rf-page-footer { border-top: 1px solid var(--rf-border-subtle); padding-top: 0.5rem; margin-top: 1.5rem; }\n.rf-chrome-logo { height: 20px; width: auto; vertical-align: middle; }\n"
    } else {
        ""
    };

    let (main_class, main_inner, extra_css, runtime_tail) = if is_slides {
        let slides = split_html_slides(&safe_body);
        let mut inner = String::new();
        for (i, s) in slides.iter().enumerate() {
            let active = if i == 0 { " rf-active" } else { "" };
            inner.push_str(&format!(
                r#"<section class="rf-slide{active}" data-slide-index="{i}">{s}</section>"#
            ));
        }
        let tail = format!(
            r#"<div class="rf-blank-overlay" aria-hidden="true"></div>
<div class="rf-laser" aria-hidden="true"></div>
<aside class="rf-notes-drawer" aria-label="Speaker Notes">Speaker notes panel (press S to toggle).</aside>
{}"#,
            slides_runtime_script(&csp_nonce)
        );
        ("rf-deck", inner, slides_css(), tail)
    } else {
        ("rf-doc", safe_body, "", String::new())
    };

    let mut brand_css = String::new();
    let mut brand_cover_html = String::new();
    let mut legal_footer_html = String::new();
    let mut watermark_html = String::new();
    if let Some(ref brand) = brand_json {
        if let Some(accent) = brand.get("accent").and_then(|v| v.as_str())
            && accent.starts_with('#')
            && accent.len() <= 9
        {
            brand_css.push_str(&format!(
                ":root {{ --rf-accent: {}; }}\n",
                escape_html_attr(accent)
            ));
        }
        if let Some(accent_text) = brand.get("accent_text").and_then(|v| v.as_str())
            && accent_text.starts_with('#')
            && accent_text.len() <= 9
        {
            brand_css.push_str(&format!(
                ":root {{ --rf-accent-text: {}; }}\n",
                escape_html_attr(accent_text)
            ));
        }
        if brand.get("cover_template").is_some()
            || brand.get("primary_logo_data_uri").is_some()
            || brand.get("company_name").is_some()
        {
            brand_cover_html = render_brand_cover_html(brand, &title_text);
            brand_css.push_str(
                ".rf-brand-cover { padding: 1.5rem 0; margin-bottom: 1.5rem; border-bottom: 2px solid var(--rf-accent); }\n.rf-cover-logos { display: flex; gap: 1rem; align-items: center; margin-bottom: 0.75rem; }\n.rf-cover-logos img { max-height: 32px; width: auto; }\n.rf-cover-bar { height: 6px; background: var(--rf-accent); margin-bottom: 1rem; border-radius: 3px; }\n",
            );
        }
        if let Some(legal) = brand.get("legal_footer").and_then(|v| v.as_str())
            && !legal.trim().is_empty()
        {
            legal_footer_html = format!(
                r#"<div class="rf-legal-footer">{}</div>"#,
                escape_html_attr(legal)
            );
            brand_css.push_str(
                ".rf-legal-footer { font-size: 12px; color: var(--rf-text-muted); margin-top: 1rem; padding-top: 0.5rem; border-top: 1px dashed var(--rf-border-subtle); }\n",
            );
        }
        if let Some(wm) = brand.get("watermark_text").and_then(|v| v.as_str())
            && !wm.trim().is_empty()
        {
            watermark_html = format!(
                r#"<div class="rf-watermark" aria-hidden="true">{}</div>"#,
                escape_html_attr(wm)
            );
            brand_css.push_str(
                ".rf-watermark { position: fixed; inset: 0; display: grid; place-items: center; pointer-events: none; font-size: 3rem; font-weight: 700; opacity: 0.08; transform: rotate(-28deg); color: var(--rf-text-primary); }\n",
            );
        }
    }

    let html = format!(
        r#"<!doctype html>
<html lang="{html_lang}" data-rf-theme="{safe_theme_attr}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="{csp}">
<title>{title_text}</title>
<style>
{EMBEDDED_TOKENS_CSS}
body {{
  margin: 0 auto;
  max-width: 820px;
  padding: 2rem 1.5rem;
  background: var(--rf-bg-canvas);
  color: var(--rf-text-primary);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans Tibetan", sans-serif;
  line-height: 1.7;
}}
table {{ border-collapse: collapse; width: 100%; margin: 1rem 0; font-variant-numeric: tabular-nums; }}
th, td {{ border: 1px solid var(--rf-border-subtle); padding: 0.45rem 0.65rem; text-align: start; }}
figure.rf-view {{ margin: 1.25rem 0; padding: 0.75rem; border: 1px solid var(--rf-border-subtle); border-radius: 6px; }}
.rf-kpi-label {{ font-size: 12px; color: var(--rf-text-muted); }}
.rf-kpi-value {{ font-size: 1.75rem; font-weight: 700; color: var(--rf-text-primary); }}
.rf-page-landscape {{ break-before: page; }}
@page landscape {{ size: A4 landscape; }}
{chrome_css}{extra_css}{extra_theme_css}{brand_css}</style>
</head>
<body>
{watermark_html}{header_html}{brand_cover_html}<main class="{main_class}">
{main_inner}
</main>{footer_html}{legal_footer_html}
{runtime_tail}</body>
</html>
"#
    );

    delivery_hook.after_export(
        &export_ctx,
        chrome.title.as_deref().unwrap_or("delivery.html"),
    );

    Ok(DeliveryHtmlResult {
        html,
        csp_nonce,
        reproducible,
        citations,
        warnings,
    })
}
