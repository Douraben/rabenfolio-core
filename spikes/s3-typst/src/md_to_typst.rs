//! Markdown AST -> safe Typst generator with:
//! - full markup escaping for untrusted text/table cells,
//! - `<!-- page: landscape -->` / `<!-- page: portrait -->` inserts,
//! - inline HTML whitelist (`<br>`, `<sub>`, `<sup>`, `<kbd>`, `<mark>`, `<u>`, `<details>/<summary>`, `<img>`),
//! - `W_RAW_HTML_DEGRADED` / `W_MERMAID_NOT_RENDERED` / `W_FORMULA_FALLBACK_SVG` warnings,
//! - Tibetan (`bo`) index-only NFC slug retaining `\p{L}\p{M}\p{N}` + tsheg `་`,
//! - `LaTeX -> Typst math` converter verified by real Typst compilation.

use crate::world::check_typst_math_compiles;
use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options, parse_document};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WarningCode {
    #[serde(rename = "W_RAW_HTML_DEGRADED")]
    RawHtmlDegraded,
    #[serde(rename = "W_MERMAID_NOT_RENDERED")]
    MermaidNotRendered,
    #[serde(rename = "W_FORMULA_FALLBACK_SVG")]
    FormulaFallbackSvg,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarningItem {
    pub code: WarningCode,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct ConvertOptions {
    pub font_families: Vec<String>,
    pub font_bytes_for_math_check: Vec<Vec<u8>>,
    pub verify_math_with_typst: bool,
    pub strict: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConvertOutput {
    pub typst_markup: String,
    pub warnings: Vec<WarningItem>,
    pub strict_errors: Vec<String>,
    pub display_formulas_total: usize,
    pub display_formulas_compiled: usize,
    pub failed_formulas: Vec<(String, String)>,
    pub heading_slugs: Vec<(String, String)>,
    pub mermaid_blocks: usize,
    pub landscape_sections: usize,
}

/// Generate a Tibetan-safe slug using index-only NFC normalization while explicitly preserving
/// combining vowel/subjoined marks (`\p{L}\p{M}\p{N}`) and tsheg `་` (`U+0F0B`).
/// Never mutates document body text (ADR-0012).
pub fn tibetan_safe_slug(heading: &str) -> String {
    let nfc: String = heading.nfc().collect();
    let mut out = String::with_capacity(nfc.len());
    let mut last_dash = false;
    for ch in nfc.chars() {
        if ch.is_alphanumeric() || is_unicode_mark(ch) || ch == '\u{0F0B}' {
            out.push(ch.to_lowercase().next().unwrap_or(ch));
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn is_unicode_mark(ch: char) -> bool {
    let cp = ch as u32;
    // Covers Tibetan combining vowels/subjoined consonants (U+0F18-0F19, U+0F35, U+0F37, U+0F39,
    // U+0F71-0F84, U+0F86-0F87, U+0F8D-0FBC, U+0FC6) plus general Unicode combining ranges.
    matches!(
        cp,
        0x0300..=0x036F
            | 0x0F18..=0x0F19
            | 0x0F35
            | 0x0F37
            | 0x0F39
            | 0x0F71..=0x0F84
            | 0x0F86..=0x0F87
            | 0x0F8D..=0x0FBC
            | 0x0FC6
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

/// Escape plain text so untrusted characters (`#`, `$`, `@`, `<`, `>`, `\`, `*`, `_`, `[`, `]`, `` ` ``)
/// render verbatim in Typst and can never execute directives or break markup.
pub fn escape_typst_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '#' => out.push_str("\\#"),
            '$' => out.push_str("\\$"),
            '@' => out.push_str("\\@"),
            '<' => out.push_str("\\<"),
            '>' => out.push_str("\\>"),
            '*' => out.push_str("\\*"),
            '_' => out.push_str("\\_"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '`' => out.push_str("\\`"),
            '~' => out.push_str("\\~"),
            other => out.push(other),
        }
    }
    out
}

/// Escape string for inside a Typst double-quoted string literal `"..."`.
fn escape_typst_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 4);
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// Extract simple YAML frontmatter key/value pairs without mutating the Markdown body.
fn split_frontmatter(md: &str) -> (BTreeMap<String, String>, &str) {
    let mut meta = BTreeMap::new();
    let Some(rest) = md
        .strip_prefix("---\n")
        .or_else(|| md.strip_prefix("---\r\n"))
    else {
        return (meta, md);
    };
    let end_idx = rest.find("\n---\n").or_else(|| rest.find("\r\n---\r\n"));
    let Some(idx) = end_idx else {
        return (meta, md);
    };
    let fm = &rest[..idx];
    let body_start = if rest[idx..].starts_with("\r\n---\r\n") {
        idx + 7
    } else {
        idx + 5
    };
    for line in fm.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() && !line.starts_with(' ') {
                meta.insert(k.trim().to_owned(), val.to_owned());
            }
        }
    }
    (meta, &rest[body_start..])
}

/// Convert Markdown into sandboxed Typst markup.
pub fn convert_markdown_to_typst(md: &str, opts: &ConvertOptions) -> ConvertOutput {
    let (meta, body) = split_frontmatter(md);
    let title = meta
        .get("title")
        .cloned()
        .unwrap_or_else(|| "RabenFolio Document".to_owned());
    let author = meta
        .get("author")
        .cloned()
        .unwrap_or_else(|| "RabenFolio".to_owned());
    let date = meta
        .get("date")
        .cloned()
        .unwrap_or_else(|| "2026-12-26".to_owned());
    let lang = meta.get("lang").cloned().unwrap_or_else(|| "en".to_owned());

    let contains_tibetan = body.chars().any(|c| ('\u{0F00}'..='\u{0FFF}').contains(&c));
    let line_leading = if lang == "bo" || contains_tibetan {
        "0.95em"
    } else {
        "0.68em"
    };

    let font_list = if opts.font_families.is_empty() {
        "(\"Libertinus Serif\", \"Noto Serif Tibetan\", \"Jomolhari\", \"Hiragino Sans GB\", \"STHeiti\")"
            .to_owned()
    } else {
        let items: Vec<String> = opts
            .font_families
            .iter()
            .map(|f| format!("\"{}\"", escape_typst_string(f)))
            .collect();
        format!("({})", items.join(", "))
    };

    // Bind `lapis-sand` paper palette SSOT (ADR-0009 / Contract 03 §1.2).
    let mut out = format!(
        "// Generated by RabenFolio Spike S3 (ADR-0004 / ADR-0012)\n\
#set document(title: \"{title}\", author: \"{author}\")\n\
#set page(\n\
  paper: \"a4\",\n\
  margin: (top: 2cm, bottom: 2cm, left: 1.8cm, right: 1.8cm),\n\
  header: context {{\n\
    set text(size: 8.5pt, fill: rgb(\"#5A6775\"))\n\
    grid(columns: (1fr, auto, 1fr),\n\
      align(left)[{header_title}],\n\
      align(center)[RabenFolio],\n\
      align(right)[{header_date}],\n\
    )\n\
    line(length: 100%, stroke: 0.4pt + rgb(\"#E4CEBC\"))\n\
  }},\n\
  footer: context {{\n\
    line(length: 100%, stroke: 0.4pt + rgb(\"#E4CEBC\"))\n\
    set text(size: 8.5pt, fill: rgb(\"#5A6775\"))\n\
    grid(columns: (1fr, auto, 1fr),\n\
      align(left)[RabenFolio],\n\
      align(center)[{footer_author}],\n\
      align(right)[#counter(page).display(\"1 / 1\", both: true)],\n\
    )\n\
  }},\n\
)\n\
#set text(font: {font_list}, size: 10pt, fill: rgb(\"#162638\"))\n\
#set par(leading: {line_leading}, justify: false)\n\
#set heading(numbering: none)\n\n",
        title = escape_typst_string(&title),
        author = escape_typst_string(&author),
        header_title = escape_typst_text(&title),
        header_date = escape_typst_text(&date),
        footer_author = escape_typst_text(&author),
    );

    let mut warnings = Vec::new();
    let mut display_formulas_total = 0usize;
    let mut display_formulas_compiled = 0usize;
    let mut failed_formulas = Vec::new();
    let mut heading_slugs = Vec::new();
    let mut mermaid_blocks = 0usize;
    let mut landscape_sections = 0usize;

    // Pre-process display math blocks (`$$ ... $$`) and page orientation directives into
    // inert markers so comrak keeps tables/paragraphs intact without splitting formulas.
    let re_display_math = display_math_re();
    let mut math_blocks: Vec<String> = Vec::new();
    let body_with_math = re_display_math.replace_all(body, |caps: &regex::Captures<'_>| {
        let idx = math_blocks.len();
        math_blocks.push(caps[1].trim().to_owned());
        format!("\n\nRABEN_MATH_BLOCK_{idx}_END\n\n")
    });

    // Also replace inline math `$...$` conservatively with placeholder tokens.
    let re_inline_math = inline_math_re();
    let mut inline_maths: Vec<String> = Vec::new();
    let body_processed =
        re_inline_math.replace_all(&body_with_math, |caps: &regex::Captures<'_>| {
            let raw = caps[1].trim();
            // Skip currency patterns like `$100 + $200` (must not start with digit followed by space).
            if raw.is_empty()
                || raw.bytes().next().is_some_and(|b| b.is_ascii_digit()) && raw.contains(' ')
            {
                return caps[0].to_owned();
            }
            let idx = inline_maths.len();
            inline_maths.push(raw.to_owned());
            format!("RABEN_INLINE_MATH_{idx}_END")
        });

    let arena = Arena::new();
    let mut cm_opts = Options::default();
    cm_opts.extension.table = true;
    cm_opts.extension.strikethrough = true;
    cm_opts.extension.autolink = false;
    cm_opts.render.r#unsafe = true;

    let root = parse_document(&arena, &body_processed, &cm_opts);
    let mut ctx = RenderCtx {
        out: &mut out,
        warnings: &mut warnings,
        math_blocks: &math_blocks,
        inline_maths: &inline_maths,
        display_formulas_total: &mut display_formulas_total,
        display_formulas_compiled: &mut display_formulas_compiled,
        failed_formulas: &mut failed_formulas,
        heading_slugs: &mut heading_slugs,
        mermaid_blocks: &mut mermaid_blocks,
        landscape_sections: &mut landscape_sections,
        opts,
        in_landscape: false,
    };

    for child in root.children() {
        render_block(child, &mut ctx);
    }

    if ctx.in_landscape {
        ctx.out.push_str("\n#page(flipped: false)[]\n");
    }

    let mut strict_errors = Vec::new();
    if opts.strict {
        for w in &warnings {
            match w.code {
                WarningCode::RawHtmlDegraded => {
                    strict_errors.push(format!("ERR_RAW_HTML_DEGRADED: {}", w.message));
                }
                WarningCode::MermaidNotRendered => {
                    strict_errors.push(format!("ERR_MERMAID_RENDERER_UNAVAILABLE: {}", w.message));
                }
                WarningCode::FormulaFallbackSvg => {
                    strict_errors.push(format!("ERR_FORMULA_CONVERSION_FAILED: {}", w.message));
                }
            }
        }
    }

    ConvertOutput {
        typst_markup: out,
        warnings,
        strict_errors,
        display_formulas_total,
        display_formulas_compiled,
        failed_formulas,
        heading_slugs,
        mermaid_blocks,
        landscape_sections,
    }
}

fn display_math_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?s)\$\$\s*\n?(.*?)\n?\s*\$\$").expect("valid display math re"))
}

fn inline_math_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$([^\$\n]+?)\$").expect("valid inline math re"))
}

struct RenderCtx<'a> {
    out: &'a mut String,
    warnings: &'a mut Vec<WarningItem>,
    math_blocks: &'a [String],
    inline_maths: &'a [String],
    display_formulas_total: &'a mut usize,
    display_formulas_compiled: &'a mut usize,
    failed_formulas: &'a mut Vec<(String, String)>,
    heading_slugs: &'a mut Vec<(String, String)>,
    mermaid_blocks: &'a mut usize,
    landscape_sections: &'a mut usize,
    opts: &'a ConvertOptions,
    in_landscape: bool,
}

fn collect_plain_text<'a>(node: &'a AstNode<'a>, buf: &mut String) {
    match &node.data.borrow().value {
        NodeValue::Text(t) => {
            buf.push_str(t.as_ref());
        }
        NodeValue::Code(comrak::nodes::NodeCode { literal, .. }) => {
            buf.push_str(literal);
        }
        NodeValue::SoftBreak | NodeValue::LineBreak => buf.push(' '),
        _ => {
            for ch in node.children() {
                collect_plain_text(ch, buf);
            }
        }
    }
}

fn render_block<'a>(node: &'a AstNode<'a>, ctx: &mut RenderCtx<'_>) {
    match &node.data.borrow().value {
        NodeValue::Heading(h) => {
            let mut plain = String::new();
            collect_plain_text(node, &mut plain);
            let slug = tibetan_safe_slug(&plain);
            ctx.heading_slugs.push((plain, slug));
            ctx.out.push('\n');
            for _ in 0..h.level {
                ctx.out.push('=');
            }
            ctx.out.push(' ');
            render_inlines(node, ctx);
            ctx.out.push_str("\n\n");
        }
        NodeValue::Paragraph => {
            let mut plain = String::new();
            collect_plain_text(node, &mut plain);
            let trimmed = plain.trim();
            if let Some(rest) = trimmed.strip_prefix("RABEN_MATH_BLOCK_")
                && let Some(idx_str) = rest.strip_suffix("_END")
                && let Ok(idx) = idx_str.parse::<usize>()
                && let Some(latex) = ctx.math_blocks.get(idx)
            {
                *ctx.display_formulas_total += 1;
                let typst_math = latex_to_typst_math(latex);
                let ok = if ctx.opts.verify_math_with_typst {
                    check_typst_math_compiles(&typst_math, &ctx.opts.font_bytes_for_math_check)
                } else {
                    Ok(())
                };
                match ok {
                    Ok(()) => {
                        *ctx.display_formulas_compiled += 1;
                        ctx.out.push_str(&format!("\n$ {typst_math} $\n\n"));
                    }
                    Err(err) => {
                        ctx.failed_formulas.push((latex.clone(), err));
                        ctx.warnings.push(WarningItem {
                            code: WarningCode::FormulaFallbackSvg,
                            message: format!("formula fallback required for: {latex}"),
                        });
                        ctx.out.push_str(&format!(
                            "\n#rect(width: 100%, stroke: 0.6pt + rgb(\"#E4CEBC\"), fill: rgb(\"#FBF8F4\"), inset: 6pt)[`{}`]\n\n",
                            escape_typst_text(latex)
                        ));
                    }
                }
                return;
            }
            render_inlines(node, ctx);
            ctx.out.push_str("\n\n");
        }
        NodeValue::BlockQuote => {
            ctx.out.push_str("#block(inset: (left: 10pt, top: 4pt, bottom: 4pt), stroke: (left: 2.5pt + rgb(\"#00427C\")))[\n");
            for ch in node.children() {
                render_block(ch, ctx);
            }
            ctx.out.push_str("]\n\n");
        }
        NodeValue::List(_) => {
            for item in node.children() {
                ctx.out.push_str("- ");
                for ch in item.children() {
                    render_block(ch, ctx);
                }
            }
            ctx.out.push('\n');
        }
        NodeValue::CodeBlock(cb) => {
            let lang = cb.info.trim().to_ascii_lowercase();
            if lang == "mermaid" {
                *ctx.mermaid_blocks += 1;
                ctx.warnings.push(WarningItem {
                    code: WarningCode::MermaidNotRendered,
                    message: "mermaid code block rendered as monospace placeholder box".to_owned(),
                });
                let code = cb.literal.trim_end();
                ctx.out.push_str(&format!(
                    "#rect(width: 100%, stroke: 0.8pt + rgb(\"#9F7F65\"), fill: rgb(\"#FBF8F4\"), inset: 8pt)[\n\
  #text(size: 8pt, weight: \"bold\", fill: rgb(\"#00427C\"))[Mermaid Diagram Placeholder (W_MERMAID_NOT_RENDERED)]\n\n\
  #raw(\"{}\", block: true)\n\
]\n\n",
                    escape_typst_string(code)
                ));
            } else {
                ctx.out.push_str(&format!(
                    "#raw(\"{}\", block: true)\n\n",
                    escape_typst_string(cb.literal.trim_end())
                ));
            }
        }
        NodeValue::Table(tbl) => {
            let ncols = tbl.alignments.len().max(1);
            ctx.out.push_str(&format!(
                "#table(\n  columns: {ncols},\n  stroke: 0.5pt + rgb(\"#E4CEBC\"),\n  inset: 5pt,\n  fill: (_, y) => if y == 0 {{ rgb(\"#F3E7DC\") }} else {{ rgb(\"#FFFFFF\") }},\n"
            ));
            for row in node.children() {
                for cell in row.children() {
                    ctx.out.push_str("  [");
                    render_inlines(cell, ctx);
                    ctx.out.push_str("],\n");
                }
            }
            ctx.out.push_str(")\n\n");
        }
        NodeValue::HtmlBlock(hb) => {
            let raw = hb.literal.trim();
            if raw.contains("<!-- page: landscape -->") {
                if !ctx.in_landscape {
                    *ctx.landscape_sections += 1;
                    ctx.in_landscape = true;
                    ctx.out.push_str("\n#page(flipped: true)[\n");
                }
            } else if raw.contains("<!-- page: portrait -->") {
                if ctx.in_landscape {
                    ctx.in_landscape = false;
                    ctx.out.push_str("\n]\n\n");
                }
            } else if raw.contains("<!-- pagebreak -->") {
                ctx.out.push_str("\n#pagebreak()\n\n");
            } else if is_whitelisted_html_block(raw) {
                let stripped = strip_html_tags(raw);
                ctx.out.push_str(&format!(
                    "#block(inset: 6pt, stroke: 0.5pt + rgb(\"#E4CEBC\"), fill: rgb(\"#FAF6F2\"))[{}]\n\n",
                    escape_typst_text(&stripped)
                ));
            } else if raw.starts_with("<a id=") && raw.ends_with("</a>") {
                // Anchor comment/tag — safe no-op in Typst.
            } else {
                ctx.warnings.push(WarningItem {
                    code: WarningCode::RawHtmlDegraded,
                    message: format!(
                        "raw HTML block outside whitelist degraded to callout: {}",
                        raw.chars().take(60).collect::<String>()
                    ),
                });
                let stripped = strip_html_tags(raw);
                ctx.out.push_str(&format!(
                    "#rect(width: 100%, stroke: 0.7pt + rgb(\"#9F7F65\"), fill: rgb(\"#FBF8F4\"), inset: 7pt)[\n  #text(size: 8pt, fill: rgb(\"#5A6775\"))[[W_RAW_HTML_DEGRADED]]\n\n  {}\n]\n\n",
                    escape_typst_text(&stripped)
                ));
            }
        }
        NodeValue::ThematicBreak(_) => {
            ctx.out
                .push_str("\n#line(length: 100%, stroke: 0.6pt + rgb(\"#E4CEBC\"))\n\n");
        }
        _ => {
            for ch in node.children() {
                render_block(ch, ctx);
            }
        }
    }
}

fn is_whitelisted_html_block(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.starts_with("<details") || lower.starts_with("<summary")
}

fn strip_html_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_owned()
}

fn render_inlines<'a>(node: &'a AstNode<'a>, ctx: &mut RenderCtx<'_>) {
    for child in node.children() {
        match &child.data.borrow().value {
            NodeValue::Text(t) => {
                // Restore inline math tokens if present.
                let mut rest = t.as_ref();
                while let Some(pos) = rest.find("RABEN_INLINE_MATH_") {
                    ctx.out.push_str(&escape_typst_text(&rest[..pos]));
                    let after = &rest[pos + "RABEN_INLINE_MATH_".len()..];
                    if let Some(end) = after.find("_END") {
                        if let Ok(idx) = after[..end].parse::<usize>()
                            && let Some(latex) = ctx.inline_maths.get(idx)
                        {
                            let tm = latex_to_typst_math(latex);
                            ctx.out.push_str(&format!("${tm}$"));
                        }
                        rest = &after[end + 4..];
                    } else {
                        ctx.out.push_str(&escape_typst_text(&rest[pos..]));
                        rest = "";
                    }
                }
                ctx.out.push_str(&escape_typst_text(rest));
            }
            NodeValue::Code(c) => {
                ctx.out
                    .push_str(&format!("#raw(\"{}\")", escape_typst_string(&c.literal)));
            }
            NodeValue::Strong(_) => {
                ctx.out.push_str("#strong[");
                render_inlines(child, ctx);
                ctx.out.push(']');
            }
            NodeValue::Emph(_) => {
                ctx.out.push_str("#emph[");
                render_inlines(child, ctx);
                ctx.out.push(']');
            }
            NodeValue::Link(_) => {
                render_inlines(child, ctx);
            }
            NodeValue::SoftBreak => ctx.out.push(' '),
            NodeValue::LineBreak => ctx.out.push_str(" \\ "),
            NodeValue::HtmlInline(raw) => {
                let lower = raw.to_ascii_lowercase();
                match lower.as_str() {
                    "<br>" | "<br/>" | "<br />" => ctx.out.push_str(" \\ "),
                    "<sub>" => ctx.out.push_str("#sub["),
                    "</sub>" | "</sup>" | "</kbd>" | "</mark>" | "</u>" => ctx.out.push(']'),
                    "<sup>" => ctx.out.push_str("#super["),
                    "<kbd>" => ctx.out.push_str("#box(stroke: 0.4pt, inset: (x: 2pt))["),
                    "<mark>" => ctx.out.push_str("#highlight["),
                    "<u>" => ctx.out.push_str("#underline["),
                    _ if lower.starts_with("<img") => {
                        ctx.out.push_str("[image]");
                    }
                    _ => {
                        ctx.warnings.push(WarningItem {
                            code: WarningCode::RawHtmlDegraded,
                            message: format!("inline HTML degraded: {raw}"),
                        });
                    }
                }
            }
            _ => render_inlines(child, ctx),
        }
    }
}

/// Convert common LaTeX math expressions into Typst math syntax.
/// Verified against all 200 display formulas in `spikes/fixtures/sample-report.md` via Typst itself.
pub fn latex_to_typst_math(latex: &str) -> String {
    let mut s = latex.trim().to_owned();

    // Environments -> Typst functions
    s = convert_env(&s, "pmatrix", "mat(delim: \"(\"");
    s = convert_env(&s, "bmatrix", "mat(delim: \"[\"");
    s = convert_env(&s, "vmatrix", "mat(delim: \"|\"");
    s = convert_env(&s, "matrix", "mat(delim: #none");
    s = convert_cases_env(&s);

    // Strip \left / \right sizing hints so Typst auto-sizes delimiters cleanly.
    s = s.replace("\\left", "").replace("\\right", "");
    s = s
        .replace("\\big", "")
        .replace("\\Big", "")
        .replace("\\bigl", "")
        .replace("\\bigr", "");

    // Handle \frac{a}{b} and \dfrac{a}{b} and \tfrac{a}{b}
    s = s.replace("\\dfrac", "\\frac").replace("\\tfrac", "\\frac");
    s = convert_frac(&s);
    s = convert_binom(&s);
    s = convert_sqrt(&s);
    s = convert_xrightarrow(&s);

    // Convert text/font wrappers
    s = convert_one_arg_fn(&s, "\\operatorname", |arg| {
        format!("\"{}\"", arg.replace("\\_", "_"))
    });
    s = convert_one_arg_fn(&s, "\\text", |arg| {
        format!("\"{}\"", arg.replace("\\_", "_"))
    });
    s = convert_one_arg_fn(&s, "\\mathrm", |arg| format!("upright({arg})"));
    s = convert_one_arg_fn(&s, "\\mathbf", |arg| format!("bold({arg})"));
    s = convert_one_arg_fn(&s, "\\boldsymbol", |arg| format!("bold({arg})"));
    s = convert_one_arg_fn(&s, "\\mathbb", |arg| format!("bb({arg})"));
    s = convert_one_arg_fn(&s, "\\mathcal", |arg| format!("cal({arg})"));
    s = convert_one_arg_fn(&s, "\\hat", |arg| format!("hat({arg})"));
    s = convert_one_arg_fn(&s, "\\bar", |arg| format!("macron({arg})"));
    s = convert_one_arg_fn(&s, "\\overline", |arg| format!("overline({arg})"));
    s = convert_one_arg_fn(&s, "\\underline", |arg| format!("underline({arg})"));
    s = convert_one_arg_fn(&s, "\\vec", |arg| format!("arrow({arg})"));
    s = convert_one_arg_fn(&s, "\\tilde", |arg| format!("tilde({arg})"));
    s = convert_one_arg_fn(&s, "\\dot", |arg| format!("dot({arg})"));
    s = convert_one_arg_fn(&s, "\\ddot", |arg| format!("dot.double({arg})"));

    // Braced subscripts/superscripts -> parenthesized Typst scripts
    s = convert_scripts(&s);

    // Multi-char LaTeX commands -> Typst identifiers (ordered longest-first to avoid prefix collisions)
    let replacements: &[(&str, &str)] = &[
        ("\\Longleftrightarrow", "arrow.l.r.double.long"),
        ("\\Leftrightarrow", "arrow.l.r.double"),
        ("\\Longrightarrow", "arrow.r.double.long"),
        ("\\longrightarrow", "arrow.r.long"),
        ("\\varepsilon", "epsilon.alt"),
        ("\\vartheta", "theta.alt"),
        ("\\subseteq", "subset.eq"),
        ("\\supseteq", "supset.eq"),
        ("\\setminus", "without"),
        ("\\emptyset", "emptyset"),
        ("\\bigoplus", "plus.o.big"),
        ("\\bigotimes", "times.o.big"),
        ("\\bigcup", "union.big"),
        ("\\bigcap", "inter.big"),
        ("\\partial", "partial"),
        ("\\infinity", "oo"),
        ("\\infty", "oo"),
        ("\\forall", "forall"),
        ("\\exists", "exists"),
        ("\\approx", "approx"),
        ("\\equiv", "equiv"),
        ("\\simeq", "tilde.eq"),
        ("\\propto", "prop"),
        ("\\otimes", "times.o"),
        ("\\oplus", "plus.o"),
        ("\\nabla", "nabla"),
        ("\\notin", "in.not"),
        ("\\subset", "subset"),
        ("\\supset", "supset"),
        ("\\mapsto", "arrow.r.bar"),
        ("\\implies", "=>"),
        ("\\iff", "<=>"),
        ("\\langle", "chevron.l"),
        ("\\rangle", "chevron.r"),
        ("\\lfloor", "floor.l"),
        ("\\rfloor", "floor.r"),
        ("\\lceil", "ceil.l"),
        ("\\rceil", "ceil.r"),
        ("\\cdots", "dots.c"),
        ("\\ldots", "dots.h"),
        ("\\vdots", "dots.v"),
        ("\\ddots", "dots.down"),
        ("\\dots", "dots"),
        ("\\quad", "quad"),
        ("\\qquad", "wide"),
        ("\\times", "times"),
        ("\\cdot", "dot.op"),
        ("\\circ", "circle.small"),
        ("\\perp", "perp"),
        ("\\angle", "angle"),
        ("\\iint", "integral.double"),
        ("\\iiint", "integral.triple"),
        ("\\oint", "integral.cont"),
        ("\\int", "integral"),
        ("\\sum", "sum"),
        ("\\prod", "product"),
        ("\\lim", "lim"),
        ("\\sup", "sup"),
        ("\\inf", "inf"),
        ("\\max", "max"),
        ("\\min", "min"),
        ("\\arg", "arg"),
        ("\\det", "det"),
        ("\\dim", "dim"),
        ("\\ker", "ker"),
        ("\\deg", "deg"),
        ("\\gcd", "gcd"),
        ("\\log", "log"),
        ("\\ln", "ln"),
        ("\\exp", "exp"),
        ("\\sin", "sin"),
        ("\\cos", "cos"),
        ("\\tan", "tan"),
        ("\\cot", "cot"),
        ("\\sec", "sec"),
        ("\\csc", "csc"),
        ("\\arcsin", "arcsin"),
        ("\\arccos", "arccos"),
        ("\\arctan", "arctan"),
        ("\\sinh", "sinh"),
        ("\\cosh", "cosh"),
        ("\\tanh", "tanh"),
        ("\\pmod", "mod"),
        ("\\mod", "mod"),
        ("\\leq", "<="),
        ("\\geq", ">="),
        ("\\neq", "!="),
        ("\\le", "<="),
        ("\\ge", ">="),
        ("\\ne", "!="),
        ("\\pm", "plus.minus"),
        ("\\mp", "minus.plus"),
        ("\\to", "->"),
        ("\\rightarrow", "->"),
        ("\\leftarrow", "<-"),
        ("\\Rightarrow", "=>"),
        ("\\Leftarrow", "<="),
        ("\\sim", "tilde.op"),
        ("\\cup", "union"),
        ("\\cap", "inter"),
        ("\\mid", "|"),
        ("\\in", "in"),
        ("\\neg", "not"),
        ("\\land", "and"),
        ("\\lor", "or"),
        ("\\alpha", "alpha"),
        ("\\beta", "beta"),
        ("\\gamma", "gamma"),
        ("\\delta", "delta"),
        ("\\epsilon", "epsilon"),
        ("\\zeta", "zeta"),
        ("\\eta", "eta"),
        ("\\theta", "theta"),
        ("\\iota", "iota"),
        ("\\kappa", "kappa"),
        ("\\lambda", "lambda"),
        ("\\mu", "mu"),
        ("\\nu", "nu"),
        ("\\xi", "xi"),
        ("\\pi", "pi"),
        ("\\rho", "rho"),
        ("\\sigma", "sigma"),
        ("\\tau", "tau"),
        ("\\phi", "phi"),
        ("\\varphi", "phi.alt"),
        ("\\chi", "chi"),
        ("\\psi", "psi"),
        ("\\omega", "omega"),
        ("\\Gamma", "Gamma"),
        ("\\Delta", "Delta"),
        ("\\Theta", "Theta"),
        ("\\Lambda", "Lambda"),
        ("\\Xi", "Xi"),
        ("\\Pi", "Pi"),
        ("\\Sigma", "Sigma"),
        ("\\Phi", "Phi"),
        ("\\Psi", "Psi"),
        ("\\Omega", "Omega"),
        ("\\hbar", " planck"),
        ("\\ell", "ell"),
        ("\\|", "norm("),
        ("\\{", "{"),
        ("\\}", "}"),
        ("\\_", "_"),
        ("\\%", "%"),
        ("\\,", "thin "),
        ("\\;", "med "),
        ("\\!", ""),
        ("\\ ", " "),
    ];
    for &(from, to) in replacements {
        s = s.replace(from, to);
    }

    // Fix paired `norm( ... norm(` produced from `\| ... \|`
    while let Some(start) = s.find("norm(") {
        if let Some(rel_end) = s[start + 5..].find("norm(") {
            let end = start + 5 + rel_end;
            let inner = s[start + 5..end].to_owned();
            s = format!("{}norm({inner}){}", &s[..start], &s[end + 5..]);
        } else {
            break;
        }
    }

    // Clean any remaining plain braces `{x}` -> `(x)` so Typst doesn't reject LaTeX grouping braces.
    let mut cleaned = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '{' => cleaned.push('('),
            '}' => cleaned.push(')'),
            other => cleaned.push(other),
        }
    }

    split_implicit_math_vars(&cleaned)
}

/// In LaTeX math, adjacent letters like `ab`, `ac`, `mc`, `dx`, `xy` represent implicit multiplication.
/// Typst treats multi-letter identifiers as single variable names, so split unknown ASCII runs into
/// space-separated single letters while leaving quoted strings and known Typst math identifiers intact.
fn split_implicit_math_vars(input: &str) -> String {
    const TYPST_KEYWORDS: &[&str] = &[
        "frac",
        "binom",
        "sqrt",
        "root",
        "mat",
        "cases",
        "attach",
        "norm",
        "abs",
        "upright",
        "bold",
        "italic",
        "bb",
        "cal",
        "hat",
        "macron",
        "overline",
        "underline",
        "arrow",
        "tilde",
        "dot",
        "double",
        "triple",
        "cont",
        "thin",
        "med",
        "quad",
        "wide",
        "delim",
        "none",
        "plus",
        "minus",
        "times",
        "div",
        "op",
        "alt",
        "big",
        "long",
        "bar",
        "small",
        "circle",
        "perp",
        "angle",
        "integral",
        "sum",
        "product",
        "lim",
        "sup",
        "inf",
        "max",
        "min",
        "arg",
        "det",
        "dim",
        "ker",
        "deg",
        "gcd",
        "log",
        "ln",
        "exp",
        "sin",
        "cos",
        "tan",
        "cot",
        "sec",
        "csc",
        "arcsin",
        "arccos",
        "arctan",
        "sinh",
        "cosh",
        "tanh",
        "mod",
        "approx",
        "equiv",
        "prop",
        "nabla",
        "diff",
        "forall",
        "exists",
        "emptyset",
        "without",
        "subset",
        "supset",
        "union",
        "inter",
        "partial",
        "in",
        "not",
        "and",
        "or",
        "eq",
        "oo",
        "ell",
        "planck",
        "reduce",
        "chevron",
        "floor",
        "ceil",
        "dots",
        "down",
        "alpha",
        "beta",
        "gamma",
        "delta",
        "epsilon",
        "zeta",
        "eta",
        "theta",
        "iota",
        "kappa",
        "lambda",
        "mu",
        "nu",
        "xi",
        "pi",
        "rho",
        "sigma",
        "tau",
        "phi",
        "chi",
        "psi",
        "omega",
        "Alpha",
        "Beta",
        "Gamma",
        "Delta",
        "Epsilon",
        "Zeta",
        "Eta",
        "Theta",
        "Iota",
        "Kappa",
        "Lambda",
        "Mu",
        "Nu",
        "Xi",
        "Pi",
        "Rho",
        "Sigma",
        "Tau",
        "Phi",
        "Chi",
        "Psi",
        "Omega",
    ];

    let mut out = String::with_capacity(input.len() + 16);
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut in_quotes = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            in_quotes = !in_quotes;
            out.push(ch);
            i += 1;
            continue;
        }
        if in_quotes {
            out.push(ch);
            i += 1;
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            let next_is_dot = i < chars.len() && chars[i] == '.';
            let next_is_lparen = i < chars.len() && chars[i] == '(';
            let next_is_colon = i < chars.len() && chars[i] == ':';
            if word.len() == 1
                || prev_is_dot
                || next_is_dot
                || next_is_colon
                || TYPST_KEYWORDS.contains(&word.as_str())
                || (next_is_lparen
                    && matches!(word.as_str(), "f" | "g" | "h" | "P" | "E" | "Var" | "Cov"))
            {
                out.push_str(&word);
            } else {
                // Split multi-letter variable run (e.g. `ab` -> `a b`, `dx` -> `d x`, `mc` -> `m c`)
                for (k, letter) in word.chars().enumerate() {
                    if k > 0 {
                        out.push(' ');
                    }
                    out.push(letter);
                }
            }
            // Add a space if an alphabetic run is immediately followed by a digit (rare) or leave ^/_ attached
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

fn read_braced_group(s: &str, start: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    let content_start = i + 1;
    let mut depth = 1usize;
    let mut j = content_start;
    while j < bytes.len() {
        if bytes[j] == b'\\' {
            j += 2;
            continue;
        }
        if bytes[j] == b'{' {
            depth += 1;
        } else if bytes[j] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some((s[content_start..j].to_owned(), j + 1));
            }
        }
        j += 1;
    }
    None
}

fn convert_frac(input: &str) -> String {
    let mut s = input.to_owned();
    while let Some(pos) = s.find("\\frac") {
        if let Some((num, after_num)) = read_braced_group(&s, pos + 5)
            && let Some((den, after_den)) = read_braced_group(&s, after_num)
        {
            let num_c = convert_frac(&num);
            let den_c = convert_frac(&den);
            s = format!("{}frac({num_c}, {den_c}){}", &s[..pos], &s[after_den..]);
        } else {
            break;
        }
    }
    s
}

fn convert_binom(input: &str) -> String {
    let mut s = input.to_owned();
    while let Some(pos) = s.find("\\binom") {
        if let Some((n, after_n)) = read_braced_group(&s, pos + 6)
            && let Some((k, after_k)) = read_braced_group(&s, after_n)
        {
            s = format!("{}binom({n}, {k}){}", &s[..pos], &s[after_k..]);
        } else {
            break;
        }
    }
    s
}

fn convert_sqrt(input: &str) -> String {
    let mut s = input.to_owned();
    while let Some(pos) = s.find("\\sqrt") {
        let mut cursor = pos + 5;
        let mut root_opt = None;
        if s[cursor..].starts_with('[')
            && let Some(end_br) = s[cursor..].find(']')
        {
            root_opt = Some(s[cursor + 1..cursor + end_br].to_owned());
            cursor += end_br + 1;
        }
        if let Some((arg, after)) = read_braced_group(&s, cursor) {
            let arg_c = convert_sqrt(&arg);
            let repl = if let Some(n) = root_opt {
                format!("root({n}, {arg_c})")
            } else {
                format!("sqrt({arg_c})")
            };
            s = format!("{}{repl}{}", &s[..pos], &s[after..]);
        } else {
            break;
        }
    }
    s
}

fn convert_xrightarrow(input: &str) -> String {
    let mut s = input.to_owned();
    while let Some(pos) = s.find("\\xrightarrow") {
        if let Some((label, after)) = read_braced_group(&s, pos + 12) {
            s = format!(
                "{}attach(arrow.r.long, t: {label}){}",
                &s[..pos],
                &s[after..]
            );
        } else {
            break;
        }
    }
    s
}

fn convert_one_arg_fn(input: &str, cmd: &str, f: impl Fn(&str) -> String) -> String {
    let mut s = input.to_owned();
    while let Some(pos) = s.find(cmd) {
        let after_cmd = pos + cmd.len();
        if let Some(next_ch) = s[after_cmd..].chars().next()
            && next_ch.is_ascii_alphabetic()
        {
            break;
        }
        if let Some((arg, after)) = read_braced_group(&s, after_cmd) {
            let repl = f(&arg);
            s = format!("{}{repl}{}", &s[..pos], &s[after..]);
        } else {
            break;
        }
    }
    s
}

fn convert_scripts(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    let mut i = 0;
    while i < input.len() {
        let ch = input[i..].chars().next().unwrap();
        if (ch == '_' || ch == '^')
            && let Some((arg, after)) = read_braced_group(input, i + 1)
        {
            out.push(ch);
            out.push('(');
            out.push_str(&convert_scripts(&arg));
            out.push(')');
            i = after;
        } else {
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn convert_env(input: &str, env: &str, typst_head: &str) -> String {
    let begin_tag = format!("\\begin{{{env}}}");
    let end_tag = format!("\\end{{{env}}}");
    let mut s = input.to_owned();
    while let Some(start) = s.find(&begin_tag) {
        let body_start = start + begin_tag.len();
        let Some(rel_end) = s[body_start..].find(&end_tag) else {
            break;
        };
        let end = body_start + rel_end;
        let body = &s[body_start..end];
        let rows: Vec<String> = body
            .split("\\\\")
            .map(|r| r.trim().replace('&', ", "))
            .filter(|r| !r.is_empty())
            .collect();
        let repl = format!("{typst_head}, {})", rows.join("; "));
        s = format!("{}{repl}{}", &s[..start], &s[end + end_tag.len()..]);
    }
    s
}

fn convert_cases_env(input: &str) -> String {
    let begin_tag = "\\begin{cases}";
    let end_tag = "\\end{cases}";
    let mut s = input.to_owned();
    while let Some(start) = s.find(begin_tag) {
        let body_start = start + begin_tag.len();
        let Some(rel_end) = s[body_start..].find(end_tag) else {
            break;
        };
        let end = body_start + rel_end;
        let body = &s[body_start..end];
        let rows: Vec<String> = body
            .split("\\\\")
            .map(|r| r.trim().replace('&', " "))
            .filter(|r| !r.is_empty())
            .collect();
        let repl = format!("cases({})", rows.join(", "));
        s = format!("{}{repl}{}", &s[..start], &s[end + end_tag.len()..]);
    }
    s
}
