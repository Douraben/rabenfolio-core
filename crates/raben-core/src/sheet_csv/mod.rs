//! Sheet (`.csv` / `.tsv`) sniffer, AST-sandboxed SQL engine, and deterministic sidecars.

#[cfg(feature = "full")]
pub mod collation;
#[cfg(feature = "full")]
pub mod edit_overlay;
#[cfg(feature = "full")]
pub mod engine;
#[cfg(feature = "full")]
pub mod sidecar;
pub mod sniffer;
#[cfg(feature = "full")]
pub mod sql_sandbox;

#[cfg(feature = "full")]
pub use crate::formula;
#[cfg(feature = "full")]
pub use collation::{compare_tibetan_bo, sort_rows_with_collation, tibetan_sort_key};
#[cfg(feature = "full")]
pub use edit_overlay::{
    ColumnTransform, ColumnTransformLayer, LogicalRowMap, MAX_SPARSE_DIRTY_CELLS, SheetEditOverlay,
};
#[cfg(feature = "full")]
pub use engine::{
    AnalysisEngine, ColumnProfile, CsvProfile, MAX_PROFILE_SAMPLE_ROWS, MAX_SQL_RESULT_BYTES,
    MAX_SQL_RESULT_ROWS, PolarsAnalysisEngine, SqlQueryResult,
};
#[cfg(feature = "full")]
pub use sidecar::{PrintPageConfig, SheetSidecar};
pub use sniffer::{
    CsvDialect, contains_tibetan_digits, encode_csv_preserving_dialect, normalize_european_cell,
    sniff_and_decode_csv,
};
#[cfg(feature = "full")]
pub use sql_sandbox::{MAX_CROSS_JOIN_ROWS, ScalarParam, validate_and_bind_sql};
