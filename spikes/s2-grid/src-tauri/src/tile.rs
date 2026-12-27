//! Binary columnar tile encoder, sparse edit overlay, and directional prefetch
//! planner for Spike S2 (`ADR-0008`).

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::RwLock;
use std::time::Instant;

use polars_core::prelude::{AnyValue, DataFrame, DataType};
use polars_io::prelude::{CsvReadOptions, SerReader};
use serde::Serialize;

pub const TILE_ROWS: usize = 64;
pub const TILE_COLS: usize = 32;

pub const FRAME_MAGIC: &[u8; 4] = b"RFTL";
pub const FRAME_VERSION: u16 = 1;
pub const FRAME_HEADER_BYTES: usize = 32;

pub const FRAME_FLAG_HAS_OVERLAY: u16 = 1 << 0;
pub const FRAME_FLAG_HAS_FORMULAS: u16 = 1 << 1;

pub const CELL_FLAG_NUMERIC: u32 = 1 << 0;
pub const CELL_FLAG_EDITED: u32 = 1 << 1;
pub const CELL_FLAG_FORMULA: u32 = 1 << 2;
pub const CELL_FLAG_TIBETAN: u32 = 1 << 3;

const CELL_LEN_MASK: u32 = 0x00FF_FFFF;

#[derive(Debug, Clone)]
pub struct CellOverride {
    pub value: String,
    pub formula: Option<String>,
}

#[derive(Debug, Default)]
pub struct SheetEditOverlay {
    cells: HashMap<(u32, u16), CellOverride>,
}

impl SheetEditOverlay {
    pub fn seed_demo_formulas(&mut self) {
        // Seed two formula overrides so ARIA formula announcements are verifiable immediately.
        self.cells.insert(
            (0, 12),
            CellOverride {
                value: "75869.64".to_string(),
                formula: Some("=J2*K2*(1-L2)".to_string()),
            },
        );
        self.cells.insert(
            (1, 14),
            CellOverride {
                value: "0.3182".to_string(),
                formula: Some("=(M3-N3)/M3".to_string()),
            },
        );
    }

    pub fn set(&mut self, row: u32, col: u16, value: String, formula: Option<String>) {
        self.cells
            .insert((row, col), CellOverride { value, formula });
    }

    pub fn get(&self, row: u32, col: u16) -> Option<&CellOverride> {
        self.cells.get(&(row, col))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TileJson {
    pub tile_row: u32,
    pub tile_col: u32,
    pub row_count: usize,
    pub col_count: usize,
    pub tibetan_rows: Vec<usize>,
    pub columns: Vec<Vec<String>>,
    pub flags: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CellMeta {
    pub row: u32,
    pub col: u16,
    pub value: String,
    pub formula: Option<String>,
    pub is_edited: bool,
    pub is_numeric: bool,
    pub has_tibetan: bool,
}

pub struct SheetEngine {
    df: DataFrame,
    overlay: RwLock<SheetEditOverlay>,
    headers: Vec<String>,
    is_numeric_col: Vec<bool>,
    pub csv_path: String,
    pub load_ms: f64,
}

impl SheetEngine {
    pub fn load_csv(path: &Path) -> Result<Self, String> {
        let start = Instant::now();
        let df = CsvReadOptions::default()
            .with_has_header(true)
            .with_infer_schema_length(Some(1000))
            .try_into_reader_with_file_path(Some(path.to_path_buf()))
            .map_err(|e| format!("failed to open CSV {}: {e}", path.display()))?
            .finish()
            .map_err(|e| format!("failed to parse CSV {}: {e}", path.display()))?;
        let load_ms = start.elapsed().as_secs_f64() * 1000.0;

        let headers = df
            .get_column_names()
            .iter()
            .map(|name| name.to_string())
            .collect();
        let is_numeric_col = df
            .columns()
            .iter()
            .map(|col| is_numeric_dtype(col.dtype()))
            .collect();

        let mut overlay = SheetEditOverlay::default();
        overlay.seed_demo_formulas();

        Ok(Self {
            df,
            overlay: RwLock::new(overlay),
            headers,
            is_numeric_col,
            csv_path: path.display().to_string(),
            load_ms,
        })
    }

    pub fn row_count(&self) -> u32 {
        self.df.height() as u32
    }

    pub fn col_count(&self) -> u16 {
        self.df.width() as u16
    }

    pub fn headers(&self) -> &[String] {
        &self.headers
    }

    pub fn max_tile_row(&self) -> u32 {
        let rows = self.df.height();
        if rows == 0 {
            0
        } else {
            ((rows - 1) / TILE_ROWS) as u32
        }
    }

    pub fn set_cell_edit(
        &self,
        row: u32,
        col: u16,
        value: String,
        formula: Option<String>,
    ) -> Result<(), String> {
        if (row as usize) >= self.df.height() || (col as usize) >= self.df.width() {
            return Err(format!("cell ({row}, {col}) out of bounds"));
        }
        let mut overlay = self
            .overlay
            .write()
            .map_err(|_| "overlay lock poisoned".to_string())?;
        overlay.set(row, col, value, formula);
        Ok(())
    }

    pub fn get_cell_meta(&self, row: u32, col: u16) -> Result<CellMeta, String> {
        if (row as usize) >= self.df.height() || (col as usize) >= self.df.width() {
            return Err(format!("cell ({row}, {col}) out of bounds"));
        }
        let overlay = self
            .overlay
            .read()
            .map_err(|_| "overlay lock poisoned".to_string())?;
        let is_numeric = self
            .is_numeric_col
            .get(col as usize)
            .copied()
            .unwrap_or(false);
        if let Some(ov) = overlay.get(row, col) {
            let has_tibetan = contains_tibetan(&ov.value);
            return Ok(CellMeta {
                row,
                col,
                value: ov.value.clone(),
                formula: ov.formula.clone(),
                is_edited: true,
                is_numeric,
                has_tibetan,
            });
        }
        let value = self.read_df_cell(row as usize, col as usize);
        let has_tibetan = contains_tibetan(&value);
        Ok(CellMeta {
            row,
            col,
            value,
            formula: None,
            is_edited: false,
            is_numeric,
            has_tibetan,
        })
    }

    /// Encode a `64 x 32` tile slice as a Little-Endian Binary Columnar Frame v1.
    pub fn encode_tile_binary(&self, tile_row: u32, tile_col: u32) -> Result<Vec<u8>, String> {
        let (row_start, row_count, col_start, col_count) = self.tile_bounds(tile_row, tile_col)?;

        let slice = self.df.slice(row_start as i64, row_count);
        let columns = slice.columns();
        let overlay = self
            .overlay
            .read()
            .map_err(|_| "overlay lock poisoned".to_string())?;

        let cell_count = col_count * row_count;
        let index_bytes = cell_count * 8;
        let mut index = Vec::with_capacity(index_bytes);
        let mut pool = Vec::with_capacity(cell_count * 12);
        let mut tibetan_row_mask: u64 = 0;
        let mut frame_flags: u16 = 0;
        let mut scratch = String::with_capacity(64);

        for c_off in 0..col_count {
            let abs_col = col_start + c_off;
            let col = &columns[abs_col];
            let col_is_numeric = self.is_numeric_col.get(abs_col).copied().unwrap_or(false);

            for r_off in 0..row_count {
                let abs_row = (row_start + r_off) as u32;
                let mut cell_flags: u32 = if col_is_numeric { CELL_FLAG_NUMERIC } else { 0 };

                let text_slice: &str = if let Some(ov) = overlay.get(abs_row, abs_col as u16) {
                    frame_flags |= FRAME_FLAG_HAS_OVERLAY;
                    cell_flags |= CELL_FLAG_EDITED;
                    if ov.formula.is_some() {
                        frame_flags |= FRAME_FLAG_HAS_FORMULAS;
                        cell_flags |= CELL_FLAG_FORMULA;
                    }
                    ov.value.as_str()
                } else {
                    scratch.clear();
                    write_any_value(col.get(r_off).unwrap_or(AnyValue::Null), &mut scratch);
                    scratch.as_str()
                };

                if contains_tibetan(text_slice) {
                    cell_flags |= CELL_FLAG_TIBETAN;
                    tibetan_row_mask |= 1u64 << r_off;
                }

                let offset = pool.len() as u32;
                let raw_bytes = text_slice.as_bytes();
                let clamped_len = raw_bytes.len().min(CELL_LEN_MASK as usize);
                pool.extend_from_slice(&raw_bytes[..clamped_len]);

                let packed = (clamped_len as u32 & CELL_LEN_MASK) | (cell_flags << 24);
                index.extend_from_slice(&offset.to_le_bytes());
                index.extend_from_slice(&packed.to_le_bytes());
            }
        }

        let mut out = Vec::with_capacity(FRAME_HEADER_BYTES + index.len() + pool.len());
        out.extend_from_slice(FRAME_MAGIC);
        out.extend_from_slice(&FRAME_VERSION.to_le_bytes());
        out.extend_from_slice(&frame_flags.to_le_bytes());
        out.extend_from_slice(&tile_row.to_le_bytes());
        out.extend_from_slice(&tile_col.to_le_bytes());
        out.extend_from_slice(&(row_count as u16).to_le_bytes());
        out.extend_from_slice(&(col_count as u16).to_le_bytes());
        out.extend_from_slice(&tibetan_row_mask.to_le_bytes());
        out.extend_from_slice(&(pool.len() as u32).to_le_bytes());
        out.extend_from_slice(&index);
        out.extend_from_slice(&pool);

        Ok(out)
    }

    /// Build an equivalent JSON tile payload for apples-to-apples IPC comparison.
    pub fn fetch_tile_json(&self, tile_row: u32, tile_col: u32) -> Result<TileJson, String> {
        let (row_start, row_count, col_start, col_count) = self.tile_bounds(tile_row, tile_col)?;

        let slice = self.df.slice(row_start as i64, row_count);
        let columns_ref = slice.columns();
        let overlay = self
            .overlay
            .read()
            .map_err(|_| "overlay lock poisoned".to_string())?;

        let mut columns = Vec::with_capacity(col_count);
        let mut flags = Vec::with_capacity(col_count);
        let mut tibetan_mask: u64 = 0;

        for c_off in 0..col_count {
            let abs_col = col_start + c_off;
            let col = &columns_ref[abs_col];
            let col_is_numeric = self.is_numeric_col.get(abs_col).copied().unwrap_or(false);
            let mut col_vals = Vec::with_capacity(row_count);
            let mut col_flags = Vec::with_capacity(row_count);

            for r_off in 0..row_count {
                let abs_row = (row_start + r_off) as u32;
                let mut f: u8 = if col_is_numeric {
                    CELL_FLAG_NUMERIC as u8
                } else {
                    0
                };
                let val = if let Some(ov) = overlay.get(abs_row, abs_col as u16) {
                    f |= CELL_FLAG_EDITED as u8;
                    if ov.formula.is_some() {
                        f |= CELL_FLAG_FORMULA as u8;
                    }
                    ov.value.clone()
                } else {
                    let mut s = String::new();
                    write_any_value(col.get(r_off).unwrap_or(AnyValue::Null), &mut s);
                    s
                };
                if contains_tibetan(&val) {
                    f |= CELL_FLAG_TIBETAN as u8;
                    tibetan_mask |= 1u64 << r_off;
                }
                col_vals.push(val);
                col_flags.push(f);
            }
            columns.push(col_vals);
            flags.push(col_flags);
        }

        let tibetan_rows = (0..row_count)
            .filter(|r| (tibetan_mask & (1u64 << r)) != 0)
            .collect();

        Ok(TileJson {
            tile_row,
            tile_col,
            row_count,
            col_count,
            tibetan_rows,
            columns,
            flags,
        })
    }

    fn tile_bounds(
        &self,
        tile_row: u32,
        tile_col: u32,
    ) -> Result<(usize, usize, usize, usize), String> {
        let row_start = (tile_row as usize).saturating_mul(TILE_ROWS);
        let col_start = (tile_col as usize).saturating_mul(TILE_COLS);
        if row_start >= self.df.height() {
            return Err(format!("tile_row {tile_row} out of range"));
        }
        if col_start >= self.df.width() {
            return Err(format!("tile_col {tile_col} out of range"));
        }
        let row_count = (self.df.height() - row_start).min(TILE_ROWS);
        let col_count = (self.df.width() - col_start).min(TILE_COLS);
        Ok((row_start, row_count, col_start, col_count))
    }

    fn read_df_cell(&self, row: usize, col: usize) -> String {
        let mut s = String::new();
        let val = self.df.columns()[col].get(row).unwrap_or(AnyValue::Null);
        write_any_value(val, &mut s);
        s
    }
}

/// Compute ordered viewport + directional `+/-2` screen prefetch tile coordinates.
pub fn compute_prefetch_tiles(
    tile_row: u32,
    tile_col: u32,
    scroll_dir: i8,
    viewport_tile_rows: u32,
    max_tile_row: u32,
) -> Vec<(u32, u32)> {
    let vp = viewport_tile_rows.max(1);
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    let mut push_unique = |r: u32| {
        if r <= max_tile_row && seen.insert((r, tile_col)) {
            out.push((r, tile_col));
        }
    };

    // Visible viewport tiles always ship first so canvas fills immediately.
    for offset in 0..vp {
        push_unique(tile_row.saturating_add(offset));
    }

    let prefetch_span = vp.saturating_mul(2);
    if scroll_dir > 0 {
        for offset in 1..=prefetch_span {
            push_unique(tile_row.saturating_add(vp - 1).saturating_add(offset));
        }
        for offset in 1..=vp {
            push_unique(tile_row.saturating_sub(offset));
        }
    } else if scroll_dir < 0 {
        for offset in 1..=prefetch_span {
            push_unique(tile_row.saturating_sub(offset));
        }
        for offset in 1..=vp {
            push_unique(tile_row.saturating_add(vp - 1).saturating_add(offset));
        }
    } else {
        for offset in 1..=prefetch_span {
            push_unique(tile_row.saturating_add(vp - 1).saturating_add(offset));
            push_unique(tile_row.saturating_sub(offset));
        }
    }

    out
}

pub fn contains_tibetan(s: &str) -> bool {
    s.chars().any(|c| ('\u{0F00}'..='\u{0FFF}').contains(&c))
}

fn is_numeric_dtype(dt: &DataType) -> bool {
    dt.is_primitive_numeric()
}

fn write_any_value(val: AnyValue<'_>, out: &mut String) {
    use std::fmt::Write;
    match val {
        AnyValue::Null => {}
        AnyValue::String(s) => out.push_str(s),
        AnyValue::StringOwned(s) => out.push_str(s.as_str()),
        AnyValue::Boolean(b) => out.push_str(if b { "true" } else { "false" }),
        other => {
            let _ = write!(out, "{other}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars_core::df;

    fn make_engine() -> SheetEngine {
        let df = df!(
            "order_id" => &["ORD-1", "ORD-2", "ORD-3"],
            "name" => &["Alpha", "ཧཱུྃ་བོད་ཡིག", "Gamma"],
            "revenue" => &[100.5f64, 200.25f64, 300.0f64],
        )
        .expect("df");
        let headers = df
            .get_column_names()
            .iter()
            .map(|n| n.to_string())
            .collect();
        let is_numeric_col = df
            .columns()
            .iter()
            .map(|c| is_numeric_dtype(c.dtype()))
            .collect();
        SheetEngine {
            df,
            overlay: RwLock::new(SheetEditOverlay::default()),
            headers,
            is_numeric_col,
            csv_path: "mem.csv".to_string(),
            load_ms: 0.0,
        }
    }

    #[test]
    fn binary_frame_roundtrip_and_tibetan_mask() {
        let engine = make_engine();
        engine
            .set_cell_edit(2, 2, "999.99".to_string(), Some("=SUM(C2:C3)".to_string()))
            .expect("edit");

        let bytes = engine.encode_tile_binary(0, 0).expect("encode");
        assert!(bytes.len() > FRAME_HEADER_BYTES);
        assert_eq!(&bytes[0..4], FRAME_MAGIC);
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), FRAME_VERSION);
        let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
        assert_ne!(flags & FRAME_FLAG_HAS_OVERLAY, 0);
        assert_ne!(flags & FRAME_FLAG_HAS_FORMULAS, 0);

        let row_count = u16::from_le_bytes([bytes[16], bytes[17]]) as usize;
        let col_count = u16::from_le_bytes([bytes[18], bytes[19]]) as usize;
        assert_eq!((row_count, col_count), (3, 3));

        let tibetan_mask = u64::from_le_bytes(bytes[20..28].try_into().unwrap());
        assert_eq!(tibetan_mask, 1u64 << 1);

        let pool_start = FRAME_HEADER_BYTES + row_count * col_count * 8;
        let pool_len = u32::from_le_bytes(bytes[28..32].try_into().unwrap()) as usize;
        assert_eq!(pool_start + pool_len, bytes.len());
        let pool = &bytes[pool_start..];

        let read_cell = |col: usize, row: usize| -> (String, u32) {
            let entry = FRAME_HEADER_BYTES + (col * row_count + row) * 8;
            let off = u32::from_le_bytes(bytes[entry..entry + 4].try_into().unwrap()) as usize;
            let packed = u32::from_le_bytes(bytes[entry + 4..entry + 8].try_into().unwrap());
            let len = (packed & CELL_LEN_MASK) as usize;
            let cflags = packed >> 24;
            (
                std::str::from_utf8(&pool[off..off + len])
                    .unwrap()
                    .to_string(),
                cflags,
            )
        };

        assert_eq!(read_cell(1, 1).0, "ཧཱུྃ་བོད་ཡིག");
        assert_ne!(read_cell(1, 1).1 & CELL_FLAG_TIBETAN, 0);
        let (edited_val, edited_flags) = read_cell(2, 2);
        assert_eq!(edited_val, "999.99");
        assert_ne!(edited_flags & CELL_FLAG_EDITED, 0);
        assert_ne!(edited_flags & CELL_FLAG_FORMULA, 0);
        assert_ne!(edited_flags & CELL_FLAG_NUMERIC, 0);

        // Underlying DataFrame remains immutable.
        assert_eq!(engine.read_df_cell(2, 2), "300.0");
    }

    #[test]
    fn prefetch_tiles_are_clamped_ordered_and_unique() {
        let down = compute_prefetch_tiles(10, 0, 1, 2, 100);
        assert_eq!(down[0], (10, 0));
        assert_eq!(down[1], (11, 0));
        // Forward prefetch of 2 screens (4 tiles).
        assert_eq!(&down[2..6], &[(12, 0), (13, 0), (14, 0), (15, 0)]);
        let unique: HashSet<_> = down.iter().copied().collect();
        assert_eq!(unique.len(), down.len());

        let edge = compute_prefetch_tiles(0, 0, -1, 2, 2);
        assert_eq!(edge, vec![(0, 0), (1, 0), (2, 0)]);
    }

    #[test]
    fn binary_payload_smaller_than_json() {
        let engine = make_engine();
        let bin = engine.encode_tile_binary(0, 0).expect("bin");
        let json = serde_json::to_vec(&engine.fetch_tile_json(0, 0).expect("json")).expect("ser");
        assert!(
            bin.len() < json.len(),
            "expected binary {} < json {}",
            bin.len(),
            json.len()
        );
    }
}
