//! Four-in-one single-binary size envelope probe (ADR-0003 / ADR-0004 / ADR-0012):
//! 1. Trimmed Polars + polars-sql + sqlparser
//! 2. Embedded Typst PDF engine
//! 3. ICU4X Tibetan (`bo`) collation
//! 4. Embedded full-block OFL Tibetan font (`NotoSerifTibetan-Regular.ttf`, ~599 KB)
//!
//! All four subsystems are reachable from `main()` so fat-LTO cannot dead-strip them.

#[cfg(feature = "use-mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use icu_collator::{Collator, options::CollatorOptions};
use icu_locale_core::locale;
use polars_core::prelude::*;
use polars_lazy::prelude::IntoLazy;
use polars_sql::SQLContext;
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;
use std::collections::HashMap;
use std::sync::Mutex;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration as TypstDuration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{LibraryExt, World};
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

/// Embedded full-block OFL Tibetan font (ADR-0012).
static TIBETAN_FONT_BYTES: &[u8] =
    include_bytes!("../../fixtures/fonts/NotoSerifTibetan-Regular.ttf");

struct EnvelopeWorld {
    main_id: FileId,
    main_source: Source,
    library: LazyHash<typst::Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    _cache: Mutex<HashMap<FileId, Bytes>>,
}

impl EnvelopeWorld {
    fn new(markup: &str) -> Self {
        let main_id = FileId::new(RootedPath::new(
            VirtualRoot::Project,
            VirtualPath::new("main.typ").expect("valid path"),
        ));
        let main_source = Source::new(main_id, markup.to_owned());
        let mut book = FontBook::new();
        let mut fonts = Vec::new();
        for data in typst_assets::fonts() {
            for font in Font::iter(Bytes::new(data)) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }
        for font in Font::iter(Bytes::new(TIBETAN_FONT_BYTES)) {
            book.push(font.info().clone());
            fonts.push(font);
        }
        Self {
            main_id,
            main_source,
            library: LazyHash::new(typst::Library::default()),
            book: LazyHash::new(book),
            fonts,
            _cache: Mutex::new(HashMap::new()),
        }
    }
}

impl World for EnvelopeWorld {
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
            Ok(self.main_source.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }
    fn file(&self, _id: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }
    fn today(&self, _offset: Option<TypstDuration>) -> Option<Datetime> {
        Datetime::from_ymd(2026, 12, 26)
    }
}

fn run_polars_sql() -> usize {
    let df = DataFrame::new(
        2,
        vec![
            Series::new("region".into(), ["APAC", "EMEA"]).into(),
            Series::new("rev".into(), [100.0_f64, 200.0_f64]).into(),
        ],
    )
    .expect("df");
    let stmts = Parser::parse_sql(&GenericDialect {}, "SELECT region, rev FROM self").unwrap();
    let sql = stmts[0].to_string();
    let mut ctx = SQLContext::new();
    ctx.register("self", df.lazy());
    ctx.execute(&sql).unwrap().collect().unwrap().height()
}

fn run_typst_pdf() -> usize {
    let world = EnvelopeWorld::new("= RabenFolio\n\nབསྒྲུབས་པའི་སྤྲུལ་སྐུ\n");
    let doc = typst::compile::<PagedDocument>(&world)
        .output
        .expect("typst compile");
    let pdf = typst_pdf::pdf(&doc, &PdfOptions::default()).expect("pdf export");
    pdf.len()
}

fn run_icu_bo_collation() -> String {
    let collator =
        Collator::try_new(locale!("bo").into(), CollatorOptions::default()).expect("bo collator");
    let mut words = ["ཧཱུྃ", "ཀ་", "བོད་"];
    words.sort_by(|a, b| collator.compare(a, b));
    words.join(",")
}

fn main() {
    let mode = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "--version".to_owned());
    match mode.as_str() {
        "--version" => println!(
            "s3-combined-envelope 0.1.0 (font={}B)",
            TIBETAN_FONT_BYTES.len()
        ),
        "sql" => println!("rows={}", run_polars_sql()),
        "pdf" => println!("pdf_bytes={}", run_typst_pdf()),
        "collate" => println!("sorted={}", run_icu_bo_collation()),
        "all" => println!(
            "rows={} pdf_bytes={} sorted={}",
            run_polars_sql(),
            run_typst_pdf(),
            run_icu_bo_collation()
        ),
        other => {
            eprintln!("usage: s3-combined-envelope [--version|sql|pdf|collate|all] (got {other})");
            std::process::exit(2);
        }
    }
}
