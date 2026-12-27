import { invoke } from "@tauri-apps/api/core";
import { colIndexToA1 } from "./aria-mirror";
import { SheetMeta, VirtualCanvasGrid } from "./canvas-grid";

async function boot(): Promise<void> {
  const canvas = document.getElementById("grid-canvas") as HTMLCanvasElement;
  const shell = document.getElementById("grid-shell") as HTMLElement;
  const scrollbar = document.getElementById("v-scrollbar") as HTMLElement;
  const scrollbarSpacer = document.getElementById("v-scrollbar-spacer") as HTMLElement;
  const editor = document.getElementById("cell-editor") as HTMLInputElement;
  const ariaHost = document.getElementById("aria-grid-host") as HTMLElement;

  const stDataset = document.getElementById("st-dataset") as HTMLElement;
  const stActive = document.getElementById("st-active") as HTMLElement;
  const stRowh = document.getElementById("st-rowh") as HTMLElement;
  const stCache = document.getElementById("st-cache") as HTMLElement;
  const stFps = document.getElementById("st-fps") as HTMLElement;
  const stNote = document.getElementById("st-note") as HTMLElement;

  const meta = await invoke<SheetMeta>("get_sheet_meta");
  stDataset.textContent = `${meta.row_count.toLocaleString()} × ${meta.col_count} (loaded ${meta.load_ms.toFixed(0)}ms)`;

  const grid = new VirtualCanvasGrid(
    canvas,
    shell,
    scrollbar,
    scrollbarSpacer,
    editor,
    ariaHost,
    meta,
    (snap) => {
      stActive.textContent = `${colIndexToA1(snap.activeCol)}${snap.activeRow + 2}`;
      stRowh.textContent = `${snap.activeRowHeight}px`;
      stCache.textContent = `${snap.cacheSize} tiles (${(snap.hitRate * 100).toFixed(0)}%)`;
      stFps.textContent = snap.fps === null ? "--" : `${snap.fps}`;
      stNote.textContent = snap.note;
    },
  );

  document.getElementById("btn-ipc-bench")?.addEventListener("click", () => {
    void grid.runIpcBenchmark(200);
  });
  document.getElementById("btn-scroll-bench")?.addEventListener("click", () => {
    void grid.runScrollBenchmark(10_000);
  });
  document.getElementById("btn-jump-tibetan")?.addEventListener("click", () => {
    // Row index 4 (ORD-0000005) in sales_1m.csv contains Tibetan customer name.
    grid.jumpToRow(4);
  });

  if (meta.autobench) {
    const log = (msg: string) => {
      void invoke("log_debug", { msg }).catch(() => {});
    };
    try {
      log(`boot ok: ${meta.row_count}x${meta.col_count}, ua=${navigator.userAgent}`);
      // Wait for initial tile prefetch + frame settle.
      await new Promise((r) => setTimeout(r, 400));

      // Verify Tibetan adaptive row height on ORD-0000005 (row index 4).
      log("fetching single binary tile (0,0)...");
      const firstTile = await grid.fetchTileBinarySingle(0, 0);
      log(`binary tile (0,0) ok: ${firstTile.tile.byteLength}B, type=${firstTile.payloadType}, rtt=${firstTile.rttMs.toFixed(2)}ms`);
      const tibetanRowIndex = 4;
      const tibetanFlagSet = firstTile.tile.rowHasTibetan(tibetanRowIndex);
      const tibetanRowHeightPx = grid.getRowHeight(tibetanRowIndex);

      // Verify ARIA mirror DOM structure and formula cell annotation (M2 = row 0, col 12).
      grid.selectCell(0, 12, false);
      await new Promise((r) => setTimeout(r, 120));
      const gridEl = grid.getAriaMirror().getGridElement();
      const activeAriaEl = grid.getAriaMirror().getActiveElement();
      const ariaCheck = {
        role: gridEl.getAttribute("role"),
        aria_rowcount: gridEl.getAttribute("aria-rowcount"),
        aria_colcount: gridEl.getAttribute("aria-colcount"),
        active_role: activeAriaEl?.getAttribute("role") ?? null,
        active_rowindex: activeAriaEl?.getAttribute("aria-rowindex") ?? null,
        active_colindex: activeAriaEl?.getAttribute("aria-colindex") ?? null,
        active_label: activeAriaEl?.getAttribute("aria-label") ?? null,
        mounted_dom_rows: gridEl.querySelectorAll('[role="row"]').length,
      };
      log(`aria ok: ${JSON.stringify(ariaCheck)}`);

      log("running ipc bench (200)...");
      const ipcReport = await grid.runIpcBenchmark(200);
      log(`ipc bench ok: bin_p95=${ipcReport.channel_binary_rtt.p95_ms}ms json_p95=${ipcReport.json_rtt.p95_ms}ms`);
      log("running scroll bench (10s)...");
      const scrollReport = await grid.runScrollBenchmark(10_000);
      log(`scroll bench ok: frames=${scrollReport.frames} fps=${scrollReport.effective_fps}`);

      await invoke("report_autobench", {
        report: {
          dataset: {
            csv_path: meta.csv_path,
            row_count: meta.row_count,
            col_count: meta.col_count,
            load_ms: Number(meta.load_ms.toFixed(2)),
          },
          user_agent: navigator.userAgent,
          device_pixel_ratio: window.devicePixelRatio || 1,
          viewport: { width: window.innerWidth, height: window.innerHeight },
          tibetan_check: {
            sample_row_index: tibetanRowIndex,
            mask_bit_set: tibetanFlagSet,
            computed_row_height_px: tibetanRowHeightPx,
            meets_min_32px: tibetanRowHeightPx >= 32,
          },
          aria_check: ariaCheck,
          ipc_benchmark: ipcReport,
          scroll_benchmark: scrollReport,
        },
      });
    } catch (err) {
      log(`FATAL autobench error: ${err instanceof Error ? `${err.message}\n${err.stack}` : String(err)}`);
    }
  }
}

void boot();
