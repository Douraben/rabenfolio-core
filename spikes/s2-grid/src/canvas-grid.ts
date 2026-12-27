/**
 * HTML5 Canvas virtual grid with non-blocking rAF rendering, Tauri v2 `Channel`
 * binary tile prefetching, Tibetan adaptive row height (>= 32px), and IME-safe editing.
 */

import { Channel, invoke } from "@tauri-apps/api/core";
import { AriaCellSnapshot, AriaGridMirror } from "./aria-mirror";
import {
  CELL_FLAG_EDITED,
  CELL_FLAG_FORMULA,
  CELL_FLAG_NUMERIC,
  CELL_FLAG_TIBETAN,
  decodeTileBinary,
  DecodedTile,
  TileLruCache,
} from "./binary-codec";

export interface SheetMeta {
  row_count: number;
  col_count: number;
  headers: string[];
  tile_rows: number;
  tile_cols: number;
  csv_path: string;
  load_ms: number;
  autobench: boolean;
}

export interface CellMeta {
  row: number;
  col: number;
  value: string;
  formula: string | null;
  is_edited: boolean;
  is_numeric: boolean;
  has_tibetan: boolean;
}

interface TileJson {
  tile_row: number;
  tile_col: number;
  row_count: number;
  col_count: number;
  tibetan_rows: number[];
  columns: string[][];
  flags: number[][];
}

export interface LatencyStats {
  count: number;
  p50_ms: number;
  p95_ms: number;
  p99_ms: number;
  max_ms: number;
  mean_ms: number;
}

export interface IpcBenchmarkReport {
  iterations: number;
  json_rtt: LatencyStats;
  json_payload_bytes: number;
  channel_binary_rtt: LatencyStats;
  channel_binary_payload_bytes: number;
  binary_decode: LatencyStats;
  payload_ratio_bin_over_json: number;
  speedup_p95: number;
  channel_received_type: string;
}

export interface ScrollBenchmarkReport {
  duration_ms: number;
  frames: number;
  effective_fps: number;
  dropped_frames_over_16_7ms: number;
  dropped_frames_over_25ms: number;
  frame_time: LatencyStats;
  lru_hits: number;
  lru_misses: number;
  lru_hit_rate: number;
  tiles_streamed: number;
  rows_swept: number;
}

const HEADER_HEIGHT = 32;
const GUTTER_WIDTH = 76;
const DEFAULT_ROW_HEIGHT = 28;
const TIBETAN_ROW_HEIGHT = 34; // >= 32px per ADR-0012
const DEFAULT_COL_WIDTH = 136;

export function percentile(sorted: number[], p: number): number {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[idx];
}

export function computeStats(samples: number[]): LatencyStats {
  if (samples.length === 0) {
    return { count: 0, p50_ms: 0, p95_ms: 0, p99_ms: 0, max_ms: 0, mean_ms: 0 };
  }
  const sorted = [...samples].sort((a, b) => a - b);
  const sum = sorted.reduce((acc, v) => acc + v, 0);
  return {
    count: sorted.length,
    p50_ms: Number(percentile(sorted, 50).toFixed(3)),
    p95_ms: Number(percentile(sorted, 95).toFixed(3)),
    p99_ms: Number(percentile(sorted, 99).toFixed(3)),
    max_ms: Number(sorted[sorted.length - 1].toFixed(3)),
    mean_ms: Number((sum / sorted.length).toFixed(3)),
  };
}

export interface GridStatusSnapshot {
  activeRow: number;
  activeCol: number;
  activeRowHeight: number;
  cacheSize: number;
  hitRate: number;
  fps: number | null;
  note: string;
}

export class VirtualCanvasGrid {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private readonly shell: HTMLElement;
  private readonly scrollbar: HTMLElement;
  private readonly scrollbarSpacer: HTMLElement;
  private readonly editor: HTMLInputElement;
  private readonly meta: SheetMeta;
  private readonly cache = new TileLruCache(256);
  private readonly aria: AriaGridMirror;
  private readonly onStatus: (snap: GridStatusSnapshot) => void;

  private scrollRow = 0;
  private scrollColPx = 0;
  private activeRow = 0;
  private activeCol = 0;
  private lastActiveMeta: CellMeta | null = null;
  private scrollDir: -1 | 0 | 1 = 0;
  private width = 1280;
  private height = 700;
  private dpr = 1;
  private inFlightTileKey: string | null = null;
  private pendingPrefetch: { tileRow: number; scrollDir: -1 | 0 | 1 } | null = null;
  private tilesStreamed = 0;
  private dirty = true;
  private isComposing = false;
  private editingCell: { row: number; col: number } | null = null;
  private rafId: number | null = null;
  private lastNote = "Ready";
  private lastFps: number | null = null;

  constructor(
    canvas: HTMLCanvasElement,
    shell: HTMLElement,
    scrollbar: HTMLElement,
    scrollbarSpacer: HTMLElement,
    editor: HTMLInputElement,
    ariaHost: HTMLElement,
    meta: SheetMeta,
    onStatus: (snap: GridStatusSnapshot) => void,
  ) {
    this.canvas = canvas;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      throw new Error("2D canvas context unavailable");
    }
    this.ctx = ctx;
    this.shell = shell;
    this.scrollbar = scrollbar;
    this.scrollbarSpacer = scrollbarSpacer;
    this.editor = editor;
    this.meta = meta;
    this.onStatus = onStatus;

    this.aria = new AriaGridMirror(
      ariaHost,
      meta.row_count,
      meta.col_count,
      meta.headers,
      {
        onNavigate: (r, c) => this.selectCell(r, c, true),
        onStartEdit: (r, c) => this.beginEdit(r, c),
      },
    );

    this.configureScrollbar();
    this.bindEvents();
    this.resize();
    this.requestPrefetch(0, 0);
    this.selectCell(0, 12, false); // Seeded formula cell M2.
    this.startLoop();
  }

  getAriaMirror(): AriaGridMirror {
    return this.aria;
  }

  getRowHeight(row: number): number {
    const tileRow = Math.floor(row / this.meta.tile_rows);
    const tile = this.cache.peek(tileRow, 0);
    if (tile && tile.rowHasTibetan(row % this.meta.tile_rows)) {
      return TIBETAN_ROW_HEIGHT;
    }
    return DEFAULT_ROW_HEIGHT;
  }

  getVisibleRowCount(): number {
    return Math.max(1, Math.floor((this.height - HEADER_HEIGHT) / DEFAULT_ROW_HEIGHT));
  }

  private configureScrollbar(): void {
    // Clamp virtual scroll DOM spacer to browser safe height (<= 10,000,000px).
    this.scrollbarSpacer.style.height = "10000000px";
  }

  private syncScrollbarFromRow(): void {
    const maxScrollPx = Math.max(1, 10000000 - this.scrollbar.clientHeight);
    const ratio = this.meta.row_count <= 1 ? 0 : this.scrollRow / (this.meta.row_count - 1);
    this.scrollbar.scrollTop = Math.round(ratio * maxScrollPx);
  }

  private bindEvents(): void {
    window.addEventListener("resize", () => this.resize());

    this.canvas.addEventListener(
      "wheel",
      (ev) => {
        ev.preventDefault();
        if (Math.abs(ev.deltaY) >= Math.abs(ev.deltaX)) {
          const deltaRows = Math.round(ev.deltaY / DEFAULT_ROW_HEIGHT);
          if (deltaRows !== 0) {
            this.scrollByRows(deltaRows);
          }
        } else {
          const maxColPx = Math.max(
            0,
            this.meta.col_count * DEFAULT_COL_WIDTH - (this.width - GUTTER_WIDTH),
          );
          this.scrollColPx = Math.max(0, Math.min(maxColPx, this.scrollColPx + ev.deltaX));
          this.dirty = true;
        }
      },
      { passive: false },
    );

    this.canvas.addEventListener("mousedown", (ev) => {
      const rect = this.canvas.getBoundingClientRect();
      const x = ev.clientX - rect.left;
      const y = ev.clientY - rect.top;
      if (x < GUTTER_WIDTH || y < HEADER_HEIGHT) return;
      const col = Math.floor((x - GUTTER_WIDTH + this.scrollColPx) / DEFAULT_COL_WIDTH);
      let cursorY = HEADER_HEIGHT;
      let hitRow = this.scrollRow;
      while (hitRow < this.meta.row_count) {
        const rh = this.getRowHeight(hitRow);
        if (y < cursorY + rh) break;
        cursorY += rh;
        hitRow += 1;
      }
      if (hitRow < this.meta.row_count && col >= 0 && col < this.meta.col_count) {
        this.selectCell(hitRow, col, true);
      }
    });

    this.canvas.addEventListener("dblclick", () => {
      this.beginEdit(this.activeRow, this.activeCol);
    });

    this.scrollbar.addEventListener("scroll", () => {
      const maxScrollPx = Math.max(1, 10000000 - this.scrollbar.clientHeight);
      const ratio = this.scrollbar.scrollTop / maxScrollPx;
      const nextRow = Math.round(ratio * Math.max(0, this.meta.row_count - this.getVisibleRowCount()));
      if (nextRow !== this.scrollRow) {
        this.scrollDir = nextRow > this.scrollRow ? 1 : -1;
        this.scrollRow = nextRow;
        this.requestPrefetch(Math.floor(this.scrollRow / this.meta.tile_rows), this.scrollDir);
        this.dirty = true;
      }
    });

    // IME-safe inline editor event wiring.
    this.editor.addEventListener("compositionstart", () => {
      this.isComposing = true;
    });
    this.editor.addEventListener("compositionend", () => {
      this.isComposing = false;
    });
    this.editor.addEventListener("keydown", (ev) => {
      if (this.isComposing) return;
      if (ev.key === "Enter") {
        ev.preventDefault();
        void this.commitEdit();
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        this.cancelEdit();
      }
    });
    this.editor.addEventListener("blur", () => {
      if (!this.isComposing && this.editingCell) {
        void this.commitEdit();
      }
    });
  }

  resize(): void {
    const rect = this.shell.getBoundingClientRect();
    this.width = Math.max(320, Math.floor(rect.width));
    this.height = Math.max(200, Math.floor(rect.height));
    this.dpr = window.devicePixelRatio || 1;
    this.canvas.width = Math.floor(this.width * this.dpr);
    this.canvas.height = Math.floor(this.height * this.dpr);
    this.canvas.style.width = `${this.width}px`;
    this.canvas.style.height = `${this.height}px`;
    this.ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    this.dirty = true;
  }

  scrollByRows(delta: number): void {
    const maxRow = Math.max(0, this.meta.row_count - this.getVisibleRowCount());
    const next = Math.max(0, Math.min(maxRow, this.scrollRow + delta));
    if (next === this.scrollRow) return;
    this.scrollDir = next > this.scrollRow ? 1 : -1;
    this.scrollRow = next;
    this.syncScrollbarFromRow();
    this.requestPrefetch(Math.floor(this.scrollRow / this.meta.tile_rows), this.scrollDir);
    this.dirty = true;
  }

  jumpToRow(row: number): void {
    const maxRow = Math.max(0, this.meta.row_count - this.getVisibleRowCount());
    const clamped = Math.max(0, Math.min(maxRow, row));
    this.scrollDir = clamped >= this.scrollRow ? 1 : -1;
    this.scrollRow = clamped;
    this.syncScrollbarFromRow();
    this.requestPrefetch(Math.floor(this.scrollRow / this.meta.tile_rows), this.scrollDir);
    this.selectCell(clamped, 8, false);
    this.dirty = true;
  }

  selectCell(row: number, col: number, focusAria: boolean): void {
    this.activeRow = Math.max(0, Math.min(this.meta.row_count - 1, row));
    this.activeCol = Math.max(0, Math.min(this.meta.col_count - 1, col));
    if (this.activeRow < this.scrollRow) {
      this.scrollRow = this.activeRow;
      this.syncScrollbarFromRow();
    } else if (this.activeRow >= this.scrollRow + this.getVisibleRowCount() - 1) {
      this.scrollRow = Math.max(0, this.activeRow - this.getVisibleRowCount() + 2);
      this.syncScrollbarFromRow();
    }
    this.syncAria(focusAria);
    this.dirty = true;
    void invoke<CellMeta>("get_cell_meta", { row: this.activeRow, col: this.activeCol })
      .then((m) => {
        if (m.row === this.activeRow && m.col === this.activeCol) {
          this.lastActiveMeta = m;
          this.syncAria(focusAria);
          this.emitStatus();
        }
      })
      .catch(() => {});
  }

  private beginEdit(row: number, col: number): void {
    this.editingCell = { row, col };
    const snap = this.readCellSnapshot(row, col);
    let y = HEADER_HEIGHT;
    for (let r = this.scrollRow; r < row; r += 1) {
      y += this.getRowHeight(r);
    }
    const x = GUTTER_WIDTH + col * DEFAULT_COL_WIDTH - this.scrollColPx;
    this.editor.style.left = `${x}px`;
    this.editor.style.top = `${y}px`;
    this.editor.style.width = `${DEFAULT_COL_WIDTH}px`;
    this.editor.style.height = `${this.getRowHeight(row)}px`;
    this.editor.value = snap.formula ?? snap.value;
    this.editor.style.display = "block";
    this.editor.focus();
    this.editor.select();
  }

  private async commitEdit(): Promise<void> {
    if (!this.editingCell) return;
    const { row, col } = this.editingCell;
    const raw = this.editor.value;
    const formula = raw.startsWith("=") ? raw : null;
    this.editingCell = null;
    this.editor.style.display = "none";
    await invoke("set_cell_edit", { row, col, value: raw, formula });
    const tileRow = Math.floor(row / this.meta.tile_rows);
    this.cache.delete(tileRow, 0);
    await this.fetchTileBinarySingle(tileRow, 0);
    this.selectCell(row, col, true);
  }

  private cancelEdit(): void {
    this.editingCell = null;
    this.editor.style.display = "none";
    this.syncAria(true);
  }

  private readCellSnapshot(row: number, col: number): AriaCellSnapshot {
    const tileRow = Math.floor(row / this.meta.tile_rows);
    const tile = this.cache.peek(tileRow, 0);
    if (!tile) {
      return {
        row,
        col,
        value: "",
        formula: null,
        isEdited: false,
        hasTibetan: false,
      };
    }
    const rOff = row % this.meta.tile_rows;
    const flags = tile.getCellFlags(rOff, col);
    const formula =
      this.lastActiveMeta &&
      this.lastActiveMeta.row === row &&
      this.lastActiveMeta.col === col
        ? this.lastActiveMeta.formula
        : null;
    return {
      row,
      col,
      value: tile.getCellText(rOff, col),
      formula,
      isEdited: (flags & CELL_FLAG_EDITED) !== 0,
      hasTibetan: (flags & CELL_FLAG_TIBETAN) !== 0,
    };
  }

  private syncAria(focusActive: boolean): void {
    this.aria.update(
      this.scrollRow,
      this.getVisibleRowCount(),
      this.activeRow,
      this.activeCol,
      (r, c) => this.readCellSnapshot(r, c),
      focusActive,
    );
  }

  private emitStatus(): void {
    this.onStatus({
      activeRow: this.activeRow,
      activeCol: this.activeCol,
      activeRowHeight: this.getRowHeight(this.activeRow),
      cacheSize: this.cache.size,
      hitRate: this.cache.hitRate(),
      fps: this.lastFps,
      note: this.lastNote,
    });
  }

  private requestPrefetch(tileRow: number, scrollDir: -1 | 0 | 1): void {
    const key = `${tileRow}:${scrollDir}`;
    if (this.inFlightTileKey !== null) {
      this.pendingPrefetch = { tileRow, scrollDir };
      return;
    }
    this.inFlightTileKey = key;
    const vpTiles = Math.max(1, Math.ceil(this.getVisibleRowCount() / this.meta.tile_rows));
    const channel = new Channel<ArrayBuffer>();
    channel.onmessage = (payload) => {
      try {
        const tile = decodeTileBinary(payload);
        this.cache.set(tile);
        this.tilesStreamed += 1;
        this.dirty = true;
      } catch (err) {
        this.lastNote = `Decode error: ${String(err)}`;
      }
    };
    void invoke<number>("stream_tiles_channel", {
      tileRow,
      tileCol: 0,
      scrollDir,
      viewportTileRows: vpTiles,
      channel,
    })
      .catch((err) => {
        this.lastNote = `Channel error: ${String(err)}`;
      })
      .finally(() => {
        this.inFlightTileKey = null;
        this.dirty = true;
        if (this.pendingPrefetch) {
          const next = this.pendingPrefetch;
          this.pendingPrefetch = null;
          this.requestPrefetch(next.tileRow, next.scrollDir);
        }
      });
  }

  async fetchTileBinarySingle(tileRow: number, tileCol: number): Promise<{
    tile: DecodedTile;
    rttMs: number;
    decodeMs: number;
    payloadType: string;
  }> {
    let payloadType = "unknown";
    let decoded: DecodedTile | null = null;
    let decodeMs = 0;
    const channel = new Channel<ArrayBuffer | ArrayBufferView | number[]>();
    const received = new Promise<void>((resolve, reject) => {
      channel.onmessage = (payload) => {
        payloadType =
          payload instanceof ArrayBuffer
            ? "ArrayBuffer"
            : ArrayBuffer.isView(payload)
              ? payload.constructor.name
              : Array.isArray(payload)
                ? `Array(${payload.length})`
                : typeof payload;
        const d0 = performance.now();
        try {
          decoded = decodeTileBinary(payload);
          decodeMs = performance.now() - d0;
          resolve();
        } catch (err) {
          reject(err);
        }
      };
    });
    const t0 = performance.now();
    await invoke("fetch_tile_binary_channel", { tileRow, tileCol, channel });
    await received;
    const rttMs = performance.now() - t0;
    if (!decoded) {
      throw new Error("Binary channel returned no tile frame");
    }
    this.cache.set(decoded);
    return { tile: decoded, rttMs, decodeMs, payloadType };
  }

  async runIpcBenchmark(iterations = 200): Promise<IpcBenchmarkReport> {
    this.lastNote = `Running IPC bench (${iterations} iterations)...`;
    this.emitStatus();

    const jsonRtts: number[] = [];
    let jsonBytes = 0;
    // Warm up both IPC paths.
    await invoke<TileJson>("fetch_tile_json", { tileRow: 0, tileCol: 0 });
    await this.fetchTileBinarySingle(0, 0);

    for (let i = 0; i < iterations; i += 1) {
      const tileRow = (i * 7) % Math.max(1, Math.floor(this.meta.row_count / this.meta.tile_rows));
      const t0 = performance.now();
      const tile = await invoke<TileJson>("fetch_tile_json", { tileRow, tileCol: 0 });
      jsonRtts.push(performance.now() - t0);
      if (i === 0) {
        jsonBytes = new TextEncoder().encode(JSON.stringify(tile)).byteLength;
      }
    }

    const binRtts: number[] = [];
    const decodeTimes: number[] = [];
    let binBytes = 0;
    let payloadType = "unknown";

    for (let i = 0; i < iterations; i += 1) {
      const tileRow = (i * 7) % Math.max(1, Math.floor(this.meta.row_count / this.meta.tile_rows));
      const res = await this.fetchTileBinarySingle(tileRow, 0);
      binRtts.push(res.rttMs);
      decodeTimes.push(res.decodeMs);
      if (i === 0) {
        binBytes = res.tile.byteLength;
        payloadType = res.payloadType;
      }
    }

    const jsonStats = computeStats(jsonRtts);
    const binStats = computeStats(binRtts);
    const decodeStats = computeStats(decodeTimes);
    const report: IpcBenchmarkReport = {
      iterations,
      json_rtt: jsonStats,
      json_payload_bytes: jsonBytes,
      channel_binary_rtt: binStats,
      channel_binary_payload_bytes: binBytes,
      binary_decode: decodeStats,
      payload_ratio_bin_over_json: Number((binBytes / Math.max(1, jsonBytes)).toFixed(3)),
      speedup_p95: Number((jsonStats.p95_ms / Math.max(0.001, binStats.p95_ms)).toFixed(2)),
      channel_received_type: payloadType,
    };
    this.lastNote = `IPC p95: JSON ${jsonStats.p95_ms}ms vs Channel ${binStats.p95_ms}ms (${report.speedup_p95}x)`;
    this.emitStatus();
    return report;
  }

  async runScrollBenchmark(durationMs = 10_000): Promise<ScrollBenchmarkReport> {
    this.lastNote = `Running ${Math.round(durationMs / 1000)}s scroll bench...`;
    this.cache.resetStats();
    this.tilesStreamed = 0;
    this.scrollRow = 0;
    this.emitStatus();

    const deltas: number[] = [];
    const maxRow = Math.max(0, this.meta.row_count - this.getVisibleRowCount());
    let rowsSwept = 0;
    let dir: -1 | 1 = 1;
    const stepPerFrame = 42; // Fast continuous scroll crossing tile boundaries every ~1.5 frames.
    const start = performance.now();
    let prev = start;

    await new Promise<void>((resolve) => {
      const tick = (now: number) => {
        const dt = now - prev;
        prev = now;
        if (now > start) {
          deltas.push(dt);
        }
        let next = this.scrollRow + dir * stepPerFrame;
        if (next >= maxRow) {
          next = maxRow;
          dir = -1;
        } else if (next <= 0) {
          next = 0;
          dir = 1;
        }
        rowsSwept += Math.abs(next - this.scrollRow);
        this.scrollRow = next;
        this.scrollDir = dir;
        this.requestPrefetch(Math.floor(this.scrollRow / this.meta.tile_rows), dir);
        this.render();
        if (Math.floor(deltas.length) % 10 === 0) {
          this.syncAria(false);
        }
        if (now - start >= durationMs) {
          resolve();
          return;
        }
        requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    });

    const elapsed = performance.now() - start;
    const frameStats = computeStats(deltas);
    const fps = Number(((deltas.length / Math.max(1, elapsed)) * 1000).toFixed(2));
    this.lastFps = fps;
    const dropped16 = deltas.filter((d) => d > 16.7).length;
    const dropped25 = deltas.filter((d) => d > 25.0).length;
    const report: ScrollBenchmarkReport = {
      duration_ms: Math.round(elapsed),
      frames: deltas.length,
      effective_fps: fps,
      dropped_frames_over_16_7ms: dropped16,
      dropped_frames_over_25ms: dropped25,
      frame_time: frameStats,
      lru_hits: this.cache.hits,
      lru_misses: this.cache.misses,
      lru_hit_rate: Number(this.cache.hitRate().toFixed(4)),
      tiles_streamed: this.tilesStreamed,
      rows_swept: rowsSwept,
    };
    this.lastNote = `Scroll p95: ${frameStats.p95_ms}ms · ${fps} FPS · hit ${(report.lru_hit_rate * 100).toFixed(1)}%`;
    this.syncScrollbarFromRow();
    this.emitStatus();
    return report;
  }

  private startLoop(): void {
    const loop = () => {
      if (this.dirty) {
        this.render();
        this.dirty = false;
      }
      this.rafId = requestAnimationFrame(loop);
    };
    this.rafId = requestAnimationFrame(loop);
  }

  destroy(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  render(): void {
    const ctx = this.ctx;
    ctx.fillStyle = "#fbf9f4";
    ctx.fillRect(0, 0, this.width, this.height);

    // Sticky column headers.
    ctx.fillStyle = "#eee9de";
    ctx.fillRect(0, 0, this.width, HEADER_HEIGHT);
    ctx.strokeStyle = "#d5cfc3";
    ctx.lineWidth = 1;
    ctx.font = '600 12px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
    ctx.textBaseline = "middle";

    for (let c = 0; c < this.meta.col_count; c += 1) {
      const x = GUTTER_WIDTH + c * DEFAULT_COL_WIDTH - this.scrollColPx;
      if (x + DEFAULT_COL_WIDTH < GUTTER_WIDTH || x > this.width) continue;
      ctx.fillStyle = "#1e2430";
      ctx.textAlign = "left";
      ctx.fillText(this.meta.headers[c] ?? "", x + 8, HEADER_HEIGHT / 2, DEFAULT_COL_WIDTH - 14);
      ctx.beginPath();
      ctx.moveTo(x + DEFAULT_COL_WIDTH - 0.5, 0);
      ctx.lineTo(x + DEFAULT_COL_WIDTH - 0.5, HEADER_HEIGHT);
      ctx.stroke();
    }

    // Body rows.
    let y = HEADER_HEIGHT;
    let r = this.scrollRow;
    while (y < this.height && r < this.meta.row_count) {
      const tileRow = Math.floor(r / this.meta.tile_rows);
      const rOff = r % this.meta.tile_rows;
      const tile = this.cache.get(tileRow, 0);
      const isTibetanRow = tile ? tile.rowHasTibetan(rOff) : false;
      const rh = isTibetanRow ? TIBETAN_ROW_HEIGHT : DEFAULT_ROW_HEIGHT;

      // Row zebra background.
      ctx.fillStyle = r % 2 === 0 ? "#fbf9f4" : "#f6f2ea";
      ctx.fillRect(GUTTER_WIDTH, y, this.width - GUTTER_WIDTH, rh);

      // Row number gutter.
      ctx.fillStyle = "#eee9de";
      ctx.fillRect(0, y, GUTTER_WIDTH, rh);
      ctx.fillStyle = "#5b6270";
      ctx.font = '12px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
      ctx.textAlign = "right";
      ctx.fillText(String(r + 2), GUTTER_WIDTH - 8, y + rh / 2);

      // Draw cells from cached binary frame or lightweight placeholder.
      for (let c = 0; c < this.meta.col_count; c += 1) {
        const x = GUTTER_WIDTH + c * DEFAULT_COL_WIDTH - this.scrollColPx;
        if (x + DEFAULT_COL_WIDTH < GUTTER_WIDTH || x > this.width) continue;

        if (!tile) {
          ctx.fillStyle = "#ece7dc";
          ctx.fillRect(x + 8, y + rh / 2 - 4, DEFAULT_COL_WIDTH - 28, 8);
        } else {
          const flags = tile.getCellFlags(rOff, c);
          const text = tile.getCellText(rOff, c);
          const isNumeric = (flags & CELL_FLAG_NUMERIC) !== 0;
          const isEdited = (flags & CELL_FLAG_EDITED) !== 0;
          const isFormula = (flags & CELL_FLAG_FORMULA) !== 0;
          const hasTibetan = (flags & CELL_FLAG_TIBETAN) !== 0;

          if (isFormula) {
            ctx.fillStyle = "rgba(31, 61, 107, 0.08)";
            ctx.fillRect(x, y, DEFAULT_COL_WIDTH, rh);
          } else if (isEdited) {
            ctx.fillStyle = "rgba(154, 91, 19, 0.08)";
            ctx.fillRect(x, y, DEFAULT_COL_WIDTH, rh);
          }

          ctx.fillStyle = isFormula ? "#1f3d6b" : isEdited ? "#9a5b13" : "#1e2430";
          ctx.font = hasTibetan
            ? '13px "Noto Sans Tibetan", -apple-system, BlinkMacSystemFont, sans-serif'
            : '12px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          ctx.textAlign = isNumeric ? "right" : "left";
          const tx = isNumeric ? x + DEFAULT_COL_WIDTH - 8 : x + 8;
          ctx.fillText(text, tx, y + rh / 2, DEFAULT_COL_WIDTH - 14);
        }

        if (r === this.activeRow && c === this.activeCol) {
          ctx.strokeStyle = "#1f3d6b";
          ctx.lineWidth = 2;
          ctx.strokeRect(x + 1, y + 1, DEFAULT_COL_WIDTH - 2, rh - 2);
          ctx.lineWidth = 1;
        }

        ctx.strokeStyle = "#e3ddd1";
        ctx.beginPath();
        ctx.moveTo(x + DEFAULT_COL_WIDTH - 0.5, y);
        ctx.lineTo(x + DEFAULT_COL_WIDTH - 0.5, y + rh);
        ctx.stroke();
      }

      ctx.strokeStyle = "#e3ddd1";
      ctx.beginPath();
      ctx.moveTo(0, y + rh - 0.5);
      ctx.lineTo(this.width, y + rh - 0.5);
      ctx.stroke();

      y += rh;
      r += 1;
    }

    // Header bottom rule + gutter corner.
    ctx.fillStyle = "#e5dfd3";
    ctx.fillRect(0, 0, GUTTER_WIDTH, HEADER_HEIGHT);
    ctx.strokeStyle = "#d5cfc3";
    ctx.beginPath();
    ctx.moveTo(0, HEADER_HEIGHT - 0.5);
    ctx.lineTo(this.width, HEADER_HEIGHT - 0.5);
    ctx.moveTo(GUTTER_WIDTH - 0.5, 0);
    ctx.lineTo(GUTTER_WIDTH - 0.5, this.height);
    ctx.stroke();

    this.emitStatus();
  }
}
