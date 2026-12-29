//! Pure-Rust bidirectional `.docx <-> .md` converter (Phase 2.1).
//!
//! Preserves Tibetan Unicode (`U+0F00..=U+0FFF`) without NFC rewriting and emits
//! OOXML complex-script (`w:cs` / `w:szCs` / `w:lang w:bidi="bo-CN"`) properties
//! when Tibetan script is present.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use comrak::nodes::{AstNode, ListType, NodeValue};
use comrak::{Arena, Options, parse_document};
use quick_xml::Reader;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{ErrorCode, RabenError};

/// Guard against decompression bombs in untrusted `.docx` packages (64 MiB XML cap).
const MAX_DOCX_XML_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocxImportResult {
    pub input: String,
    pub output: String,
    pub paragraphs: usize,
    pub headings: usize,
    pub tables: usize,
    pub has_tibetan: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocxExportResult {
    pub input: String,
    pub output: String,
    pub paragraphs: usize,
    pub headings: usize,
    pub tables: usize,
    pub has_tibetan: bool,
}

/// Returns true if `text` contains any Unicode Tibetan block codepoint (`U+0F00..=U+0FFF`).
pub fn contains_tibetan(text: &str) -> bool {
    text.chars().any(|c| ('\u{0F00}'..='\u{0FFF}').contains(&c))
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn local_name(raw: &str) -> &str {
    match raw.rsplit_once(':') {
        Some((_, suffix)) => suffix,
        None => raw,
    }
}

/// Convert an OOXML `.docx` file to clean UTF-8 Markdown (preserving Tibetan verbatim without NFC).
pub fn docx_to_markdown(input: &Path, output: &Path) -> Result<DocxImportResult, RabenError> {
    let file = File::open(input).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to open docx {}: {e}", input.display()),
        )
    })?;
    let mut archive = ZipArchive::new(file).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_ENCODING_DECODE_FAILED,
            format!("invalid docx archive {}: {e}", input.display()),
        )
    })?;

    let mut doc_entry = archive.by_name("word/document.xml").map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_ENCODING_DECODE_FAILED,
            format!("docx missing word/document.xml: {e}"),
        )
    })?;
    if doc_entry.size() > MAX_DOCX_XML_BYTES {
        return Err(RabenError::new(
            ErrorCode::ERR_FILE_TOO_LARGE,
            "word/document.xml exceeds 64 MiB safety cap",
        ));
    }
    let mut xml_bytes = Vec::new();
    doc_entry
        .by_ref()
        .take(MAX_DOCX_XML_BYTES + 1)
        .read_to_end(&mut xml_bytes)
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_ENCODING_DECODE_FAILED,
                format!("failed reading word/document.xml: {e}"),
            )
        })?;
    if xml_bytes.len() as u64 > MAX_DOCX_XML_BYTES {
        return Err(RabenError::new(
            ErrorCode::ERR_FILE_TOO_LARGE,
            "word/document.xml exceeds 64 MiB decompressed cap",
        ));
    }

    let xml_str = String::from_utf8(xml_bytes).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_ENCODING_DECODE_FAILED,
            format!("word/document.xml is not valid UTF-8: {e}"),
        )
    })?;

    let (markdown, paragraphs, headings, tables) = parse_document_xml_to_markdown(&xml_str)?;
    let has_tibetan = contains_tibetan(&markdown);

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(output, markdown.as_bytes()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to write markdown {}: {e}", output.display()),
        )
    })?;

    Ok(DocxImportResult {
        input: input.display().to_string(),
        output: output.display().to_string(),
        paragraphs,
        headings,
        tables,
        has_tibetan,
    })
}

#[derive(Default)]
struct RunStyle {
    bold: bool,
    italic: bool,
    code: bool,
}

fn format_run(text: &str, style: &RunStyle) -> String {
    if text.is_empty() {
        return String::new();
    }
    if style.code {
        return format!("`{text}`");
    }
    match (style.bold, style.italic) {
        (true, true) => format!("***{text}***"),
        (true, false) => format!("**{text}**"),
        (false, true) => format!("*{text}*"),
        (false, false) => text.to_string(),
    }
}

fn heading_level_from_style(style_val: &str) -> Option<usize> {
    let lower = style_val.to_ascii_lowercase();
    if lower == "title" {
        return Some(1);
    }
    if lower == "subtitle" {
        return Some(2);
    }
    if let Some(rest) = lower
        .strip_prefix("heading")
        .or_else(|| lower.strip_prefix("heading "))
    {
        let trimmed = rest.trim();
        if let Ok(n) = trimmed.parse::<usize>()
            && (1..=6).contains(&n)
        {
            return Some(n);
        }
    }
    None
}

fn parse_document_xml_to_markdown(xml: &str) -> Result<(String, usize, usize, usize), RabenError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);

    let mut blocks: Vec<String> = Vec::new();
    let mut paragraphs = 0usize;
    let mut headings = 0usize;
    let mut tables = 0usize;

    let mut in_table = false;
    let mut current_table: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut in_cell = false;
    let mut cell_parts: Vec<String> = Vec::new();

    let mut in_para = false;
    let mut para_style = String::new();
    let mut para_is_list = false;
    let mut para_buf = String::new();

    let mut in_run = false;
    let mut run_style = RunStyle::default();
    let mut run_buf = String::new();
    let mut in_text = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "tbl" => {
                        in_table = true;
                        current_table.clear();
                    }
                    "tr" if in_table => {
                        current_row.clear();
                    }
                    "tc" if in_table => {
                        in_cell = true;
                        cell_parts.clear();
                    }
                    "p" => {
                        in_para = true;
                        para_style.clear();
                        para_is_list = false;
                        para_buf.clear();
                    }
                    "numPr" if in_para => {
                        para_is_list = true;
                    }
                    "r" if in_para => {
                        in_run = true;
                        run_style = RunStyle::default();
                        run_buf.clear();
                    }
                    "t" if in_run => {
                        in_text = true;
                    }
                    "pStyle" if in_para => {
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "val" {
                                para_style = attr.value.to_string();
                            }
                        }
                    }
                    "rStyle" if in_run => {
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "val" {
                                let v = attr.value.to_ascii_lowercase();
                                if v.contains("code") || v.contains("mono") {
                                    run_style.code = true;
                                }
                            }
                        }
                    }
                    "b" if in_run => {
                        run_style.bold = attr_enabled(e);
                    }
                    "i" if in_run => {
                        run_style.italic = attr_enabled(e);
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "pStyle" if in_para => {
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "val" {
                                para_style = attr.value.to_string();
                            }
                        }
                    }
                    "rStyle" if in_run => {
                        for attr in e.attributes().flatten() {
                            if local_name(attr.key.as_ref()) == "val" {
                                let v = attr.value.to_ascii_lowercase();
                                if v.contains("code") || v.contains("mono") {
                                    run_style.code = true;
                                }
                            }
                        }
                    }
                    "b" if in_run => {
                        run_style.bold = attr_enabled(e);
                    }
                    "i" if in_run => {
                        run_style.italic = attr_enabled(e);
                    }
                    "br" if in_run => {
                        run_buf.push('\n');
                    }
                    "tab" if in_run => {
                        run_buf.push('\t');
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) if in_text => {
                let decoded = quick_xml::escape::unescape(e.as_ref()).map_err(|err| {
                    RabenError::new(
                        ErrorCode::ERR_ENCODING_DECODE_FAILED,
                        format!("xml text unescape error: {err}"),
                    )
                })?;
                run_buf.push_str(&decoded);
            }
            Ok(Event::End(ref e)) => {
                let qname = e.name();
                let name = local_name(qname.as_ref());
                match name {
                    "t" => {
                        in_text = false;
                    }
                    "r" if in_run => {
                        para_buf.push_str(&format_run(&run_buf, &run_style));
                        run_buf.clear();
                        in_run = false;
                    }
                    "p" if in_para => {
                        let line = para_buf.trim_end().to_string();
                        if in_cell {
                            if !line.is_empty() {
                                cell_parts.push(line.replace('|', "\\|").replace('\n', " "));
                            }
                        } else if !line.is_empty() {
                            if let Some(lvl) = heading_level_from_style(&para_style) {
                                headings += 1;
                                blocks.push(format!("{} {}", "#".repeat(lvl), line));
                            } else if para_style.to_ascii_lowercase().contains("quote") {
                                paragraphs += 1;
                                blocks.push(format!("> {line}"));
                            } else if para_is_list {
                                paragraphs += 1;
                                blocks.push(format!("- {line}"));
                            } else {
                                paragraphs += 1;
                                blocks.push(line);
                            }
                        }
                        in_para = false;
                    }
                    "tc" if in_cell => {
                        current_row.push(cell_parts.join(" "));
                        in_cell = false;
                    }
                    "tr" if in_table => {
                        if !current_row.is_empty() {
                            current_table.push(std::mem::take(&mut current_row));
                        }
                    }
                    "tbl" if in_table => {
                        if !current_table.is_empty() {
                            tables += 1;
                            let cols = current_table.iter().map(Vec::len).max().unwrap_or(0);
                            if cols > 0 {
                                let mut md_tbl = Vec::new();
                                for (r_idx, row) in current_table.iter().enumerate() {
                                    let mut padded = row.clone();
                                    padded.resize(cols, String::new());
                                    md_tbl.push(format!("| {} |", padded.join(" | ")));
                                    if r_idx == 0 {
                                        let sep = vec!["---"; cols].join(" | ");
                                        md_tbl.push(format!("| {sep} |"));
                                    }
                                }
                                blocks.push(md_tbl.join("\n"));
                            }
                        }
                        in_table = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(RabenError::new(
                    ErrorCode::ERR_ENCODING_DECODE_FAILED,
                    format!("malformed word/document.xml: {e}"),
                ));
            }
            _ => {}
        }
    }

    let mut markdown = blocks.join("\n\n");
    if !markdown.is_empty() {
        markdown.push('\n');
    }
    Ok((markdown, paragraphs, headings, tables))
}

fn attr_enabled(e: &quick_xml::events::BytesStart<'_>) -> bool {
    for attr in e.attributes().flatten() {
        if local_name(attr.key.as_ref()) == "val" {
            let v = attr.value.to_ascii_lowercase();
            return v != "0" && v != "false" && v != "off";
        }
    }
    true
}

/// Convert a UTF-8 Markdown file to a standards-compliant OOXML `.docx` archive.
pub fn markdown_to_docx(input: &Path, output: &Path) -> Result<DocxExportResult, RabenError> {
    let md = std::fs::read_to_string(input).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read markdown {}: {e}", input.display()),
        )
    })?;
    let has_tibetan = contains_tibetan(&md);

    let arena = Arena::new();
    let mut opts = Options::default();
    opts.extension.table = true;
    opts.extension.strikethrough = true;
    opts.extension.tasklist = true;
    let root = parse_document(&arena, &md, &opts);

    let mut body_xml = String::new();
    let mut stats = DocxBuildStats::default();
    for child in root.children() {
        render_block_node(child, &mut body_xml, &mut stats, None);
    }

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
{body_xml}    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>
    </w:sectPr>
  </w:body>
</w:document>"#
    );

    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let out_file = File::create(output).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to create docx {}: {e}", output.display()),
        )
    })?;
    let mut zip = ZipWriter::new(out_file);
    let zip_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    write_zip_entry(&mut zip, "[Content_Types].xml", CONTENT_TYPES_XML, zip_opts)?;
    write_zip_entry(&mut zip, "_rels/.rels", ROOT_RELS_XML, zip_opts)?;
    write_zip_entry(
        &mut zip,
        "word/_rels/document.xml.rels",
        DOCUMENT_RELS_XML,
        zip_opts,
    )?;
    write_zip_entry(
        &mut zip,
        "word/styles.xml",
        &build_styles_xml(has_tibetan),
        zip_opts,
    )?;
    write_zip_entry(&mut zip, "word/document.xml", &document_xml, zip_opts)?;

    zip.finish().map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_ENCODING_DECODE_FAILED,
            format!("failed to finalize docx archive: {e}"),
        )
    })?;

    Ok(DocxExportResult {
        input: input.display().to_string(),
        output: output.display().to_string(),
        paragraphs: stats.paragraphs,
        headings: stats.headings,
        tables: stats.tables,
        has_tibetan,
    })
}

#[derive(Default)]
struct DocxBuildStats {
    paragraphs: usize,
    headings: usize,
    tables: usize,
}

fn write_zip_entry(
    zip: &mut ZipWriter<File>,
    name: &str,
    content: &str,
    opts: SimpleFileOptions,
) -> Result<(), RabenError> {
    zip.start_file(name, opts).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_ENCODING_DECODE_FAILED,
            format!("zip start_file {name}: {e}"),
        )
    })?;
    zip.write_all(content.as_bytes()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_ENCODING_DECODE_FAILED,
            format!("zip write {name}: {e}"),
        )
    })
}

fn render_block_node<'a>(
    node: &'a AstNode<'a>,
    out: &mut String,
    stats: &mut DocxBuildStats,
    style_override: Option<&str>,
) {
    match &node.data.borrow().value {
        NodeValue::Heading(h) => {
            stats.headings += 1;
            let lvl = h.level.clamp(1, 6);
            let style = format!("Heading{lvl}");
            let mut runs = String::new();
            render_inline_children(node, &mut runs, false, false, false);
            out.push_str(&format!(
                "    <w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{runs}</w:p>\n"
            ));
        }
        NodeValue::Paragraph => {
            stats.paragraphs += 1;
            let mut runs = String::new();
            render_inline_children(node, &mut runs, false, false, false);
            if let Some(st) = style_override {
                out.push_str(&format!(
                    "    <w:p><w:pPr><w:pStyle w:val=\"{st}\"/></w:pPr>{runs}</w:p>\n"
                ));
            } else {
                out.push_str(&format!("    <w:p>{runs}</w:p>\n"));
            }
        }
        NodeValue::BlockQuote => {
            for child in node.children() {
                render_block_node(child, out, stats, Some("Quote"));
            }
        }
        NodeValue::List(list) => {
            for (idx, item) in node.children().enumerate() {
                let prefix = match list.list_type {
                    ListType::Bullet => "• ".to_string(),
                    ListType::Ordered => format!("{}. ", list.start + idx),
                };
                for sub in item.children() {
                    if matches!(sub.data.borrow().value, NodeValue::Paragraph) {
                        stats.paragraphs += 1;
                        let mut runs = String::new();
                        emit_text_run(&prefix, &mut runs, false, false, false);
                        render_inline_children(sub, &mut runs, false, false, false);
                        out.push_str(&format!(
                            "    <w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr>{runs}</w:p>\n"
                        ));
                    } else {
                        render_block_node(sub, out, stats, None);
                    }
                }
            }
        }
        NodeValue::CodeBlock(cb) => {
            stats.paragraphs += 1;
            let mut runs = String::new();
            for (i, line) in cb.literal.lines().enumerate() {
                if i > 0 {
                    runs.push_str("<w:r><w:br/></w:r>");
                }
                emit_text_run(line, &mut runs, false, false, true);
            }
            out.push_str(&format!("    <w:p>{runs}</w:p>\n"));
        }
        NodeValue::Table(_) => {
            stats.tables += 1;
            out.push_str("    <w:tbl>\n");
            for row in node.children() {
                out.push_str("      <w:tr>\n");
                for cell in row.children() {
                    let mut runs = String::new();
                    render_inline_children(cell, &mut runs, false, false, false);
                    out.push_str(&format!("        <w:tc><w:p>{runs}</w:p></w:tc>\n"));
                }
                out.push_str("      </w:tr>\n");
            }
            out.push_str("    </w:tbl>\n");
        }
        _ => {
            for child in node.children() {
                render_block_node(child, out, stats, style_override);
            }
        }
    }
}

fn render_inline_children<'a>(
    node: &'a AstNode<'a>,
    out: &mut String,
    bold: bool,
    italic: bool,
    code: bool,
) {
    for child in node.children() {
        match &child.data.borrow().value {
            NodeValue::Text(t) => emit_text_run(t, out, bold, italic, code),
            NodeValue::Code(c) => emit_text_run(&c.literal, out, bold, italic, true),
            NodeValue::Strong(_) => render_inline_children(child, out, true, italic, code),
            NodeValue::Emph(_) => render_inline_children(child, out, bold, true, code),
            NodeValue::SoftBreak | NodeValue::LineBreak => {
                out.push_str("<w:r><w:br/></w:r>");
            }
            _ => render_inline_children(child, out, bold, italic, code),
        }
    }
}

fn emit_text_run(text: &str, out: &mut String, bold: bool, italic: bool, code: bool) {
    if text.is_empty() {
        return;
    }
    let tibetan = contains_tibetan(text);
    let mut rpr = String::new();
    if bold {
        rpr.push_str("<w:b/>");
    }
    if italic {
        rpr.push_str("<w:i/>");
    }
    if code {
        rpr.push_str("<w:rStyle w:val=\"CodeChar\"/>");
    }
    if tibetan {
        rpr.push_str(
            "<w:rFonts w:cs=\"Jomolhari\"/><w:szCs w:val=\"24\"/><w:lang w:bidi=\"bo-CN\"/>",
        );
    }
    let escaped = xml_escape(text);
    if rpr.is_empty() {
        out.push_str(&format!(
            "<w:r><w:t xml:space=\"preserve\">{escaped}</w:t></w:r>"
        ));
    } else {
        out.push_str(&format!(
            "<w:r><w:rPr>{rpr}</w:rPr><w:t xml:space=\"preserve\">{escaped}</w:t></w:r>"
        ));
    }
}

fn build_styles_xml(has_tibetan: bool) -> String {
    let cs_font = if has_tibetan {
        r#"<w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Jomolhari"/>"#
    } else {
        r#"<w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/>"#
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:rPr>{cs_font}<w:sz w:val="22"/><w:szCs w:val="24"/></w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:rPr><w:b/><w:sz w:val="36"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:rPr><w:b/><w:sz w:val="30"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:rPr><w:b/><w:sz w:val="26"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:rPr><w:i/></w:rPr></w:style>
  <w:style w:type="character" w:styleId="CodeChar"><w:name w:val="CodeChar"/><w:rPr><w:rFonts w:ascii="Courier New" w:hAnsi="Courier New"/></w:rPr></w:style>
</w:styles>"#
    )
}

const CONTENT_TYPES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

const ROOT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

const DOCUMENT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn docx_markdown_roundtrip_preserves_tibetan_and_tables() {
        let dir = tempdir().unwrap();
        let md_in = dir.path().join("report.md");
        let docx_path = dir.path().join("report.docx");
        let md_out = dir.path().join("roundtrip.md");

        let source = "# Q4 Report བོད་ཡིག\n\nRevenue grew **18%** with `raben`.\n\n| Region | Sales |\n| --- | --- |\n| Lhasa | 1200 |\n";
        std::fs::write(&md_in, source).unwrap();

        let exp = markdown_to_docx(&md_in, &docx_path).unwrap();
        assert_eq!(exp.headings, 1);
        assert_eq!(exp.tables, 1);
        assert!(exp.has_tibetan);

        // Verify OOXML contains Tibetan complex-script markup.
        let mut archive = ZipArchive::new(File::open(&docx_path).unwrap()).unwrap();
        let mut xml = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains(r#"w:cs="Jomolhari""#));
        assert!(xml.contains(r#"w:bidi="bo-CN""#));
        assert!(xml.contains("བོད་ཡིག"));

        let imp = docx_to_markdown(&docx_path, &md_out).unwrap();
        assert_eq!(imp.headings, 1);
        assert_eq!(imp.tables, 1);
        assert!(imp.has_tibetan);

        let rt = std::fs::read_to_string(&md_out).unwrap();
        assert!(rt.contains("# Q4 Report བོད་ཡིག"));
        assert!(rt.contains("**18%**"));
        assert!(rt.contains("`raben`"));
        assert!(rt.contains("| Lhasa | 1200 |"));
    }
}
