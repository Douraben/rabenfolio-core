//! Tauri v2 host for Spike S2: serves 1M-row Polars tiles over binary `Channel`
//! frames and JSON `invoke` for apples-to-apples IPC benchmarking.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tile;

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, State};

use tile::{CellMeta, SheetEngine, TILE_COLS, TILE_ROWS, TileJson, compute_prefetch_tiles};

struct AppState {
    engine: Arc<SheetEngine>,
    autobench: bool,
}

#[derive(Debug, Serialize)]
struct SheetMeta {
    row_count: u32,
    col_count: u16,
    headers: Vec<String>,
    tile_rows: usize,
    tile_cols: usize,
    csv_path: String,
    load_ms: f64,
    autobench: bool,
}

#[tauri::command]
fn get_sheet_meta(state: State<'_, AppState>) -> SheetMeta {
    SheetMeta {
        row_count: state.engine.row_count(),
        col_count: state.engine.col_count(),
        headers: state.engine.headers().to_vec(),
        tile_rows: TILE_ROWS,
        tile_cols: TILE_COLS,
        csv_path: state.engine.csv_path.clone(),
        load_ms: state.engine.load_ms,
        autobench: state.autobench,
    }
}

#[tauri::command]
fn fetch_tile_json(
    tile_row: u32,
    tile_col: u32,
    state: State<'_, AppState>,
) -> Result<TileJson, String> {
    state.engine.fetch_tile_json(tile_row, tile_col)
}

#[tauri::command]
fn fetch_tile_binary_channel(
    tile_row: u32,
    tile_col: u32,
    channel: Channel<InvokeResponseBody>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let bytes = state.engine.encode_tile_binary(tile_row, tile_col)?;
    channel
        .send(InvokeResponseBody::Raw(bytes))
        .map_err(|e| format!("channel send failed: {e}"))
}

#[tauri::command]
fn stream_tiles_channel(
    tile_row: u32,
    tile_col: u32,
    scroll_dir: i8,
    viewport_tile_rows: u32,
    channel: Channel<InvokeResponseBody>,
    state: State<'_, AppState>,
) -> Result<u32, String> {
    let coords = compute_prefetch_tiles(
        tile_row,
        tile_col,
        scroll_dir,
        viewport_tile_rows,
        state.engine.max_tile_row(),
    );
    let count = coords.len() as u32;
    for (r, c) in coords {
        let bytes = state.engine.encode_tile_binary(r, c)?;
        channel
            .send(InvokeResponseBody::Raw(bytes))
            .map_err(|e| format!("channel send failed for tile ({r},{c}): {e}"))?;
    }
    Ok(count)
}

#[tauri::command]
fn set_cell_edit(
    row: u32,
    col: u16,
    value: String,
    formula: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.engine.set_cell_edit(row, col, value, formula)
}

#[tauri::command]
fn get_cell_meta(row: u32, col: u16, state: State<'_, AppState>) -> Result<CellMeta, String> {
    state.engine.get_cell_meta(row, col)
}

#[tauri::command]
fn log_debug(msg: String) {
    eprintln!("[s2-grid js] {msg}");
}

#[tauri::command]
fn report_autobench(app: AppHandle, report: serde_json::Value) -> Result<(), String> {
    let pretty =
        serde_json::to_string_pretty(&report).map_err(|e| format!("json format error: {e}"))?;
    if let Ok(out_path) = std::env::var("RABEN_S2_BENCH_OUT") {
        let p = PathBuf::from(&out_path);
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&p, format!("{pretty}\n"))
            .map_err(|e| format!("failed to write {out_path}: {e}"))?;
    }
    println!("{pretty}");
    app.exit(0);
    Ok(())
}

fn resolve_csv_path() -> PathBuf {
    if let Ok(custom) = std::env::var("RABEN_S2_CSV") {
        return PathBuf::from(custom);
    }
    let manifest_rel =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sales_1m.csv");
    if manifest_rel.exists() {
        return manifest_rel;
    }
    PathBuf::from("spikes/fixtures/sales_1m.csv")
}

fn main() {
    let csv_path = resolve_csv_path();
    let engine = SheetEngine::load_csv(&csv_path).unwrap_or_else(|e| {
        eprintln!("s2-grid fatal: {e}");
        std::process::exit(1);
    });
    let autobench = matches!(
        std::env::var("RABEN_S2_AUTOBENCH").as_deref(),
        Ok("1") | Ok("true")
    );

    tauri::Builder::default()
        .manage(AppState {
            engine: Arc::new(engine),
            autobench,
        })
        .invoke_handler(tauri::generate_handler![
            get_sheet_meta,
            fetch_tile_json,
            fetch_tile_binary_channel,
            stream_tiles_channel,
            set_cell_edit,
            get_cell_meta,
            log_debug,
            report_autobench,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri s2-grid");
}
