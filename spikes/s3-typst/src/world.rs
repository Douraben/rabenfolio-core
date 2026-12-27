//! Workspace-sandboxed `typst::World` implementation with path escape denial,
//! symlink blocking, timeout guard, and page-count cap (Contract 03 §1.4.1; ADR-0004).

use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration as TypstDuration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{LibraryExt, World};
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

pub const ERR_TYPST_SANDBOX_VIOLATION: &str = "ERR_TYPST_SANDBOX_VIOLATION";
pub const DEFAULT_TYPST_TIMEOUT_MS: u64 = 15_000;
pub const DEFAULT_TYPST_MAX_PAGES: usize = 2_000;

#[derive(Debug, Clone)]
pub struct SandboxLimits {
    pub timeout_ms: u64,
    pub max_pages: usize,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            timeout_ms: DEFAULT_TYPST_TIMEOUT_MS,
            max_pages: DEFAULT_TYPST_MAX_PAGES,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SandboxError {
    pub code: &'static str,
    pub message: String,
}

impl SandboxError {
    pub fn violation(message: impl Into<String>) -> Self {
        Self {
            code: ERR_TYPST_SANDBOX_VIOLATION,
            message: message.into(),
        }
    }
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SandboxError {}

/// Successful PDF compilation artifact and metrics.
#[derive(Debug, Clone)]
pub struct PdfBuildOutput {
    pub pdf_bytes: Vec<u8>,
    pub page_count: usize,
    pub elapsed_ms: f64,
}

/// Workspace-sandboxed `typst::World`.
/// Only allows reading files whose canonical path stays strictly under `workspace_root`.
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
    now_date: Datetime,
}

impl SandboxedTypstWorld {
    pub fn new(
        workspace_root: impl AsRef<Path>,
        main_markup: impl Into<String>,
        extra_font_bytes: &[Vec<u8>],
    ) -> Result<Self, SandboxError> {
        let root = std::fs::canonicalize(workspace_root.as_ref()).map_err(|e| {
            SandboxError::violation(format!(
                "invalid workspace root '{}': {e}",
                workspace_root.as_ref().display()
            ))
        })?;

        let main_id = FileId::new(RootedPath::new(
            VirtualRoot::Project,
            VirtualPath::new("main.typ").map_err(|e| SandboxError::violation(format!("{e:?}")))?,
        ));
        let main_source = Source::new(main_id, main_markup.into());

        let mut book = FontBook::new();
        let mut fonts = Vec::new();

        // Load bundled typst-assets fonts (Libertinus, New Computer Modern, DejaVu, etc.).
        for data in typst_assets::fonts() {
            let bytes = Bytes::new(data);
            for font in Font::iter(bytes) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }

        // Load explicitly provided local fonts (e.g. OFL Tibetan TTF and system CJK fallback).
        for data in extra_font_bytes {
            let bytes = Bytes::new(data.clone());
            for font in Font::iter(bytes) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }

        let library = LazyHash::new(typst::Library::default());
        let now_date = Datetime::from_ymd(2026, 12, 26).expect("valid date");

        Ok(Self {
            workspace_root: root,
            main_id,
            main_source,
            library,
            book: LazyHash::new(book),
            fonts,
            files: Mutex::new(HashMap::new()),
            sources: Mutex::new(HashMap::new()),
            violations: Mutex::new(Vec::new()),
            now_date,
        })
    }

    pub fn take_violations(&self) -> Vec<String> {
        std::mem::take(&mut *self.violations.lock().unwrap())
    }

    /// Resolve a virtual path strictly inside `self.workspace_root`.
    /// Blocks `..` traversal, absolute paths outside the workspace, and escaping symlinks.
    fn resolve_sandboxed(&self, id: FileId) -> FileResult<PathBuf> {
        let vpath_str = id.vpath().get_without_slash().to_owned();
        if vpath_str.is_empty() {
            let msg = "empty virtual path denied".to_owned();
            self.violations.lock().unwrap().push(msg);
            return Err(FileError::AccessDenied);
        }

        // Reject any explicit parent-dir traversal component before touching the FS.
        for comp in Path::new(&vpath_str).components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                let msg = format!("path traversal/escape blocked: '{vpath_str}'");
                self.violations.lock().unwrap().push(msg);
                return Err(FileError::AccessDenied);
            }
        }

        let candidate = self.workspace_root.join(&vpath_str);
        let canonical = match std::fs::canonicalize(&candidate) {
            Ok(p) => p,
            Err(e) => {
                // If symlink exists and points outside or broken, flag as violation conservatively.
                if let Ok(meta) = std::fs::symlink_metadata(&candidate)
                    && meta.file_type().is_symlink()
                {
                    let msg = format!("dangling/escaping symlink blocked: '{vpath_str}'");
                    self.violations.lock().unwrap().push(msg);
                    return Err(FileError::AccessDenied);
                }
                return Err(FileError::from_io(e, &candidate));
            }
        };

        if !canonical.starts_with(&self.workspace_root) {
            let msg = format!(
                "sandbox escape blocked: '{}' resolved outside workspace root",
                vpath_str
            );
            self.violations.lock().unwrap().push(msg);
            return Err(FileError::AccessDenied);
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
        Some(self.now_date)
    }
}

/// Compile Typst markup into PDF bytes inside the workspace sandbox with timeout & page limits.
pub fn compile_typst_to_pdf(
    workspace_root: &Path,
    main_markup: &str,
    extra_font_bytes: &[Vec<u8>],
    limits: &SandboxLimits,
) -> Result<PdfBuildOutput, SandboxError> {
    let root = workspace_root.to_path_buf();
    let markup = main_markup.to_owned();
    let fonts = extra_font_bytes.to_vec();
    let max_pages = limits.max_pages;
    let timeout_ms = limits.timeout_ms;

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let res = (|| -> Result<PdfBuildOutput, SandboxError> {
            let world = SandboxedTypstWorld::new(&root, markup, &fonts)?;
            let warned = typst::compile::<PagedDocument>(&world);
            let violations = world.take_violations();
            if !violations.is_empty() {
                return Err(SandboxError::violation(violations.join("; ")));
            }
            let doc = warned.output.map_err(|errs| {
                let msgs: Vec<String> = errs.iter().map(|e| e.message.to_string()).collect();
                let joined = msgs.join(" | ");
                if joined.contains("access denied") || joined.contains("sandbox") {
                    SandboxError::violation(joined)
                } else {
                    SandboxError {
                        code: ERR_TYPST_SANDBOX_VIOLATION,
                        message: format!("typst compile error: {joined}"),
                    }
                }
            })?;
            let page_count = doc.pages().len();
            if page_count > max_pages {
                return Err(SandboxError::violation(format!(
                    "output page count {page_count} exceeds max_pages limit {max_pages}"
                )));
            }
            let pdf_bytes = typst_pdf::pdf(&doc, &PdfOptions::default()).map_err(|errs| {
                let msgs: Vec<String> = errs.iter().map(|e| e.message.to_string()).collect();
                SandboxError::violation(format!("pdf export error: {}", msgs.join(" | ")))
            })?;
            Ok(PdfBuildOutput {
                pdf_bytes,
                page_count,
                elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            })
        })();
        let _ = tx.send(res);
    });

    match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
        Ok(res) => res,
        Err(_) => Err(SandboxError::violation(format!(
            "typst compilation exceeded {timeout_ms} ms timeout"
        ))),
    }
}

/// Fast syntax + layout check for a single Typst math snippet (`$ ... $`).
pub fn check_typst_math_compiles(
    typst_math: &str,
    extra_font_bytes: &[Vec<u8>],
) -> Result<(), String> {
    let snippet = format!("#set page(width: auto, height: auto, margin: 4pt)\n$ {typst_math} $\n");
    let world =
        SandboxedTypstWorld::new(".", snippet, extra_font_bytes).map_err(|e| e.to_string())?;
    let warned = typst::compile::<PagedDocument>(&world);
    warned.output.map(|_| ()).map_err(|errs| {
        errs.iter()
            .map(|e| e.message.to_string())
            .collect::<Vec<_>>()
            .join(" | ")
    })
}
