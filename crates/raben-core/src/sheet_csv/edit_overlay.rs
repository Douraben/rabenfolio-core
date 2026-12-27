//! Copy-on-Write Sheet edit overlay with sparse dirty cells, O(log N) row index mapping,
//! automatic bulk-edit promotion to `ColumnTransformLayer`, undo/redo history, and atomic
//! snapshot-first CSV saves preserving encoding/BOM/delimiter/line-ending (Contract 01).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use crate::error::{ErrorCode, RabenError};
use crate::sheet_csv::sniffer::{CsvDialect, encode_csv_preserving_dialect, sniff_and_decode_csv};
use crate::snapshot::SnapshotStore;
use crate::workspace::Workspace;

/// Maximum sparse dirty cell overrides before bulk edits auto-promote to a column transform.
pub const MAX_SPARSE_DIRTY_CELLS: usize = 100_000;

/// Logical-to-physical row mapping supporting insert and delete operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicalRowMap {
    /// `Some(phys_row)` references a base CSV row; `None` denotes a newly inserted row.
    entries: Vec<Option<usize>>,
}

impl LogicalRowMap {
    pub fn identity(base_row_count: usize) -> Self {
        Self {
            entries: (0..base_row_count).map(Some).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn physical_row(&self, logical_row: usize) -> Option<usize> {
        self.entries.get(logical_row).copied().flatten()
    }

    pub fn insert_blank(&mut self, logical_row: usize) {
        let idx = logical_row.min(self.entries.len());
        self.entries.insert(idx, None);
    }

    pub fn delete(&mut self, logical_row: usize) -> Option<Option<usize>> {
        if logical_row < self.entries.len() {
            Some(self.entries.remove(logical_row))
        } else {
            None
        }
    }
}

/// Vectorized column transform applied lazily without allocating per-cell dirty entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnTransform {
    ReplaceExact { find: String, replace: String },
    SetConstant { value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnTransformLayer {
    pub col_idx: usize,
    pub transform: ColumnTransform,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum EditAction {
    SetCell {
        row: usize,
        col: usize,
        old_value: Option<String>,
        new_value: String,
    },
    InsertRow {
        row: usize,
    },
    DeleteRow {
        row: usize,
        prev_phys: Option<usize>,
        removed_cells: Vec<(usize, String)>,
    },
    PushColumnTransform {
        layer: ColumnTransformLayer,
    },
}

/// In-memory copy-on-write overlay over an immutable base CSV table.
#[derive(Debug, Clone)]
pub struct SheetEditOverlay {
    pub headers: Vec<String>,
    pub dialect: CsvDialect,
    base_rows: Vec<Vec<String>>,
    row_map: LogicalRowMap,
    dirty_cells: BTreeMap<(usize, usize), String>,
    transforms: Vec<ColumnTransformLayer>,
    undo_stack: Vec<EditAction>,
    redo_stack: Vec<EditAction>,
}

impl SheetEditOverlay {
    pub fn from_csv_bytes(bytes: &[u8], locale: &str) -> Result<Self, RabenError> {
        let (decoded, dialect) = sniff_and_decode_csv(bytes, locale)?;
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(false)
            .delimiter(dialect.delimiter as u8)
            .from_reader(decoded.as_bytes());
        let mut rows: Vec<Vec<String>> = rdr
            .records()
            .flatten()
            .map(|r| r.iter().map(ToString::to_string).collect())
            .collect();
        let headers = if rows.is_empty() {
            Vec::new()
        } else {
            rows.remove(0)
        };
        let row_count = rows.len();
        Ok(Self {
            headers,
            dialect,
            base_rows: rows,
            row_map: LogicalRowMap::identity(row_count),
            dirty_cells: BTreeMap::new(),
            transforms: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        })
    }

    pub fn from_rows(headers: Vec<String>, rows: Vec<Vec<String>>, dialect: CsvDialect) -> Self {
        let row_count = rows.len();
        Self {
            headers,
            dialect,
            base_rows: rows,
            row_map: LogicalRowMap::identity(row_count),
            dirty_cells: BTreeMap::new(),
            transforms: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn row_count(&self) -> usize {
        self.row_map.len()
    }

    pub fn col_count(&self) -> usize {
        self.headers.len()
    }

    pub fn dirty_cell_count(&self) -> usize {
        self.dirty_cells.len()
    }

    pub fn transform_count(&self) -> usize {
        self.transforms.len()
    }

    pub fn is_dirty(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Return the effective string value of `(logical_row, col_idx)` after applying
    /// sparse dirty overrides and lazy column transform layers.
    pub fn effective_cell(&self, logical_row: usize, col_idx: usize) -> String {
        let mut val = if let Some(override_val) = self.dirty_cells.get(&(logical_row, col_idx)) {
            override_val.clone()
        } else if let Some(phys) = self.row_map.physical_row(logical_row) {
            self.base_rows
                .get(phys)
                .and_then(|r| r.get(col_idx))
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };

        for layer in &self.transforms {
            if layer.col_idx == col_idx {
                match &layer.transform {
                    ColumnTransform::ReplaceExact { find, replace } => {
                        if val == *find {
                            val = replace.clone();
                        }
                    }
                    ColumnTransform::SetConstant { value } => {
                        val = value.clone();
                    }
                }
            }
        }
        val
    }

    /// Set a single sparse cell override.
    pub fn set_cell(&mut self, logical_row: usize, col_idx: usize, value: String) {
        let old_value = self
            .dirty_cells
            .insert((logical_row, col_idx), value.clone());
        self.undo_stack.push(EditAction::SetCell {
            row: logical_row,
            col: col_idx,
            old_value,
            new_value: value,
        });
        self.redo_stack.clear();
    }

    /// Insert a blank logical row, shifting dirty-cell row indices below it.
    pub fn insert_row(&mut self, logical_row: usize) {
        let at = logical_row.min(self.row_map.len());
        self.row_map.insert_blank(at);
        let shifted: BTreeMap<(usize, usize), String> = std::mem::take(&mut self.dirty_cells)
            .into_iter()
            .map(|((r, c), v)| ((if r >= at { r + 1 } else { r }, c), v))
            .collect();
        self.dirty_cells = shifted;
        self.undo_stack.push(EditAction::InsertRow { row: at });
        self.redo_stack.clear();
    }

    /// Delete a logical row, capturing its dirty cells so undo restores them exactly.
    pub fn delete_row(&mut self, logical_row: usize) {
        let Some(prev_phys) = self.row_map.delete(logical_row) else {
            return;
        };
        let mut removed_cells = Vec::new();
        let mut shifted = BTreeMap::new();
        for ((r, c), v) in std::mem::take(&mut self.dirty_cells) {
            if r == logical_row {
                removed_cells.push((c, v));
            } else if r > logical_row {
                shifted.insert((r - 1, c), v);
            } else {
                shifted.insert((r, c), v);
            }
        }
        self.dirty_cells = shifted;
        self.undo_stack.push(EditAction::DeleteRow {
            row: logical_row,
            prev_phys,
            removed_cells,
        });
        self.redo_stack.clear();
    }

    /// Bulk-replace values in a column. Automatically promotes to `ColumnTransformLayer`
    /// when the table exceeds `MAX_SPARSE_DIRTY_CELLS` so memory stays bounded.
    pub fn bulk_replace_column(&mut self, col_idx: usize, find: &str, replace: &str) -> bool {
        if self.row_count() > MAX_SPARSE_DIRTY_CELLS
            || self.dirty_cells.len() >= MAX_SPARSE_DIRTY_CELLS
        {
            let layer = ColumnTransformLayer {
                col_idx,
                transform: ColumnTransform::ReplaceExact {
                    find: find.to_string(),
                    replace: replace.to_string(),
                },
            };
            self.transforms.push(layer.clone());
            self.undo_stack
                .push(EditAction::PushColumnTransform { layer });
            self.redo_stack.clear();
            return true;
        }

        let mut promoted = false;
        let rows = self.row_count();
        for r in 0..rows {
            if self.effective_cell(r, col_idx) == find {
                if self.dirty_cells.len() >= MAX_SPARSE_DIRTY_CELLS {
                    promoted = true;
                    break;
                }
                self.set_cell(r, col_idx, replace.to_string());
            }
        }
        if promoted {
            let layer = ColumnTransformLayer {
                col_idx,
                transform: ColumnTransform::ReplaceExact {
                    find: find.to_string(),
                    replace: replace.to_string(),
                },
            };
            self.transforms.push(layer.clone());
            self.undo_stack
                .push(EditAction::PushColumnTransform { layer });
            self.redo_stack.clear();
        }
        promoted
    }

    pub fn undo(&mut self) -> bool {
        let Some(action) = self.undo_stack.pop() else {
            return false;
        };
        match &action {
            EditAction::SetCell {
                row,
                col,
                old_value,
                ..
            } => {
                if let Some(old) = old_value {
                    self.dirty_cells.insert((*row, *col), old.clone());
                } else {
                    self.dirty_cells.remove(&(*row, *col));
                }
            }
            EditAction::InsertRow { row } => {
                self.row_map.delete(*row);
                let shifted: BTreeMap<(usize, usize), String> =
                    std::mem::take(&mut self.dirty_cells)
                        .into_iter()
                        .filter_map(|((r, c), v)| {
                            if r == *row {
                                None
                            } else if r > *row {
                                Some(((r - 1, c), v))
                            } else {
                                Some(((r, c), v))
                            }
                        })
                        .collect();
                self.dirty_cells = shifted;
            }
            EditAction::DeleteRow {
                row,
                prev_phys,
                removed_cells,
            } => {
                let idx = (*row).min(self.row_map.entries.len());
                self.row_map.entries.insert(idx, *prev_phys);
                let mut shifted: BTreeMap<(usize, usize), String> =
                    std::mem::take(&mut self.dirty_cells)
                        .into_iter()
                        .map(|((r, c), v)| ((if r >= idx { r + 1 } else { r }, c), v))
                        .collect();
                for (c, v) in removed_cells {
                    shifted.insert((idx, *c), v.clone());
                }
                self.dirty_cells = shifted;
            }
            EditAction::PushColumnTransform { .. } => {
                self.transforms.pop();
            }
        }
        self.redo_stack.push(action);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(action) = self.redo_stack.pop() else {
            return false;
        };
        match &action {
            EditAction::SetCell {
                row,
                col,
                new_value,
                ..
            } => {
                self.dirty_cells.insert((*row, *col), new_value.clone());
            }
            EditAction::InsertRow { row } => {
                self.row_map.insert_blank(*row);
                let shifted: BTreeMap<(usize, usize), String> =
                    std::mem::take(&mut self.dirty_cells)
                        .into_iter()
                        .map(|((r, c), v)| ((if r >= *row { r + 1 } else { r }, c), v))
                        .collect();
                self.dirty_cells = shifted;
            }
            EditAction::DeleteRow { row, .. } => {
                self.row_map.delete(*row);
                let shifted: BTreeMap<(usize, usize), String> =
                    std::mem::take(&mut self.dirty_cells)
                        .into_iter()
                        .filter_map(|((r, c), v)| {
                            if r == *row {
                                None
                            } else if r > *row {
                                Some(((r - 1, c), v))
                            } else {
                                Some(((r, c), v))
                            }
                        })
                        .collect();
                self.dirty_cells = shifted;
            }
            EditAction::PushColumnTransform { layer } => {
                self.transforms.push(layer.clone());
            }
        }
        self.undo_stack.push(action);
        true
    }

    /// Materialize the effective table into a CSV string preserving delimiter & line endings.
    pub fn materialize_csv_string(&self) -> Result<String, RabenError> {
        let mut wtr = csv::WriterBuilder::new()
            .delimiter(self.dialect.delimiter as u8)
            .terminator(csv::Terminator::Any(b'\n'))
            .from_writer(Vec::new());
        if !self.headers.is_empty() {
            wtr.write_record(&self.headers).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_TOO_LARGE,
                    format!("failed to serialize CSV header: {e}"),
                )
            })?;
        }
        let cols = self.headers.len();
        for r in 0..self.row_count() {
            let row: Vec<String> = (0..cols).map(|c| self.effective_cell(r, c)).collect();
            wtr.write_record(&row).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_TOO_LARGE,
                    format!("failed to serialize CSV row {r}: {e}"),
                )
            })?;
        }
        let bytes = wtr.into_inner().map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("failed to flush CSV writer: {e}"),
            )
        })?;
        let text = String::from_utf8(bytes).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("invalid UTF-8 in materialized CSV: {e}"),
            )
        })?;
        let encoded = encode_csv_preserving_dialect(&text, &self.dialect);
        // Return decoded string with normalized target line endings.
        let (out, _) = sniff_and_decode_csv(&encoded, "en")?;
        Ok(out)
    }

    /// Materialize the effective table preserving the original encoding, BOM, delimiter,
    /// and line endings as raw disk bytes.
    pub fn materialize_csv_bytes(&self) -> Result<Vec<u8>, RabenError> {
        let mut wtr = csv::WriterBuilder::new()
            .delimiter(self.dialect.delimiter as u8)
            .terminator(csv::Terminator::Any(b'\n'))
            .from_writer(Vec::new());
        if !self.headers.is_empty() {
            wtr.write_record(&self.headers).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_TOO_LARGE,
                    format!("failed to serialize CSV header: {e}"),
                )
            })?;
        }
        let cols = self.headers.len();
        for r in 0..self.row_count() {
            let row: Vec<String> = (0..cols).map(|c| self.effective_cell(r, c)).collect();
            wtr.write_record(&row).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_TOO_LARGE,
                    format!("failed to serialize CSV row {r}: {e}"),
                )
            })?;
        }
        let bytes = wtr.into_inner().map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("failed to flush CSV writer: {e}"),
            )
        })?;
        let text = String::from_utf8(bytes).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("invalid UTF-8 in materialized CSV: {e}"),
            )
        })?;
        Ok(encode_csv_preserving_dialect(&text, &self.dialect))
    }

    /// Save the materialized CSV atomically after capturing a workspace snapshot.
    pub fn save_atomic_with_snapshot(
        &self,
        ws: &Workspace,
        rel_path: &str,
        label: &str,
    ) -> Result<String, RabenError> {
        let resolved = ws.resolve_write(rel_path)?;
        let target: &Path = resolved.as_path();

        let store = SnapshotStore::open(ws.root());
        let snap = store.capture_pair(ws, rel_path, None, label)?;

        let out_bytes = self.materialize_csv_bytes()?;
        let parent = target.parent().ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("target has no parent dir: {}", target.display()),
            )
        })?;
        let tmp_name = format!(
            ".{}.raben-tmp-{}",
            target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("sheet.csv"),
            std::process::id()
        );
        let tmp_path = parent.join(tmp_name);
        let mut f = std::fs::File::create(&tmp_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("failed to create temp file {}: {e}", tmp_path.display()),
            )
        })?;
        f.write_all(&out_bytes).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("failed to write temp file {}: {e}", tmp_path.display()),
            )
        })?;
        f.sync_all().map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("failed to fsync temp file {}: {e}", tmp_path.display()),
            )
        })?;
        std::fs::rename(&tmp_path, target).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("failed to rename temp file to {}: {e}", target.display()),
            )
        })?;
        Ok(snap.snapshot_id)
    }
}
