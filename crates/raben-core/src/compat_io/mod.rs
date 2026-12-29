//! Bidirectional traditional office format converters (`.xlsx <-> .csv` and `.docx <-> .md`).

pub mod docx;
pub mod xlsx;

pub use docx::{
    DocxExportResult, DocxImportResult, contains_tibetan, docx_to_markdown, markdown_to_docx,
};
pub use xlsx::{
    XlsxExportResult, XlsxImportResult, csv_to_xlsx, excel_1900_serial_to_iso_date,
    is_active_or_external_formula, xlsx_to_csv, xlsx_to_csv_with_formulas,
};
