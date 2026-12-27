/**
 * Visually-hidden ARIA `role="grid"` mirror mounted over the Canvas virtual grid
 * so screen readers (VoiceOver / NVDA) and keyboard navigation remain first-class.
 */

export interface AriaCellSnapshot {
  row: number;
  col: number;
  value: string;
  formula: string | null;
  isEdited: boolean;
  hasTibetan: boolean;
}

export interface AriaWindowBounds {
  startRow: number;
  endRow: number;
  startCol: number;
  endCol: number;
}

export function colIndexToA1(col: number): string {
  let n = col + 1;
  let out = "";
  while (n > 0) {
    const rem = (n - 1) % 26;
    out = String.fromCharCode(65 + rem) + out;
    n = Math.floor((n - 1) / 26);
  }
  return out;
}

/**
 * Format an accessible cell label following Excel row conventions (`header = row 1`,
 * first data row = row 2).
 */
export function formatAriaCellLabel(cell: AriaCellSnapshot): string {
  const ref = `${colIndexToA1(cell.col)}${cell.row + 2}`;
  const parts = [ref, cell.value === "" ? "empty" : cell.value];
  if (cell.formula) {
    parts.push(`formula ${cell.formula}`);
  } else if (cell.isEdited) {
    parts.push("edited");
  }
  if (cell.hasTibetan) {
    parts.push("Tibetan text");
  }
  return parts.join(", ");
}

export function computeAriaWindow(
  firstVisibleRow: number,
  visibleRowCount: number,
  totalRows: number,
  totalCols: number,
  maxDomRows = 32,
): AriaWindowBounds {
  const startRow = Math.max(0, Math.min(firstVisibleRow, Math.max(0, totalRows - 1)));
  const span = Math.max(1, Math.min(visibleRowCount, maxDomRows));
  const endRow = Math.min(totalRows, startRow + span);
  return {
    startRow,
    endRow,
    startCol: 0,
    endCol: Math.min(totalCols, 32),
  };
}

export interface AriaMirrorCallbacks {
  onNavigate(row: number, col: number): void;
  onStartEdit(row: number, col: number): void;
}

export class AriaGridMirror {
  private readonly host: HTMLElement;
  private readonly gridEl: HTMLDivElement;
  private readonly totalRows: number;
  private readonly totalCols: number;
  private readonly headers: string[];
  private readonly callbacks: AriaMirrorCallbacks;
  private activeCell: { row: number; col: number } = { row: 0, col: 0 };

  constructor(
    host: HTMLElement,
    totalRows: number,
    totalCols: number,
    headers: string[],
    callbacks: AriaMirrorCallbacks,
  ) {
    this.host = host;
    this.totalRows = totalRows;
    this.totalCols = totalCols;
    this.headers = headers;
    this.callbacks = callbacks;

    this.gridEl = document.createElement("div");
    this.gridEl.setAttribute("role", "grid");
    this.gridEl.setAttribute("aria-label", "RabenFolio Sheet data grid");
    this.gridEl.setAttribute("aria-rowcount", String(totalRows + 1));
    this.gridEl.setAttribute("aria-colcount", String(totalCols));
    this.gridEl.addEventListener("keydown", (ev) => this.handleKeydown(ev));
    this.host.replaceChildren(this.gridEl);
  }

  getActiveElement(): HTMLElement | null {
    return this.gridEl.querySelector('[aria-selected="true"]');
  }

  getGridElement(): HTMLDivElement {
    return this.gridEl;
  }

  update(
    firstVisibleRow: number,
    visibleRowCount: number,
    activeRow: number,
    activeCol: number,
    readCell: (row: number, col: number) => AriaCellSnapshot,
    focusActive = false,
  ): void {
    this.activeCell = { row: activeRow, col: activeCol };
    const win = computeAriaWindow(
      firstVisibleRow,
      visibleRowCount,
      this.totalRows,
      this.totalCols,
    );

    const frag = document.createDocumentFragment();

    // Header row (aria-rowindex = 1).
    const headerRow = document.createElement("div");
    headerRow.setAttribute("role", "row");
    headerRow.setAttribute("aria-rowindex", "1");
    for (let c = win.startCol; c < win.endCol; c += 1) {
      const th = document.createElement("div");
      th.setAttribute("role", "columnheader");
      th.setAttribute("aria-colindex", String(c + 1));
      th.textContent = this.headers[c] ?? colIndexToA1(c);
      headerRow.appendChild(th);
    }
    frag.appendChild(headerRow);

    let activeEl: HTMLDivElement | null = null;
    for (let r = win.startRow; r < win.endRow; r += 1) {
      const rowEl = document.createElement("div");
      rowEl.setAttribute("role", "row");
      rowEl.setAttribute("aria-rowindex", String(r + 2));
      for (let c = win.startCol; c < win.endCol; c += 1) {
        const snap = readCell(r, c);
        const cellEl = document.createElement("div");
        const isActive = r === activeRow && c === activeCol;
        cellEl.setAttribute("role", "gridcell");
        cellEl.setAttribute("aria-colindex", String(c + 1));
        cellEl.setAttribute("aria-selected", isActive ? "true" : "false");
        cellEl.setAttribute("tabindex", isActive ? "0" : "-1");
        cellEl.setAttribute("aria-label", formatAriaCellLabel(snap));
        cellEl.textContent = snap.value;
        if (isActive) {
          activeEl = cellEl;
        }
        rowEl.appendChild(cellEl);
      }
      frag.appendChild(rowEl);
    }

    this.gridEl.replaceChildren(frag);
    if (focusActive && activeEl) {
      activeEl.focus({ preventScroll: true });
    }
  }

  private handleKeydown(ev: KeyboardEvent): void {
    let { row, col } = this.activeCell;
    switch (ev.key) {
      case "ArrowDown":
        row = Math.min(this.totalRows - 1, row + 1);
        break;
      case "ArrowUp":
        row = Math.max(0, row - 1);
        break;
      case "ArrowRight":
      case "Tab":
        col = Math.min(this.totalCols - 1, col + 1);
        break;
      case "ArrowLeft":
        col = Math.max(0, col - 1);
        break;
      case "PageDown":
        row = Math.min(this.totalRows - 1, row + 30);
        break;
      case "PageUp":
        row = Math.max(0, row - 30);
        break;
      case "Home":
        col = 0;
        if (ev.metaKey || ev.ctrlKey) {
          row = 0;
        }
        break;
      case "End":
        col = this.totalCols - 1;
        if (ev.metaKey || ev.ctrlKey) {
          row = this.totalRows - 1;
        }
        break;
      case "Enter":
      case "F2":
        ev.preventDefault();
        this.callbacks.onStartEdit(row, col);
        return;
      default:
        return;
    }
    ev.preventDefault();
    this.callbacks.onNavigate(row, col);
  }
}
