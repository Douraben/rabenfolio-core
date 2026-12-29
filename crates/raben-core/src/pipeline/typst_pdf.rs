//! Embedded Typst PDF engine with workspace-sandboxed `typst::World`, timeout/page-cap
//! enforcement (`ERR_TYPST_SANDBOX_VIOLATION`), AST-escaped Markdown/CSV rendering,
//! `data-raben-cite` lineage comments, and offline Chromium Deck PDF export
//! (Contract 03 §1.1.1, §1.4, §1.4.1, §1.6; ADR-0004).

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options, parse_document};
use regex::Regex;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration as TypstDuration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{LibraryExt, World};
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

use crate::deck_html::sanitize::{scan_active_content, strip_scripts_for_preview};
use crate::error::{ErrorCode, RabenError, Warning, WarningCode};
use crate::pipeline::delivery::{
    PageBand, PageChrome, base64_encode, is_reproducible_mode, parse_page_chrome,
};
use crate::pipeline::raben_view::{
    CitationEntry, ExpandedViewFragment, expand_raben_views_with_fragments,
};
use crate::sheet_csv::{ScalarParam, sniff_and_decode_csv};
use crate::workspace::Workspace;

pub const DEFAULT_TYPST_TIMEOUT_MS: u64 = 15_000;
pub const DEFAULT_TYPST_MAX_PAGES: usize = 2_000;

#[cfg(feature = "embedded_tibetan_font")]
const EMBEDDED_TIBETAN_FONT: &[u8] = include_bytes!("../../assets/fonts/Jomolhari-Regular.ttf");

/// Returns true when `text` contains CJK punctuation, Hangul, Kana, or Han ideographs.
fn contains_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{3000}'..='\u{30FF}'
                | '\u{3400}'..='\u{4DBF}'
                | '\u{4E00}'..='\u{9FFF}'
                | '\u{AC00}'..='\u{D7AF}'
                | '\u{F900}'..='\u{FAFF}'
                | '\u{FF00}'..='\u{FFEF}'
        )
    })
}

/// Probe a curated list of standard OS CJK font paths for interactive (non-reproducible) exports.
/// Reproducible builds skip host font discovery so output bytes remain identical across platforms.
fn discover_os_cjk_font_bytes() -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ];
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    #[cfg(all(unix, not(target_os = "macos")))]
    let candidates = [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
    ];
    #[cfg(not(any(unix, target_os = "windows")))]
    let candidates: [&str; 0] = [];

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path)
            && Font::iter(Bytes::new(bytes.clone())).next().is_some()
        {
            return Some(bytes);
        }
    }
    None
}

fn extract_font_families(font_blobs: &[Vec<u8>]) -> Vec<String> {
    let mut families = Vec::new();
    for data in font_blobs {
        let bytes = Bytes::new(data.clone());
        for font in Font::iter(bytes) {
            let family = font.info().family.clone();
            if !family.is_empty() && !families.contains(&family) {
                families.push(family);
            }
        }
    }
    families
}

fn build_typst_font_stack(extra_families: &[String]) -> String {
    let mut ordered = vec![
        "Libertinus Serif".to_string(),
        "Jomolhari".to_string(),
        "Noto Serif Tibetan".to_string(),
    ];
    for fam in extra_families {
        if !ordered.contains(fam) {
            ordered.push(fam.clone());
        }
    }
    let quoted: Vec<String> = ordered
        .iter()
        .map(|f| format!("\"{}\"", escape_typst_string(f)))
        .collect();
    format!("({})", quoted.join(", "))
}

#[derive(Debug, Clone)]
pub struct TypstExportOptions {
    pub timeout_ms: u64,
    pub max_pages: usize,
    pub strict: bool,
    pub reproducible: bool,
    pub verify_math_with_typst: bool,
    pub extra_font_bytes: Vec<Vec<u8>>,
    pub params: BTreeMap<String, ScalarParam>,
}

impl Default for TypstExportOptions {
    fn default() -> Self {
        Self {
            timeout_ms: DEFAULT_TYPST_TIMEOUT_MS,
            max_pages: DEFAULT_TYPST_MAX_PAGES,
            strict: false,
            reproducible: false,
            verify_math_with_typst: true,
            extra_font_bytes: Vec::new(),
            params: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TypstPdfResult {
    pub pdf_bytes: Vec<u8>,
    pub page_count: usize,
    pub elapsed_ms: f64,
    pub warnings: Vec<Warning>,
    pub citations: Vec<CitationEntry>,
}

fn epoch_to_typst_date(epoch_secs: i64) -> Datetime {
    let days = epoch_secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    let year = (if m <= 2 { y + 1 } else { y }) as i32;
    Datetime::from_ymd(year, m, d).unwrap_or_else(|| Datetime::from_ymd(2026, 12, 26).unwrap())
}

fn resolve_build_date(reproducible: bool) -> Datetime {
    if let Ok(raw) = std::env::var("SOURCE_DATE_EPOCH")
        && let Ok(secs) = raw.trim().parse::<i64>()
    {
        return epoch_to_typst_date(secs);
    }
    if reproducible {
        return Datetime::from_ymd(1970, 1, 1).expect("valid epoch date");
    }
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    epoch_to_typst_date(now_secs)
}

/// Workspace-sandboxed `typst::World` blocking `..` traversal, root escapes, and escaping symlinks.
pub struct SandboxedTypstWorld {
    workspace_root: PathBuf,
    main_id: FileId,
    main_source: Source,
    library: LazyHash<typst::Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    files: Mutex<HashMap<FileId, Bytes>>,
    sources: Mutex<HashMap<FileId, Source>>,
    violations: Mutex<Vec<String>>,
    build_date: Datetime,
}

impl SandboxedTypstWorld {
    pub fn new(
        workspace_root: impl AsRef<Path>,
        main_markup: impl Into<String>,
        extra_font_bytes: &[Vec<u8>],
        build_date: Datetime,
    ) -> Result<Self, RabenError> {
        let root = std::fs::canonicalize(workspace_root.as_ref()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
                format!(
                    "invalid workspace root '{}': {e}",
                    workspace_root.as_ref().display()
                ),
            )
        })?;
        let main_id = FileId::new(RootedPath::new(
            VirtualRoot::Project,
            VirtualPath::new("main.typ").map_err(|e| {
                RabenError::new(ErrorCode::ERR_TYPST_SANDBOX_VIOLATION, format!("{e:?}"))
            })?,
        ));
        let main_source = Source::new(main_id, main_markup.into());

        let mut book = FontBook::new();
        let mut fonts = Vec::new();
        // Priority: caller override fonts -> bundled OFL Tibetan font -> typst-assets defaults.
        for data in extra_font_bytes {
            let bytes = Bytes::new(data.clone());
            for font in Font::iter(bytes) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }
        #[cfg(feature = "embedded_tibetan_font")]
        {
            let bytes = Bytes::new(EMBEDDED_TIBETAN_FONT);
            for font in Font::iter(bytes) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }
        for data in typst_assets::fonts() {
            let bytes = Bytes::new(data);
            for font in Font::iter(bytes) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }

        Ok(Self {
            workspace_root: root,
            main_id,
            main_source,
            library: LazyHash::new(typst::Library::default()),
            book: LazyHash::new(book),
            fonts,
            files: Mutex::new(HashMap::new()),
            sources: Mutex::new(HashMap::new()),
            violations: Mutex::new(Vec::new()),
            build_date,
        })
    }

    pub fn take_violations(&self) -> Vec<String> {
        std::mem::take(&mut *self.violations.lock().unwrap())
    }

    fn resolve_sandboxed(&self, id: FileId) -> FileResult<PathBuf> {
        let vpath_str = id.vpath().get_without_slash().to_owned();
        if vpath_str.is_empty() {
            self.violations
                .lock()
                .unwrap()
                .push("empty virtual path denied".to_string());
            return Err(FileError::AccessDenied);
        }
        for comp in Path::new(&vpath_str).components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                self.violations
                    .lock()
                    .unwrap()
                    .push(format!("path traversal/escape blocked: '{vpath_str}'"));
                return Err(FileError::AccessDenied);
            }
        }
        let candidate = self.workspace_root.join(&vpath_str);
        let canonical = match std::fs::canonicalize(&candidate) {
            Ok(p) => p,
            Err(e) => {
                if let Ok(meta) = std::fs::symlink_metadata(&candidate)
                    && meta.file_type().is_symlink()
                {
                    self.violations
                        .lock()
                        .unwrap()
                        .push(format!("dangling/escaping symlink blocked: '{vpath_str}'"));
                    return Err(FileError::AccessDenied);
                }
                return Err(FileError::from_io(e, &candidate));
            }
        };
        if !canonical.starts_with(&self.workspace_root) {
            self.violations.lock().unwrap().push(format!(
                "sandbox escape blocked: '{vpath_str}' resolved outside workspace root"
            ));
            return Err(FileError::AccessDenied);
        }
        // Block Typst reads from protected control paths (`.git`, `.raben`, `.mcp.json`, etc.).
        if let Ok(rel) = canonical.strip_prefix(&self.workspace_root) {
            let comps: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect();
            let comp_refs: Vec<&str> = comps.iter().map(String::as_str).collect();
            if crate::workspace::sandbox::is_protected_control_path(&comp_refs) {
                self.violations.lock().unwrap().push(format!(
                    "protected control path blocked in TypstWorld: '{}'",
                    rel.display()
                ));
                return Err(FileError::AccessDenied);
            }
        }
        Ok(canonical)
    }
}

impl World for SandboxedTypstWorld {
    fn library(&self) -> &LazyHash<typst::Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }

    fn main(&self) -> FileId {
        self.main_id
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main_id {
            return Ok(self.main_source.clone());
        }
        if let Some(src) = self.sources.lock().unwrap().get(&id) {
            return Ok(src.clone());
        }
        let path = self.resolve_sandboxed(id)?;
        let text = std::fs::read_to_string(&path).map_err(|e| FileError::from_io(e, &path))?;
        let src = Source::new(id, text);
        self.sources.lock().unwrap().insert(id, src.clone());
        Ok(src)
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if let Some(bytes) = self.files.lock().unwrap().get(&id) {
            return Ok(bytes.clone());
        }
        let path = self.resolve_sandboxed(id)?;
        let data = std::fs::read(&path).map_err(|e| FileError::from_io(e, &path))?;
        let bytes = Bytes::new(data);
        self.files.lock().unwrap().insert(id, bytes.clone());
        Ok(bytes)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<TypstDuration>) -> Option<Datetime> {
        Some(self.build_date)
    }
}

/// Compile raw Typst markup inside `SandboxedTypstWorld` with timeout & page-count enforcement.
pub fn compile_typst_to_pdf(
    workspace_root: &Path,
    main_markup: &str,
    opts: &TypstExportOptions,
) -> Result<TypstPdfResult, RabenError> {
    let root = workspace_root.to_path_buf();
    let markup = main_markup.to_string();
    let fonts = opts.extra_font_bytes.clone();
    let timeout_ms = opts.timeout_ms.max(1);
    let max_pages = opts.max_pages;
    let build_date = resolve_build_date(is_reproducible_mode(opts.reproducible));

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let res = (|| -> Result<TypstPdfResult, RabenError> {
            let world = SandboxedTypstWorld::new(&root, markup, &fonts, build_date)?;
            let warned = typst::compile::<PagedDocument>(&world);
            let violations = world.take_violations();
            if !violations.is_empty() {
                return Err(RabenError::new(
                    ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
                    violations.join("; "),
                ));
            }
            let doc = warned.output.map_err(|errs| {
                let msgs: Vec<String> = errs.iter().map(|e| e.message.to_string()).collect();
                RabenError::new(
                    ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
                    format!("typst compile error: {}", msgs.join(" | ")),
                )
            })?;
            let page_count = doc.pages().len();
            if page_count > max_pages {
                return Err(RabenError::new(
                    ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
                    format!("output page count {page_count} exceeds max_pages limit {max_pages}"),
                ));
            }
            let pdf_bytes = typst_pdf::pdf(&doc, &PdfOptions::default()).map_err(|errs| {
                let msgs: Vec<String> = errs.iter().map(|e| e.message.to_string()).collect();
                RabenError::new(
                    ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
                    format!("pdf export error: {}", msgs.join(" | ")),
                )
            })?;
            Ok(TypstPdfResult {
                pdf_bytes,
                page_count,
                elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
                warnings: Vec::new(),
                citations: Vec::new(),
            })
        })();
        let _ = tx.send(res);
    });

    rx.recv_timeout(Duration::from_millis(timeout_ms))
        .map_err(|_| {
            RabenError::new(
                ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
                format!("typst compilation exceeded {timeout_ms} ms timeout"),
            )
        })?
}

/// Self-contained SVG preview returned by `deck_render_preview` (Phase D / 17th read-only MCP tool).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TypstSvgPreviewResult {
    pub svg: String,
    pub page_index: usize,
    pub page_count: usize,
    pub elapsed_ms: f64,
    pub renderer: String,
}

/// Render a single page of a workspace `.md`, `.csv`, or `.html` file as a self-contained SVG preview.
///
/// - `.md` / `.csv`: compiled via pure-Rust sandboxed `TypstWorld` + `typst-svg` (`renderer = "typst-svg"`).
/// - `.html` Deck: sanitized via `strip_scripts_for_preview` into a zero-script SVG slide preview card
///   (`renderer = "deck-sanitized-svg"`), keeping `raben-core` / `raben-mcp` decoupled from `apps/desktop`.
pub fn render_workspace_preview_svg(
    ws: &Workspace,
    rel_path: &str,
    page_index: usize,
    theme: &str,
) -> Result<TypstSvgPreviewResult, RabenError> {
    let t0 = Instant::now();
    let resolved = ws.resolve_read(rel_path)?;
    let lower = rel_path.to_ascii_lowercase();

    if lower.ends_with(".html") || lower.ends_with(".htm") {
        let raw = std::fs::read_to_string(resolved.as_path()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read {rel_path}: {e}"),
            )
        })?;
        let sanitized = strip_scripts_for_preview(&raw);
        let section_re = Regex::new(r"(?is)<section\b[^>]*>.*?</section>").expect("valid regex");
        let sections: Vec<&str> = section_re
            .find_iter(&sanitized)
            .map(|m| m.as_str())
            .collect();
        let page_count = sections.len().max(1);
        let clamped = page_index.min(page_count - 1);
        let snippet_src = sections.get(clamped).copied().unwrap_or(&sanitized);
        let tag_re = Regex::new(r"(?s)<[^>]+>").expect("valid regex");
        let plain = tag_re.replace_all(snippet_src, " ");
        let summary_text: String = plain
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(180)
            .collect();
        let safe_title = rel_path
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let safe_body = summary_text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540" width="960" height="540" role="img" aria-label="Deck slide preview"><rect width="960" height="540" fill="#fbf9f4" stroke="#1f4e79" stroke-width="2"/><text x="48" y="84" font-family="sans-serif" font-size="28" font-weight="700" fill="#162638">{safe_title} — Slide {slide_no}/{page_count}</text><text x="48" y="148" font-family="sans-serif" font-size="18" fill="#3a4c5e">{safe_body}</text></svg>"##,
            slide_no = clamped + 1,
        );
        return Ok(TypstSvgPreviewResult {
            svg,
            page_index: clamped,
            page_count,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            renderer: "deck-sanitized-svg".to_string(),
        });
    }

    let markup = if lower.ends_with(".csv") || lower.ends_with(".tsv") {
        let bytes = std::fs::read(resolved.as_path()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read {rel_path}: {e}"),
            )
        })?;
        let (decoded, _) = sniff_and_decode_csv(&bytes, &ws.config().locale)?;
        let lines: Vec<&str> = decoded.lines().take(25).collect();
        let escaped = escape_typst_text(&lines.join("\n"));
        format!(
            "#set page(paper: \"a4\", margin: 18mm)\n= {}\n\n```text\n{}\n```",
            escape_typst_text(rel_path),
            escaped
        )
    } else {
        let md = std::fs::read_to_string(resolved.as_path()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read {rel_path}: {e}"),
            )
        })?;
        let escaped = escape_typst_text(&md);
        format!(
            "#set page(paper: \"a4\", margin: 18mm)\n// theme: {}\n{}",
            escape_typst_text(theme),
            escaped
        )
    };

    let root = ws.root().to_path_buf();
    let build_date = resolve_build_date(true);
    let world = SandboxedTypstWorld::new(&root, markup, &[], build_date)?;
    let warned = typst::compile::<PagedDocument>(&world);
    let violations = world.take_violations();
    if !violations.is_empty() {
        return Err(RabenError::new(
            ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
            violations.join("; "),
        ));
    }
    let doc = warned.output.map_err(|errs| {
        let msgs: Vec<String> = errs.iter().map(|e| e.message.to_string()).collect();
        RabenError::new(
            ErrorCode::ERR_TYPST_SANDBOX_VIOLATION,
            format!("typst svg preview compile error: {}", msgs.join(" | ")),
        )
    })?;
    let page_count = doc.pages().len().max(1);
    let clamped = page_index.min(page_count - 1);
    let svg = typst_svg::svg(&doc.pages()[clamped], &typst_svg::SvgOptions::default());
    Ok(TypstSvgPreviewResult {
        svg,
        page_index: clamped,
        page_count,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        renderer: "typst-svg".to_string(),
    })
}

/// Escape plain text so untrusted characters (`#`, `$`, `@`, `<`, `>`, `\`, `/`, etc.)
/// can never inject Typst directives or open line/block comments.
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
            '/' => out.push_str("\\/"),
            other => out.push(other),
        }
    }
    out
}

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

fn split_frontmatter(md: &str) -> (BTreeMap<String, String>, &str) {
    let mut meta = BTreeMap::new();
    let Some(rest) = md
        .strip_prefix("---\n")
        .or_else(|| md.strip_prefix("---\r\n"))
    else {
        return (meta, md);
    };
    let Some(idx) = rest.find("\n---\n").or_else(|| rest.find("\r\n---\r\n")) else {
        return (meta, md);
    };
    let fm = &rest[..idx];
    let body_start = if rest[idx..].starts_with("\r\n---\r\n") {
        idx + 7
    } else {
        idx + 5
    };
    for line in fm.lines() {
        if !line.starts_with(' ')
            && let Some((k, v)) = line.trim().split_once(':')
        {
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                meta.insert(k.trim().to_string(), val.to_string());
            }
        }
    }
    (meta, &rest[body_start..])
}

/// Convert common LaTeX math expressions to Typst math syntax.
pub fn latex_to_typst_math(latex: &str) -> String {
    let mut s = latex.trim().to_string();
    s = s
        .replace("\\left", "")
        .replace("\\right", "")
        .replace("\\dfrac", "\\frac")
        .replace("\\tfrac", "\\frac");
    // Convert \frac{a}{b}
    while let Some(pos) = s.find("\\frac") {
        if let Some((num, after_num)) = read_braced(&s, pos + 5)
            && let Some((den, after_den)) = read_braced(&s, after_num)
        {
            s = format!("{}frac({num}, {den}){}", &s[..pos], &s[after_den..]);
        } else {
            break;
        }
    }
    // Convert \sqrt{x}
    while let Some(pos) = s.find("\\sqrt") {
        if let Some((arg, after)) = read_braced(&s, pos + 5) {
            s = format!("{}sqrt({arg}){}", &s[..pos], &s[after..]);
        } else {
            break;
        }
    }
    // Subscripts/superscripts
    let mut scripted = String::with_capacity(s.len() + 8);
    let mut i = 0;
    while i < s.len() {
        let ch = s[i..].chars().next().unwrap();
        if (ch == '_' || ch == '^')
            && let Some((arg, after)) = read_braced(&s, i + 1)
        {
            scripted.push(ch);
            scripted.push('(');
            scripted.push_str(&arg);
            scripted.push(')');
            i = after;
        } else {
            scripted.push(ch);
            i += ch.len_utf8();
        }
    }
    s = scripted;
    for (from, to) in [
        ("\\sum", "sum"),
        ("\\int", "integral"),
        ("\\prod", "product"),
        ("\\infty", "oo"),
        ("\\alpha", "alpha"),
        ("\\beta", "beta"),
        ("\\gamma", "gamma"),
        ("\\delta", "delta"),
        ("\\sigma", "sigma"),
        ("\\mu", "mu"),
        ("\\pi", "pi"),
        ("\\theta", "theta"),
        ("\\lambda", "lambda"),
        ("\\times", "times"),
        ("\\cdot", "dot.op"),
        ("\\leq", "<="),
        ("\\geq", ">="),
        ("\\neq", "!="),
        ("\\approx", "approx"),
        ("\\pm", "plus.minus"),
        ("\\to", "->"),
        ("\\rightarrow", "->"),
        ("\\Rightarrow", "=>"),
        ("\\partial", "partial"),
        ("\\nabla", "nabla"),
    ] {
        s = s.replace(from, to);
    }
    // Block Typst code-mode escape `#` inside math mode (`$$ #read(...) $$` AND `$$ \#read(...) $$`):
    // Normalize any `\#` sequences first (including `\\#` runs) so an attacker cannot pair `\` + `#`
    // into Typst line-break `\\` followed by unescaped `#read(...)`.
    let mut neutralized = String::with_capacity(s.len() + 8);
    let mut bs_count = 0usize;
    for ch in s.chars() {
        if ch == '\\' {
            bs_count += 1;
            neutralized.push('\\');
        } else if ch == '#' {
            // An odd number of preceding backslashes means `\#` (already escaped for Typst);
            // an even number means `#` is unescaped in Typst math mode, so add one backslash.
            if bs_count.is_multiple_of(2) {
                neutralized.push('\\');
            }
            neutralized.push('#');
            bs_count = 0;
        } else {
            bs_count = 0;
            neutralized.push(ch);
        }
    }
    neutralized.replace('{', "(").replace('}', ")")
}

fn read_braced(s: &str, start: usize) -> Option<(String, usize)> {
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
                return Some((s[content_start..j].to_string(), j + 1));
            }
        }
        j += 1;
    }
    None
}

fn check_math_compiles(
    workspace_root: &Path,
    typst_math: &str,
    extra_fonts: &[Vec<u8>],
    timeout_ms: u64,
) -> Result<(), String> {
    let snippet = format!("#set page(width: auto, height: auto, margin: 4pt)\n$ {typst_math} $\n");
    let root = workspace_root.to_path_buf();
    let fonts = extra_fonts.to_vec();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = (|| {
            let world = SandboxedTypstWorld::new(
                &root,
                snippet,
                &fonts,
                Datetime::from_ymd(2026, 12, 26).unwrap(),
            )
            .map_err(|e| e.to_string())?;
            typst::compile::<PagedDocument>(&world)
                .output
                .map(|_| ())
                .map_err(|errs| {
                    errs.iter()
                        .map(|e| e.message.to_string())
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
        })();
        let _ = tx.send(res);
    });
    rx.recv_timeout(Duration::from_millis(timeout_ms.max(1)))
        .map_err(|_| "math verification timed out".to_string())?
}

fn render_view_fragment_to_typst(frag: &ExpandedViewFragment) -> String {
    match frag {
        ExpandedViewFragment::Block {
            spec,
            result,
            cite_attr,
            ..
        } => {
            let title = spec.title.as_deref().unwrap_or(&spec.source);
            let mut s = format!(
                "\n#block(inset: 6pt, stroke: 0.5pt + rgb(\"#E4CEBC\"), fill: rgb(\"#FAF6F2\"))[\n  #strong[{}]\n",
                escape_typst_text(title)
            );
            if spec.render == "kpi" {
                let val = result
                    .rows
                    .first()
                    .and_then(|r| r.first())
                    .map(String::as_str)
                    .unwrap_or("—");
                s.push_str(&format!(
                    "  #text(size: 16pt, weight: \"bold\")[{}]\n",
                    escape_typst_text(val)
                ));
            } else if !result.columns.is_empty() {
                let ncols = result.columns.len();
                s.push_str(&format!(
                    "  #table(columns: {ncols}, stroke: 0.4pt + rgb(\"#E4CEBC\"), inset: 4pt,\n"
                ));
                for c in &result.columns {
                    s.push_str(&format!("    [#strong[{}]],\n", escape_typst_text(c)));
                }
                for row in &result.rows {
                    for cell in row {
                        s.push_str(&format!("    [{}],\n", escape_typst_text(cell)));
                    }
                }
                s.push_str("  )\n");
            }
            s.push_str(&format!(
                "  #text(size: 7pt, fill: rgb(\"#5A6775\"))[cite: {}]\n]\n\n",
                escape_typst_text(cite_attr)
            ));
            s
        }
        ExpandedViewFragment::Inline { formatted_text, .. } => escape_typst_text(formatted_text),
        ExpandedViewFragment::Error { code, message, .. } => format!(
            "#text(fill: rgb(\"#8A241E\"))[[{}] {}]",
            escape_typst_text(code),
            escape_typst_text(message)
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_typst_block<'a>(
    node: &'a AstNode<'a>,
    ws_root: &Path,
    out: &mut String,
    warnings: &mut Vec<Warning>,
    math_blocks: &[String],
    view_fragments: &[(String, ExpandedViewFragment)],
    opts: &TypstExportOptions,
    in_landscape: &mut bool,
) {
    match &node.data.borrow().value {
        NodeValue::Heading(h) => {
            out.push('\n');
            for _ in 0..h.level {
                out.push('=');
            }
            out.push(' ');
            render_typst_inlines(node, out, warnings, view_fragments);
            out.push_str("\n\n");
        }
        NodeValue::Paragraph => {
            let mut plain = String::new();
            collect_plain(node, &mut plain);
            let trimmed = plain.trim();
            if let Some((_, frag)) = view_fragments.iter().find(|(tok, _)| tok == trimmed) {
                out.push_str(&render_view_fragment_to_typst(frag));
                return;
            }
            if let Some(rest) = trimmed.strip_prefix("RABEN_MATH_BLOCK_")
                && let Some(idx_s) = rest.strip_suffix("_END")
                && let Ok(idx) = idx_s.parse::<usize>()
                && let Some(latex) = math_blocks.get(idx)
            {
                let tm = latex_to_typst_math(latex);
                let ok = if opts.verify_math_with_typst {
                    check_math_compiles(ws_root, &tm, &opts.extra_font_bytes, opts.timeout_ms)
                } else {
                    Ok(())
                };
                match ok {
                    Ok(()) => out.push_str(&format!("\n$ {tm} $\n\n")),
                    Err(_) => {
                        warnings.push(Warning::new(
                            WarningCode::W_FORMULA_FALLBACK_SVG,
                            format!("formula fell back from Typst math: {latex}"),
                        ));
                        out.push_str(&format!(
                            "\n#rect(width: 100%, stroke: 0.6pt + rgb(\"#E4CEBC\"), fill: rgb(\"#FBF8F4\"), inset: 6pt)[#raw(\"{}\")]\n\n",
                            escape_typst_string(latex)
                        ));
                    }
                }
                return;
            }
            render_typst_inlines(node, out, warnings, view_fragments);
            out.push_str("\n\n");
        }
        NodeValue::BlockQuote => {
            out.push_str("#block(inset: (left: 10pt, top: 4pt, bottom: 4pt), stroke: (left: 2.5pt + rgb(\"#00427C\")))[\n");
            for ch in node.children() {
                render_typst_block(
                    ch,
                    ws_root,
                    out,
                    warnings,
                    math_blocks,
                    view_fragments,
                    opts,
                    in_landscape,
                );
            }
            out.push_str("]\n\n");
        }
        NodeValue::List(_) => {
            for item in node.children() {
                out.push_str("- ");
                for ch in item.children() {
                    render_typst_block(
                        ch,
                        ws_root,
                        out,
                        warnings,
                        math_blocks,
                        view_fragments,
                        opts,
                        in_landscape,
                    );
                }
            }
            out.push('\n');
        }
        NodeValue::CodeBlock(cb) => {
            let lang = cb.info.trim().to_ascii_lowercase();
            if lang == "mermaid" {
                warnings.push(Warning::new(
                    WarningCode::W_MERMAID_NOT_RENDERED,
                    "Mermaid block rendered as monospace placeholder in PDF",
                ));
                out.push_str(&format!(
                    "#rect(width: 100%, stroke: 0.8pt + rgb(\"#9F7F65\"), fill: rgb(\"#FBF8F4\"), inset: 8pt)[#text(size: 8pt, weight: \"bold\", fill: rgb(\"#00427C\"))[Mermaid Diagram Placeholder (W_MERMAID_NOT_RENDERED)]\n\n#raw(\"{}\", block: true)]\n\n",
                    escape_typst_string(cb.literal.trim_end())
                ));
            } else {
                out.push_str(&format!(
                    "#raw(\"{}\", block: true)\n\n",
                    escape_typst_string(cb.literal.trim_end())
                ));
            }
        }
        NodeValue::Table(tbl) => {
            let ncols = tbl.alignments.len().max(1);
            out.push_str(&format!(
                "#table(\n  columns: {ncols},\n  stroke: 0.5pt + rgb(\"#E4CEBC\"),\n  inset: 5pt,\n  fill: (_, y) => if y == 0 {{ rgb(\"#F3E7DC\") }} else {{ rgb(\"#FFFFFF\") }},\n"
            ));
            for row in node.children() {
                for cell in row.children() {
                    out.push_str("  [");
                    render_typst_inlines(cell, out, warnings, view_fragments);
                    out.push_str("],\n");
                }
            }
            out.push_str(")\n\n");
        }
        NodeValue::HtmlBlock(hb) => {
            let raw = hb.literal.trim();
            if raw.contains("<!-- page: landscape -->") {
                if !*in_landscape {
                    *in_landscape = true;
                    out.push_str("\n#page(flipped: true)[\n");
                }
            } else if raw.contains("<!-- page: portrait -->") {
                if *in_landscape {
                    *in_landscape = false;
                    out.push_str("\n]\n\n");
                }
            } else if raw.contains("<!-- pagebreak -->") {
                out.push_str("\n#pagebreak()\n\n");
            } else {
                let lower = raw.to_ascii_lowercase();
                let stripped = strip_tags(raw);
                if lower.starts_with("<details") || lower.starts_with("<summary") {
                    out.push_str(&format!(
                        "#block(inset: 6pt, stroke: 0.5pt + rgb(\"#E4CEBC\"), fill: rgb(\"#FAF6F2\"))[{}]\n\n",
                        escape_typst_text(&stripped)
                    ));
                } else {
                    warnings.push(Warning::new(
                        WarningCode::W_RAW_HTML_DEGRADED,
                        format!(
                            "raw HTML block degraded to callout: {}",
                            raw.chars().take(60).collect::<String>()
                        ),
                    ));
                    out.push_str(&format!(
                        "#rect(width: 100%, stroke: 0.7pt + rgb(\"#9F7F65\"), fill: rgb(\"#FBF8F4\"), inset: 7pt)[#text(size: 8pt, fill: rgb(\"#5A6775\"))[[W_RAW_HTML_DEGRADED]]\n\n{}]\n\n",
                        escape_typst_text(&stripped)
                    ));
                }
            }
        }
        NodeValue::ThematicBreak(_) => {
            out.push_str("\n#line(length: 100%, stroke: 0.6pt + rgb(\"#E4CEBC\"))\n\n");
        }
        _ => {
            for ch in node.children() {
                render_typst_block(
                    ch,
                    ws_root,
                    out,
                    warnings,
                    math_blocks,
                    view_fragments,
                    opts,
                    in_landscape,
                );
            }
        }
    }
}

fn render_typst_inlines<'a>(
    node: &'a AstNode<'a>,
    out: &mut String,
    warnings: &mut Vec<Warning>,
    view_fragments: &[(String, ExpandedViewFragment)],
) {
    for child in node.children() {
        match &child.data.borrow().value {
            NodeValue::Text(t) => {
                let mut rest = t.as_ref();
                while let Some((pos, tok, frag)) = view_fragments
                    .iter()
                    .filter_map(|(tok, frag)| rest.find(tok.as_str()).map(|p| (p, tok, frag)))
                    .min_by_key(|(p, _, _)| *p)
                {
                    out.push_str(&escape_typst_text(&rest[..pos]));
                    out.push_str(&render_view_fragment_to_typst(frag));
                    rest = &rest[pos + tok.len()..];
                }
                out.push_str(&escape_typst_text(rest));
            }
            NodeValue::Code(c) => {
                out.push_str(&format!("#raw(\"{}\")", escape_typst_string(&c.literal)))
            }
            NodeValue::Strong(_) => {
                out.push_str("#strong[");
                render_typst_inlines(child, out, warnings, view_fragments);
                out.push(']');
            }
            NodeValue::Emph(_) => {
                out.push_str("#emph[");
                render_typst_inlines(child, out, warnings, view_fragments);
                out.push(']');
            }
            NodeValue::Link(_) => render_typst_inlines(child, out, warnings, view_fragments),
            NodeValue::SoftBreak => out.push(' '),
            NodeValue::LineBreak => out.push_str(" \\ "),
            NodeValue::HtmlInline(raw) => {
                let lower = raw.to_ascii_lowercase();
                match lower.as_str() {
                    "<br>" | "<br/>" | "<br />" => out.push_str(" \\ "),
                    "<sub>" => out.push_str("#sub["),
                    "<sup>" => out.push_str("#super["),
                    "<kbd>" => out.push_str("#box(stroke: 0.4pt, inset: (x: 2pt))["),
                    "<mark>" => out.push_str("#highlight["),
                    "<u>" => out.push_str("#underline["),
                    "</sub>" | "</sup>" | "</kbd>" | "</mark>" | "</u>" => out.push(']'),
                    _ if lower.starts_with("<img") => out.push_str("[image]"),
                    _ => warnings.push(Warning::new(
                        WarningCode::W_RAW_HTML_DEGRADED,
                        format!("inline HTML degraded: {raw}"),
                    )),
                }
            }
            _ => render_typst_inlines(child, out, warnings, view_fragments),
        }
    }
}

fn collect_plain<'a>(node: &'a AstNode<'a>, buf: &mut String) {
    match &node.data.borrow().value {
        NodeValue::Text(t) => buf.push_str(t.as_ref()),
        NodeValue::Code(c) => buf.push_str(&c.literal),
        NodeValue::SoftBreak | NodeValue::LineBreak => buf.push(' '),
        _ => {
            for ch in node.children() {
                collect_plain(ch, buf);
            }
        }
    }
}

fn strip_tags(raw: &str) -> String {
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
    out.trim().to_string()
}

fn format_typst_band_expr(band: &PageBand, chrome: &PageChrome, logo_rel: Option<&str>) -> String {
    let fmt_slot = |raw: Option<&String>| -> String {
        let Some(s) = raw else {
            return String::new();
        };
        let replaced = s
            .replace("{{title}}", chrome.title.as_deref().unwrap_or("RabenFolio"))
            .replace("{{author}}", chrome.author.as_deref().unwrap_or(""))
            .replace("{{section}}", "")
            .replace("{{date}}", chrome.date.as_deref().unwrap_or(""));
        // Support dynamic page / total_pages counters inside Typst context.
        let mut out = String::new();
        let mut rest = replaced.as_str();
        while let Some(pos) = rest
            .find("{{page}}")
            .into_iter()
            .chain(rest.find("{{total_pages}}"))
            .min()
        {
            out.push_str(&escape_typst_text(&rest[..pos]));
            if rest[pos..].starts_with("{{page}}") {
                out.push_str("#counter(page).display()");
                rest = &rest[pos + "{{page}}".len()..];
            } else {
                out.push_str("#counter(page).final().at(0)");
                rest = &rest[pos + "{{total_pages}}".len()..];
            }
        }
        out.push_str(&escape_typst_text(rest));
        out
    };
    let logo_expr = logo_rel
        .map(|p| {
            format!(
                "#image(\"{}\", height: 14pt) #h(0.5em) ",
                escape_typst_string(p)
            )
        })
        .unwrap_or_default();
    let left = fmt_slot(band.left.as_ref());
    let center = fmt_slot(band.center.as_ref());
    let right = fmt_slot(band.right.as_ref());
    format!(
        "context [ #set text(size: 8.5pt, fill: rgb(\"#5A6775\")); {logo_expr}{left} #h(1fr) {center} #h(1fr) {right} ]"
    )
}

/// Convert Markdown (with optional `raben-view` / `{{raben: ...}}` expansion) to PDF via embedded Typst.
pub fn md_to_typst_pdf(
    ws: &Workspace,
    md: &str,
    opts: &TypstExportOptions,
) -> Result<TypstPdfResult, RabenError> {
    let noop = crate::NoopProvider;
    md_to_typst_pdf_with_providers(ws, md, opts, &noop, &noop, &noop)
}

/// Convert Markdown to PDF via embedded Typst with optional host-injected
/// `ThemeProvider`, `BrandProvider`, and `DeliveryHook`.
pub fn md_to_typst_pdf_with_providers(
    ws: &Workspace,
    md: &str,
    opts: &TypstExportOptions,
    _theme_provider: &dyn crate::ThemeProvider,
    brand_provider: &dyn crate::BrandProvider,
    delivery_hook: &dyn crate::DeliveryHook,
) -> Result<TypstPdfResult, RabenError> {
    let export_ctx = crate::ExportContext {
        theme_id: "lapis-sand".to_string(),
        format: "pdf".to_string(),
    };
    let brand_json = brand_provider.resolve_brand_json(&export_ctx);
    let chrome = parse_page_chrome(md);
    if let Some(ref logo_rel) = chrome.logo {
        // Validate logo path through workspace sandbox (blocks escapes & protected paths).
        let _ = ws.resolve_read(logo_rel)?;
    }
    let (meta, _) = split_frontmatter(md);
    let title = chrome
        .title
        .clone()
        .or_else(|| meta.get("title").cloned())
        .unwrap_or_else(|| "RabenFolio Document".to_string());
    let author = chrome
        .author
        .clone()
        .or_else(|| meta.get("author").cloned())
        .unwrap_or_else(|| "RabenFolio".to_string());
    let lang = meta
        .get("lang")
        .cloned()
        .unwrap_or_else(|| "en".to_string());

    // Expand `raben-view` & inline `{{raben: ...}}` lineage entries into opaque tokens
    // so both native Typst rendering and comments stay safe against raw-HTML/comment injection.
    let expanded =
        expand_raben_views_with_fragments(ws, md, "lapis-sand", &opts.params, opts.strict)?;
    let citations = expanded.citations;
    let mut warnings = expanded.warnings;
    let (_, body) = split_frontmatter(&expanded.tokenized_markdown);

    let contains_bo = body.chars().any(|c| ('\u{0F00}'..='\u{0FFF}').contains(&c));
    let leading = if lang == "bo" || contains_bo {
        "0.95em"
    } else {
        "0.68em"
    };

    let header_expr = if let Some(ref h) = chrome.header {
        format_typst_band_expr(h, &chrome, chrome.logo.as_deref())
    } else if let Some(ref logo_rel) = chrome.logo {
        format!(
            "context [ #set text(size: 8.5pt, fill: rgb(\"#5A6775\")); #image(\"{}\", height: 14pt) #h(0.5em) {} #h(1fr) RabenFolio ]",
            escape_typst_string(logo_rel),
            escape_typst_text(&title)
        )
    } else {
        format!(
            "context [ #set text(size: 8.5pt, fill: rgb(\"#5A6775\")); {} #h(1fr) RabenFolio ]",
            escape_typst_text(&title)
        )
    };
    let footer_expr = if let Some(ref f) = chrome.footer {
        format_typst_band_expr(f, &chrome, None)
    } else {
        format!(
            "context [ #set text(size: 8.5pt, fill: rgb(\"#5A6775\")); {} #h(1fr) #counter(page).display(\"1 / 1\", both: true) ]",
            escape_typst_text(&author)
        )
    };

    let mut watermark_clause = String::new();
    let mut legal_footer_clause = String::new();
    let mut brand_cover_markup = String::new();
    if let Some(ref brand) = brand_json {
        if let Some(wm) = brand.get("watermark_text").and_then(|v| v.as_str())
            && !wm.trim().is_empty()
        {
            watermark_clause = format!(
                ",\n  background: rotate(-28deg)[#text(size: 36pt, fill: rgb(\"#88888833\"))[#strong[{}]]]",
                escape_typst_text(wm)
            );
        }
        if let Some(legal) = brand.get("legal_footer").and_then(|v| v.as_str())
            && !legal.trim().is_empty()
        {
            legal_footer_clause = format!(
                "\n#v(1fr)\n#line(length: 100%, stroke: 0.4pt + rgb(\"#E4CEBC\"))\n#text(size: 8pt, fill: rgb(\"#5A6775\"))[{}]\n",
                escape_typst_text(legal)
            );
        }
        if let Some(template) = brand.get("cover_template").and_then(|v| v.as_str()) {
            let company = brand
                .get("company_name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            brand_cover_markup = format!(
                "// cover_template: {}\n#block(inset: (bottom: 12pt), stroke: (bottom: 1.5pt + rgb(\"#3B5B82\")))[\n  #text(size: 16pt, weight: \"bold\")[{}]\n  #linebreak()\n  #text(size: 9pt, fill: rgb(\"#5A6775\"))[{}]\n]\n#v(10pt)\n",
                escape_typst_string(template),
                escape_typst_text(&title),
                escape_typst_text(company),
            );
        }
    }

    let effective_reproducible = is_reproducible_mode(opts.reproducible);
    let mut effective_opts = opts.clone();
    if !effective_reproducible
        && (contains_cjk(&title) || contains_cjk(&author) || contains_cjk(body))
        && let Some(cjk_bytes) = discover_os_cjk_font_bytes()
    {
        effective_opts.extra_font_bytes.push(cjk_bytes);
    }
    let font_stack =
        build_typst_font_stack(&extract_font_families(&effective_opts.extra_font_bytes));

    let mut markup = format!(
        "// RabenFolio Typst PDF Pipeline (ADR-0004)\n\
#set document(title: \"{title}\", author: \"{author}\")\n\
#set page(paper: \"a4\", margin: (top: 2cm, bottom: 2cm, left: 1.8cm, right: 1.8cm),\n\
  header: {header_expr},\n\
  footer: {footer_expr}{watermark_clause}\n\
)\n\
#set text(font: {font_stack}, size: 10pt, fill: rgb(\"#162638\"))\n\
#set par(leading: {leading})\n\n{brand_cover_markup}",
        title = escape_typst_string(&title),
        author = escape_typst_string(&author),
    );
    for cite in &citations {
        // Strip CR/LF so untrusted paths can never break out of a Typst line comment.
        let safe_comment = cite.cite_attr.replace(['\r', '\n'], " ");
        markup.push_str(&format!("// data-raben-cite: {safe_comment}\n"));
    }

    let math_re = Regex::new(r"(?s)\$\$\s*\n?(.*?)\n?\s*\$\$").expect("valid math regex");
    let mut math_blocks = Vec::new();
    let body_tokenized = math_re.replace_all(body, |caps: &regex::Captures<'_>| {
        let idx = math_blocks.len();
        math_blocks.push(caps[1].trim().to_string());
        format!("\n\nRABEN_MATH_BLOCK_{idx}_END\n\n")
    });

    let arena = Arena::new();
    let mut cm_opts = Options::default();
    cm_opts.extension.table = true;
    cm_opts.extension.strikethrough = true;
    cm_opts.render.r#unsafe = true;
    let root = parse_document(&arena, &body_tokenized, &cm_opts);

    let mut in_landscape = false;
    for child in root.children() {
        render_typst_block(
            child,
            ws.root(),
            &mut markup,
            &mut warnings,
            &math_blocks,
            &expanded.fragments,
            opts,
            &mut in_landscape,
        );
    }
    if in_landscape {
        markup.push_str("\n]\n");
    }

    if opts.strict {
        for w in &warnings {
            match w.code {
                WarningCode::W_MERMAID_NOT_RENDERED => {
                    return Err(RabenError::new(
                        ErrorCode::ERR_MERMAID_RENDERER_UNAVAILABLE,
                        w.message.clone(),
                    ));
                }
                WarningCode::W_RAW_HTML_DEGRADED => {
                    return Err(RabenError::new(
                        ErrorCode::ERR_CHANGESET_DEPENDENT_STALE,
                        w.message.clone(),
                    )
                    .with_detail("reason", "raw_html_degraded"));
                }
                _ => {}
            }
        }
    }

    if !legal_footer_clause.is_empty() {
        markup.push_str(&legal_footer_clause);
    }

    let mut res = compile_typst_to_pdf(ws.root(), &markup, &effective_opts)?;
    res.warnings = warnings;
    res.citations = citations;
    delivery_hook.after_export(&export_ctx, &title);
    Ok(res)
}

/// Export a CSV file to a landscape paginated PDF via embedded Typst (repeated header row).
pub fn csv_to_typst_pdf(
    ws: &Workspace,
    csv_rel: &str,
    opts: &TypstExportOptions,
) -> Result<TypstPdfResult, RabenError> {
    let noop = crate::NoopProvider;
    csv_to_typst_pdf_with_providers(ws, csv_rel, opts, &noop, &noop, &noop)
}

/// Export a CSV file to a landscape paginated PDF via embedded Typst with optional host-injected
/// `ThemeProvider`, `BrandProvider`, and `DeliveryHook`.
pub fn csv_to_typst_pdf_with_providers(
    ws: &Workspace,
    csv_rel: &str,
    opts: &TypstExportOptions,
    _theme_provider: &dyn crate::ThemeProvider,
    brand_provider: &dyn crate::BrandProvider,
    delivery_hook: &dyn crate::DeliveryHook,
) -> Result<TypstPdfResult, RabenError> {
    let export_ctx = crate::ExportContext {
        theme_id: "lapis-sand".to_string(),
        format: "pdf".to_string(),
    };
    let brand_json = brand_provider.resolve_brand_json(&export_ctx);
    let resolved = ws.resolve_read(csv_rel)?;
    let raw = std::fs::read(resolved.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {csv_rel}: {e}"),
        )
    })?;
    let (decoded, dialect) = sniff_and_decode_csv(&raw, &ws.config().locale)?;
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .delimiter(dialect.delimiter as u8)
        .from_reader(decoded.as_bytes());
    let rows: Vec<Vec<String>> = rdr
        .records()
        .flatten()
        .take(2_000)
        .map(|r| r.iter().map(ToString::to_string).collect())
        .collect();
    let ncols = rows.first().map(|r| r.len()).unwrap_or(1).max(1);

    let wm_clause = brand_json
        .as_ref()
        .and_then(|b| b.get("watermark_text"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|wm| {
            format!(
                ", background: rotate(-28deg)[#text(size: 32pt, fill: rgb(\"#88888833\"))[#strong[{}]]]",
                escape_typst_text(wm)
            )
        })
        .unwrap_or_default();

    let effective_reproducible = is_reproducible_mode(opts.reproducible);
    let mut effective_opts = opts.clone();
    if !effective_reproducible
        && (contains_cjk(csv_rel) || contains_cjk(&decoded))
        && let Some(cjk_bytes) = discover_os_cjk_font_bytes()
    {
        effective_opts.extra_font_bytes.push(cjk_bytes);
    }
    let font_stack =
        build_typst_font_stack(&extract_font_families(&effective_opts.extra_font_bytes));

    let mut markup = format!(
        "#set page(paper: \"a4\", flipped: true, margin: 1.5cm{wm_clause})\n\
#set text(font: {font_stack}, size: 8.5pt, fill: rgb(\"#162638\"))\n\
= {}\n\n\
#table(\n  columns: {ncols},\n  stroke: 0.4pt + rgb(\"#E4CEBC\"),\n  inset: 4pt,\n  fill: (_, y) => if y == 0 {{ rgb(\"#F3E7DC\") }} else {{ rgb(\"#FFFFFF\") }},\n",
        escape_typst_text(csv_rel)
    );
    if let Some(header) = rows.first() {
        markup.push_str("  table.header(");
        for h in header {
            markup.push_str(&format!("[#strong[{}]],", escape_typst_text(h)));
        }
        markup.push_str("),\n");
    }
    for row in rows.iter().skip(1) {
        for cell in row {
            markup.push_str(&format!("  [{}],\n", escape_typst_text(cell)));
        }
    }
    markup.push_str(")\n");

    let res = compile_typst_to_pdf(ws.root(), &markup, &effective_opts)?;
    delivery_hook.after_export(&export_ctx, csv_rel);
    Ok(res)
}

/// Detect a usable headless Chromium binary following Contract 03 §1.4 precedence.
pub fn find_headless_chromium(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = override_path
        && p.exists()
    {
        return Some(p.to_path_buf());
    }
    if let Ok(env_p) = std::env::var("RABEN_BROWSER_PATH") {
        let p = PathBuf::from(env_p);
        if p.exists() {
            return Some(p);
        }
    }
    #[cfg(target_os = "macos")]
    let candidates = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
    ];
    #[cfg(target_os = "linux")]
    let candidates = [
        "google-chrome",
        "chromium",
        "chromium-browser",
        "microsoft-edge",
    ];
    #[cfg(target_os = "windows")]
    let candidates = ["chrome.exe", "msedge.exe", "brave.exe"];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_absolute() && p.exists() {
            return Some(p);
        }
        if let Ok(out) = Command::new("which").arg(c).output()
            && out.status.success()
        {
            let found = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !found.is_empty() {
                return Some(PathBuf::from(found));
            }
        }
    }
    None
}

/// Pre-sanitize HTML (inline workspace-relative images as `data:` URIs, strip scripts + inject
/// strict CSP unless `allow_scripts`) before rendering Deck HTML -> PDF with network-isolated Chromium.
pub fn deck_html_to_pdf_sandboxed(
    ws: &Workspace,
    html_rel: &str,
    out_abs: &Path,
    browser_override: Option<&Path>,
    allow_scripts: bool,
) -> Result<(Vec<Warning>, PathBuf), RabenError> {
    let resolved = ws.resolve_read(html_rel)?;
    let html = std::fs::read_to_string(resolved.as_path()).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("failed to read {html_rel}: {e}"),
        )
    })?;
    let warnings = scan_active_content(&html);

    // Sandbox-inline relative <img src="..."> (single or double quotes) as base64 data URIs;
    // block http(s)://, file://, protocol-relative //, and escape paths.
    let img_re =
        Regex::new(r#"(?i)(<img[^>]*\ssrc=)(?:"([^"]+)"|'([^']+)')"#).expect("valid img regex");
    let base_dir = Path::new(html_rel).parent().unwrap_or(Path::new(""));
    let inlined = img_re.replace_all(&html, |caps: &regex::Captures<'_>| {
        let raw_src = caps
            .get(2)
            .or_else(|| caps.get(3))
            .map(|m| m.as_str())
            .unwrap_or("")
            .trim();
        let lower_src = raw_src.to_ascii_lowercase();
        if lower_src.starts_with("data:image/") {
            return caps[0].to_string();
        }
        if lower_src.starts_with("http://")
            || lower_src.starts_with("https://")
            || lower_src.starts_with("file://")
            || lower_src.starts_with("data:")
            || lower_src.starts_with("//")
        {
            return format!("{}\"\"", &caps[1]);
        }
        let rel = base_dir.join(raw_src).to_string_lossy().replace('\\', "/");
        if let Ok(r) = ws.resolve_read(&rel)
            && let Ok(bytes) = std::fs::read(r.as_path())
        {
            let mime = match r
                .as_path()
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "svg" => "image/svg+xml",
                "webp" => "image/webp",
                _ => "application/octet-stream",
            };
            let b64 = base64_encode(&bytes);
            return format!("{}\"data:{mime};base64,{b64}\"", &caps[1]);
        }
        format!("{}\"\"", &caps[1])
    });

    let prepared = if allow_scripts {
        inlined.into_owned()
    } else {
        strip_scripts_for_preview(&inlined)
    };

    let Some(browser) = find_headless_chromium(browser_override) else {
        return Err(RabenError::new(
            ErrorCode::ERR_PDF_BROWSER_NOT_FOUND,
            "No headless Chromium-based browser found for Deck HTML -> PDF export (set --browser-path or RABEN_BROWSER_PATH)",
        ));
    };

    // Unpredictable temp file created with `create_new` (mode 0600 on Unix).
    let mut rand_bytes = [0u8; 12];
    getrandom::fill(&mut rand_bytes).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PDF_BROWSER_NOT_FOUND,
            format!("OS CSPRNG error creating temp HTML: {e}"),
        )
    })?;
    let rand_hex: String = rand_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let tmp_html = std::env::temp_dir().join(format!("raben-deck-pdf-{rand_hex}.html"));
    {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp_html).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create temp HTML: {e}"),
            )
        })?;
        f.write_all(prepared.as_bytes()).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_html);
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write temp HTML: {e}"),
            )
        })?;
    }
    let status = Command::new(&browser)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-pdf-header-footer",
            "--block-new-web-contents",
            "--disable-background-networking",
            "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1",
            "--virtual-time-budget=5000",
            &format!("--print-to-pdf={}", out_abs.display()),
            &format!("file://{}", tmp_html.display()),
        ])
        .status();
    let _ = std::fs::remove_file(&tmp_html);
    match status {
        Ok(s) if s.success() && out_abs.exists() => Ok((warnings, out_abs.to_path_buf())),
        Ok(s) => Err(RabenError::new(
            ErrorCode::ERR_PDF_BROWSER_NOT_FOUND,
            format!("Chromium exited with status {s}"),
        )),
        Err(e) => Err(RabenError::new(
            ErrorCode::ERR_PDF_BROWSER_NOT_FOUND,
            format!("failed to launch Chromium {}: {e}", browser.display()),
        )),
    }
}
