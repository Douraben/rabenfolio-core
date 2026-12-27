//! `raben-view` & inline `{{raben: ...}}` compiler with pure-Rust responsive SVG charts
//! (`table`, `chart:bar`, `chart:line`, `chart:pie`, `kpi`), Frontmatter `$param` AST binding,
//! WCAG `<title>`/`<desc>` accessibility, dark-theme `lapis-sand` remapping, and
//! `data-raben-cite` digital lineage (Contract 03 §1.2–§1.3).

use std::collections::BTreeMap;

use regex::Regex;

use crate::error::{ErrorCode, RabenError, Warning};
use crate::pipeline::lineage::{compute_lf_source_sha12, format_data_raben_cite};
use crate::sheet_csv::{AnalysisEngine, PolarsAnalysisEngine, ScalarParam, SqlQueryResult};
use crate::workspace::Workspace;

const DARK_THEMES: &[&str] = &["black-thangka"];

/// Parsed specification from a fenced ```` ```raben-view ```` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RabenViewSpec {
    pub source: String,
    pub sql: String,
    pub render: String,
    pub title: Option<String>,
}

/// Lineage entry recorded whenever a `raben-view` or `{{raben: ...}}` block resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitationEntry {
    pub cite_attr: String,
    pub source_path: String,
    pub source_sha12: String,
    pub sql: String,
    pub row_count: usize,
}

/// Pre-resolved fragment inserted into HTML/Typst outputs strictly via opaque token
/// substitution after sanitization (prevents raw-HTML bypass in user Markdown).
#[derive(Debug, Clone)]
pub enum ExpandedViewFragment {
    Block {
        html: String,
        spec: RabenViewSpec,
        result: SqlQueryResult,
        cite_attr: String,
    },
    Inline {
        html: String,
        formatted_text: String,
        cite_attr: String,
    },
    Error {
        html: String,
        code: String,
        message: String,
    },
}

/// Output of `expand_raben_views_with_fragments`.
#[derive(Debug, Clone)]
pub struct ExpandedMarkdown {
    pub tokenized_markdown: String,
    /// Ordered opaque token -> trusted generated fragment.
    pub fragments: Vec<(String, ExpandedViewFragment)>,
    pub citations: Vec<CitationEntry>,
    pub warnings: Vec<Warning>,
}

fn is_dark_theme(theme_id: &str) -> bool {
    DARK_THEMES
        .iter()
        .any(|t| t.eq_ignore_ascii_case(theme_id.trim()))
}

fn strip_matching_quotes(val: &str) -> &str {
    let t = val.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

/// Parse simple YAML `params:` block from Markdown Frontmatter into typed `ScalarParam`s.
pub fn parse_frontmatter_params(md: &str) -> BTreeMap<String, ScalarParam> {
    let mut params = BTreeMap::new();
    let Some(rest) = md
        .strip_prefix("---\n")
        .or_else(|| md.strip_prefix("---\r\n"))
    else {
        return params;
    };
    let Some(end) = rest.find("\n---").or_else(|| rest.find("\r\n---")) else {
        return params;
    };
    let fm = &rest[..end];
    let mut in_params = false;
    for line in fm.lines() {
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_params = line.trim() == "params:";
            continue;
        }
        if in_params && let Some((k, v)) = line.trim().split_once(':') {
            let key = k.trim();
            let raw = v.trim();
            if key.is_empty() || raw.is_empty() {
                continue;
            }
            let cleaned = strip_matching_quotes(raw.split('#').next().unwrap_or("").trim());
            let val = if let Ok(i) = cleaned.parse::<i64>() {
                ScalarParam::Int(i)
            } else if let Ok(f) = cleaned.parse::<f64>() {
                ScalarParam::Float(f)
            } else if cleaned.eq_ignore_ascii_case("true") {
                ScalarParam::Bool(true)
            } else if cleaned.eq_ignore_ascii_case("false") {
                ScalarParam::Bool(false)
            } else {
                ScalarParam::String(cleaned.to_string())
            };
            params.insert(key.to_string(), val);
        }
    }
    params
}

/// Parse a `raben-view` fenced code block body (`key: value` lines).
pub fn parse_raben_view_spec(body: &str) -> Result<RabenViewSpec, RabenError> {
    let mut source = None;
    let mut sql = None;
    let mut render = "table".to_string();
    let mut title = None;

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = strip_matching_quotes(v);
        match key.as_str() {
            "source" => source = Some(val.to_string()),
            "sql" => sql = Some(val.to_string()),
            "render" => render = val.split('#').next().unwrap_or("table").trim().to_string(),
            "title" => title = Some(val.to_string()),
            _ => {}
        }
    }

    let source = source.ok_or_else(|| {
        RabenError::new(
            ErrorCode::ERR_SQL_SYNTAX,
            "raben-view missing 'source:' field",
        )
    })?;
    let sql = sql.ok_or_else(|| {
        RabenError::new(ErrorCode::ERR_SQL_SYNTAX, "raben-view missing 'sql:' field")
    })?;

    Ok(RabenViewSpec {
        source,
        sql,
        render,
        title,
    })
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn format_metric(raw: &str, fmt_hint: Option<&str>) -> String {
    let Some(hint) = fmt_hint else {
        return raw.to_string();
    };
    if let Some(currency) = hint.strip_prefix("currency:")
        && let Ok(n) = raw.parse::<f64>()
    {
        let sym = match currency.to_ascii_uppercase().as_str() {
            "USD" => "$",
            "EUR" => "€",
            "GBP" => "£",
            "JPY" | "CNY" => "¥",
            _ => "",
        };
        return format!("{sym}{n:.2}");
    }
    if hint == "percent"
        && let Ok(n) = raw.parse::<f64>()
    {
        return format!("{:.1}%", n * 100.0);
    }
    raw.to_string()
}

fn execute_view_query(
    ws: &Workspace,
    source_rel: &str,
    sql: &str,
    params: &BTreeMap<String, ScalarParam>,
    limit: usize,
) -> Result<(SqlQueryResult, String, String), RabenError> {
    let resolved = ws.resolve_read(source_rel)?;
    let raw_bytes = std::fs::read(resolved.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read view source {source_rel}: {e}"),
        )
    })?;
    let sha12 = compute_lf_source_sha12(&raw_bytes);
    let res = PolarsAnalysisEngine.query_sql(
        resolved.as_path(),
        &BTreeMap::new(),
        sql,
        params,
        limit,
        ws.config().pipeline.sql_timeout_ms,
    )?;
    let cite = format_data_raben_cite(source_rel, sql, &sha12);
    Ok((res, sha12, cite))
}

/// Render a `SqlQueryResult` as accessible pure-Rust HTML/SVG wrapped with `data-raben-cite`.
pub fn render_view_html(
    spec: &RabenViewSpec,
    res: &SqlQueryResult,
    cite_attr: &str,
    theme_id: &str,
) -> String {
    render_view_html_with_uid(spec, res, cite_attr, theme_id, 0)
}

fn render_view_html_with_uid(
    spec: &RabenViewSpec,
    res: &SqlQueryResult,
    cite_attr: &str,
    theme_id: &str,
    uid: usize,
) -> String {
    // Remap dark-theme paper charts & semantic tables to `lapis-sand` (Contract 03 §1.2).
    let theme_override = if is_dark_theme(theme_id) {
        r#" data-rf-theme="lapis-sand""#
    } else {
        ""
    };
    let title_text = spec
        .title
        .clone()
        .unwrap_or_else(|| format!("View: {}", spec.source));
    let safe_title = escape_xml(&title_text);
    let safe_cite = escape_xml(cite_attr);

    let body = match spec.render.as_str() {
        "kpi" => {
            let val = res
                .rows
                .first()
                .and_then(|r| r.first())
                .map(String::as_str)
                .unwrap_or("—");
            format!(
                r#"<div class="rf-kpi-card"><div class="rf-kpi-label">{safe_title}</div><div class="rf-kpi-value" style="font-variant-numeric:tabular-nums">{val}</div></div>"#,
                val = escape_xml(val)
            )
        }
        "chart:bar" => render_bar_svg(&title_text, res, uid),
        "chart:line" => render_line_svg(&title_text, res, uid),
        "chart:pie" => render_pie_svg(&title_text, res, uid),
        _ => render_table_html(&title_text, res),
    };

    format!(
        r#"<figure class="rf-view"{theme_override} data-raben-cite="{safe_cite}">{body}</figure>"#
    )
}

fn render_table_html(title: &str, res: &SqlQueryResult) -> String {
    let mut out = format!(
        "<figcaption>{}</figcaption><table><thead><tr>",
        escape_xml(title)
    );
    for col in &res.columns {
        out.push_str(&format!("<th>{}</th>", escape_xml(col)));
    }
    out.push_str("</tr></thead><tbody>");
    for row in &res.rows {
        out.push_str("<tr>");
        for cell in row {
            out.push_str(&format!(
                r#"<td style="font-variant-numeric:tabular-nums">{}</td>"#,
                escape_xml(cell)
            ));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
    if res.truncated {
        out.push_str(&format!(
            "<p class=\"rf-truncated\">Showing {} of {} rows</p>",
            res.rows.len(),
            res.total_rows
        ));
    }
    out
}

fn extract_series_points(res: &SqlQueryResult) -> Vec<(String, f64)> {
    res.rows
        .iter()
        .filter_map(|row| {
            let label = row.first()?.clone();
            let val = row.get(1)?.parse::<f64>().ok()?;
            if val.is_finite() {
                Some((label, val))
            } else {
                None
            }
        })
        .collect()
}

fn render_bar_svg(title: &str, res: &SqlQueryResult, uid: usize) -> String {
    let pts = extract_series_points(res);
    let max_v = pts
        .iter()
        .map(|(_, v)| v.abs())
        .fold(0.0f64, f64::max)
        .max(1.0);
    let desc = pts
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    let w = 520.0f64;
    let h = 240.0f64;
    let pad_l = 48.0f64;
    let pad_b = 42.0f64;
    let chart_w = w - pad_l - 20.0;
    let chart_h = h - 36.0 - pad_b;
    let count = pts.len().max(1) as f64;
    let bar_w = (chart_w / count) * 0.65;
    let gap = (chart_w / count) * 0.35;

    let mut rects = String::new();
    for (i, (label, val)) in pts.iter().enumerate() {
        let bh = (val.abs() / max_v) * chart_h;
        let x = pad_l + (i as f64) * (bar_w + gap) + gap / 2.0;
        let y = 30.0 + (chart_h - bh);
        let color_idx = (i % 6) + 1;
        rects.push_str(&format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{bar_w:.1}" height="{bh:.1}" fill="var(--rf-chart-{color_idx})"><title>{}: {val}</title></rect><text x="{:.1}" y="{:.1}" font-size="12" text-anchor="middle" fill="var(--rf-text-primary)">{}</text>"#,
            escape_xml(label),
            x + bar_w / 2.0,
            h - 14.0,
            escape_xml(label)
        ));
    }

    let tid = format!("rf-t-bar-{uid}");
    let did = format!("rf-d-bar-{uid}");
    format!(
        r#"<svg viewBox="0 0 {w} {h}" role="img" aria-labelledby="{tid} {did}" xmlns="http://www.w3.org/2000/svg"><title id="{tid}">{}</title><desc id="{did}">{}</desc><line x1="{pad_l}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="var(--rf-border-control)"/>{rects}</svg>"#,
        escape_xml(title),
        escape_xml(&desc),
        30.0 + chart_h,
        w - 16.0,
        30.0 + chart_h
    )
}

fn render_line_svg(title: &str, res: &SqlQueryResult, uid: usize) -> String {
    let pts = extract_series_points(res);
    let max_v = pts
        .iter()
        .map(|(_, v)| v.abs())
        .fold(0.0f64, f64::max)
        .max(1.0);
    let desc = pts
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    let w = 520.0f64;
    let h = 240.0f64;
    let pad_l = 48.0f64;
    let chart_w = w - pad_l - 24.0;
    let chart_h = h - 76.0;
    let denom = (pts.len().saturating_sub(1)).max(1) as f64;

    let mut coords = Vec::new();
    let mut markers = String::new();
    for (i, (label, val)) in pts.iter().enumerate() {
        let x = pad_l + (i as f64 / denom) * chart_w;
        let y = 30.0 + (chart_h - (val.abs() / max_v) * chart_h);
        coords.push(format!("{x:.1},{y:.1}"));
        markers.push_str(&format!(
            r#"<circle cx="{x:.1}" cy="{y:.1}" r="3.5" fill="var(--rf-chart-1)"><title>{}: {val}</title></circle>"#,
            escape_xml(label)
        ));
    }

    let tid = format!("rf-t-line-{uid}");
    let did = format!("rf-d-line-{uid}");
    format!(
        r#"<svg viewBox="0 0 {w} {h}" role="img" aria-labelledby="{tid} {did}" xmlns="http://www.w3.org/2000/svg"><title id="{tid}">{}</title><desc id="{did}">{}</desc><polyline fill="none" stroke="var(--rf-chart-1)" stroke-width="2" stroke-dasharray="none" points="{}"/>{markers}</svg>"#,
        escape_xml(title),
        escape_xml(&desc),
        coords.join(" ")
    )
}

fn render_pie_svg(title: &str, res: &SqlQueryResult, uid: usize) -> String {
    let pts = extract_series_points(res);
    let total: f64 = pts.iter().map(|(_, v)| v.abs()).sum::<f64>().max(1e-9);
    let desc = pts
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    let r = 80.0f64;
    let cx = 120.0f64;
    let cy = 110.0f64;
    let mut angle = 0.0f64;
    let mut slices = String::new();

    for (i, (label, val)) in pts.iter().enumerate() {
        let frac = val.abs() / total;
        let cidx = (i % 6) + 1;
        if frac >= 0.9999 {
            slices.push_str(&format!(
                r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}" fill="var(--rf-chart-{cidx})"><title>{}: {val}</title></circle>"#,
                escape_xml(label)
            ));
            break;
        }
        let next_angle = angle + frac * std::f64::consts::TAU;
        let x1 = cx + r * angle.cos();
        let y1 = cy + r * angle.sin();
        let x2 = cx + r * next_angle.cos();
        let y2 = cy + r * next_angle.sin();
        let large = if frac > 0.5 { 1 } else { 0 };
        slices.push_str(&format!(
            r#"<path d="M{cx:.1},{cy:.1} L{x1:.1},{y1:.1} A{r:.1},{r:.1} 0 {large},1 {x2:.1},{y2:.1} Z" fill="var(--rf-chart-{cidx})"><title>{}: {val}</title></path>"#,
            escape_xml(label)
        ));
        angle = next_angle;
    }

    let tid = format!("rf-t-pie-{uid}");
    let did = format!("rf-d-pie-{uid}");
    format!(
        r#"<svg viewBox="0 0 360 220" role="img" aria-labelledby="{tid} {did}" xmlns="http://www.w3.org/2000/svg"><title id="{tid}">{}</title><desc id="{did}">{}</desc>{slices}</svg>"#,
        escape_xml(title),
        escape_xml(&desc)
    )
}

/// Expand all fenced ```` ```raben-view ```` blocks and inline ``{{raben: ...}}`` citations
/// into opaque tokens paired with trusted fragments (never regex-matching raw HTML from user MD).
pub fn expand_raben_views_with_fragments(
    ws: &Workspace,
    md: &str,
    theme_id: &str,
    params_override: &BTreeMap<String, ScalarParam>,
    strict: bool,
) -> Result<ExpandedMarkdown, RabenError> {
    let mut params = parse_frontmatter_params(md);
    for (k, v) in params_override {
        params.insert(k.clone(), v.clone());
    }

    let max_rows = ws.config().pipeline.max_embedded_table_rows.max(1);
    let mut citations = Vec::new();
    let warnings = Vec::new();
    let mut fragments: Vec<(String, ExpandedViewFragment)> = Vec::new();
    // Nonce prefix makes tokens unguessable from user Markdown (fail closed on RNG error).
    let mut tok_seed = [0u8; 8];
    getrandom::fill(&mut tok_seed).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
            format!("OS CSPRNG unavailable for view token generation: {e}"),
        )
    })?;
    let tok_prefix: String = tok_seed.iter().map(|b| format!("{b:02x}")).collect();

    let view_re = Regex::new(r"(?s)```raben-view\s*\n(.*?)\n```").expect("valid view regex");
    let mut view_err: Option<RabenError> = None;
    let after_views = view_re.replace_all(md, |caps: &regex::Captures<'_>| {
        let uid = fragments.len();
        let token = format!("RFVIEWTOK_{tok_prefix}_{uid}_END");
        let spec = match parse_raben_view_spec(&caps[1]) {
            Ok(s) => s,
            Err(e) => {
                if strict {
                    view_err = Some(e.clone());
                }
                let html = format!(
                    r#"<div class="rf-view-error"><code>{}</code>: {}</div>"#,
                    e.code,
                    escape_xml(&e.message)
                );
                fragments.push((
                    token.clone(),
                    ExpandedViewFragment::Error {
                        html,
                        code: e.code.as_str().to_string(),
                        message: e.message,
                    },
                ));
                return token;
            }
        };
        match execute_view_query(ws, &spec.source, &spec.sql, &params, max_rows) {
            Ok((res, sha12, cite)) => {
                citations.push(CitationEntry {
                    cite_attr: cite.clone(),
                    source_path: spec.source.clone(),
                    source_sha12: sha12,
                    sql: spec.sql.clone(),
                    row_count: res.total_rows,
                });
                let html = render_view_html_with_uid(&spec, &res, &cite, theme_id, uid);
                fragments.push((
                    token.clone(),
                    ExpandedViewFragment::Block {
                        html,
                        spec,
                        result: res,
                        cite_attr: cite,
                    },
                ));
                token
            }
            Err(e) => {
                if strict {
                    view_err = Some(e.clone());
                }
                let html = format!(
                    r#"<div class="rf-view-error"><code>{}</code>: {}</div>"#,
                    e.code,
                    escape_xml(&e.message)
                );
                fragments.push((
                    token.clone(),
                    ExpandedViewFragment::Error {
                        html,
                        code: e.code.as_str().to_string(),
                        message: e.message,
                    },
                ));
                token
            }
        }
    });
    if let Some(err) = view_err {
        return Err(err);
    }

    let inline_re = Regex::new(r"\{\{raben:\s*([^}]+)\}\}").expect("valid inline raben regex");
    let after_inline = inline_re.replace_all(&after_views, |caps: &regex::Captures<'_>| {
        let parts: Vec<&str> = caps[1].split('|').map(str::trim).collect();
        if parts.len() < 2 {
            return caps[0].to_string();
        }
        let uid = fragments.len();
        let token = format!("RFVIEWTOK_{tok_prefix}_{uid}_END");
        let source = parts[0];
        let sql = parts[1];
        let fmt_hint = parts.get(2).and_then(|p| p.strip_prefix("format="));
        match execute_view_query(ws, source, sql, &params, 1) {
            Ok((res, sha12, cite)) => {
                let raw = res
                    .rows
                    .first()
                    .and_then(|r| r.first())
                    .map(String::as_str)
                    .unwrap_or("");
                let formatted = format_metric(raw, fmt_hint);
                citations.push(CitationEntry {
                    cite_attr: cite.clone(),
                    source_path: source.to_string(),
                    source_sha12: sha12,
                    sql: sql.to_string(),
                    row_count: res.total_rows,
                });
                let html = format!(
                    r#"<span class="rf-cite" data-raben-cite="{}" style="font-variant-numeric:tabular-nums">{}</span>"#,
                    escape_xml(&cite),
                    escape_xml(&formatted)
                );
                fragments.push((
                    token.clone(),
                    ExpandedViewFragment::Inline {
                        html,
                        formatted_text: formatted,
                        cite_attr: cite,
                    },
                ));
                token
            }
            Err(e) => {
                if strict {
                    view_err = Some(e.clone());
                }
                let html = format!(r#"<span class="rf-view-error"><code>{}</code></span>"#, e.code);
                fragments.push((
                    token.clone(),
                    ExpandedViewFragment::Error {
                        html,
                        code: e.code.as_str().to_string(),
                        message: e.message,
                    },
                ));
                token
            }
        }
    });
    if let Some(err) = view_err {
        return Err(err);
    }

    Ok(ExpandedMarkdown {
        tokenized_markdown: after_inline.into_owned(),
        fragments,
        citations,
        warnings,
    })
}

/// Backward-compatible wrapper returning fully expanded Markdown HTML.
pub fn expand_raben_views_in_markdown(
    ws: &Workspace,
    md: &str,
    theme_id: &str,
    params_override: &BTreeMap<String, ScalarParam>,
    strict: bool,
) -> Result<(String, Vec<CitationEntry>, Vec<Warning>), RabenError> {
    let expanded = expand_raben_views_with_fragments(ws, md, theme_id, params_override, strict)?;
    let mut out = expanded.tokenized_markdown;
    for (token, frag) in expanded.fragments {
        let html = match frag {
            ExpandedViewFragment::Block { html, .. }
            | ExpandedViewFragment::Inline { html, .. }
            | ExpandedViewFragment::Error { html, .. } => html,
        };
        out = out.replace(&token, &html);
    }
    Ok((out, expanded.citations, expanded.warnings))
}
