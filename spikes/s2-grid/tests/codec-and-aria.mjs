import assert from "node:assert/strict";
import test from "node:test";

// Build a synthetic Little-Endian RFTL v1 binary frame matching src-tauri/src/tile.rs.
function buildSyntheticTile(rows, cols, tibetanRows = []) {
  const enc = new TextEncoder();
  const poolChunks = [];
  const index = new Uint8Array(rows * cols * 8);
  const idxView = new DataView(index.buffer);
  let poolLen = 0;

  let tibetanMask = 0n;
  for (const r of tibetanRows) {
    tibetanMask |= 1n << BigInt(r);
  }

  for (let c = 0; c < cols; c += 1) {
    for (let r = 0; r < rows; r += 1) {
      const isTibetan = tibetanRows.includes(r) && c === 0;
      const text = isTibetan ? "ཧཱུྃ་བོད་ཡིག" : `r${r}c${c}`;
      const raw = enc.encode(text);
      const flags = isTibetan ? 0x08 : c === 1 ? 0x01 : 0x00;
      const entry = (c * rows + r) * 8;
      idxView.setUint32(entry, poolLen, true);
      idxView.setUint32(entry + 4, (raw.byteLength & 0x00ffffff) | (flags << 24), true);
      poolChunks.push(raw);
      poolLen += raw.byteLength;
    }
  }

  const out = new Uint8Array(32 + index.byteLength + poolLen);
  const view = new DataView(out.buffer);
  out.set([0x52, 0x46, 0x54, 0x4c], 0); // RFTL
  view.setUint16(4, 1, true);
  view.setUint16(6, 0, true);
  view.setUint32(8, 2, true);
  view.setUint32(12, 0, true);
  view.setUint16(16, rows, true);
  view.setUint16(18, cols, true);
  view.setBigUint64(20, tibetanMask, true);
  view.setUint32(28, poolLen, true);
  out.set(index, 32);
  let cursor = 32 + index.byteLength;
  for (const chunk of poolChunks) {
    out.set(chunk, cursor);
    cursor += chunk.byteLength;
  }
  return out.buffer;
}

// Import compiled JS helpers emitted by Vite/esbuild or load directly via strip-types in Node 22+.
const codec = await import("../src/binary-codec.ts");
const aria = await import("../src/aria-mirror.ts");

test("decodeTileBinary decodes columnar cells, flags, and Tibetan row mask", () => {
  const buf = buildSyntheticTile(4, 3, [1, 3]);
  const tile = codec.decodeTileBinary(buf);
  assert.equal(tile.version, 1);
  assert.equal(tile.tileRow, 2);
  assert.equal(tile.rowCount, 4);
  assert.equal(tile.colCount, 3);
  assert.equal(tile.getCellText(1, 0), "ཧཱུྃ་བོད་ཡིག");
  assert.equal(tile.getCellText(2, 2), "r2c2");
  assert.equal((tile.getCellFlags(1, 0) & codec.CELL_FLAG_TIBETAN) !== 0, true);
  assert.equal((tile.getCellFlags(0, 1) & codec.CELL_FLAG_NUMERIC) !== 0, true);
  assert.equal(tile.rowHasTibetan(0), false);
  assert.equal(tile.rowHasTibetan(1), true);
  assert.equal(tile.rowHasTibetan(3), true);
});

test("decodeTileBinary rejects invalid magic", () => {
  const bad = new Uint8Array(32);
  assert.throws(() => codec.decodeTileBinary(bad), /magic/i);
});

test("TileLruCache evicts least recently used entry", () => {
  const cache = new codec.TileLruCache(2);
  const make = (r) => {
    const view = new DataView(buildSyntheticTile(1, 1));
    view.setUint32(8, r, true);
    return codec.decodeTileBinary(view.buffer);
  };
  cache.set(make(1));
  cache.set(make(2));
  assert.ok(cache.get(1, 0));
  cache.set(make(3)); // Evicts tile 2, keeps 1 and 3.
  assert.equal(cache.peek(2, 0), undefined);
  assert.ok(cache.peek(1, 0));
  assert.ok(cache.peek(3, 0));
  assert.equal(cache.hits, 1);
});

test("ARIA helpers format A1 references, formulas, and clamp window", () => {
  assert.equal(aria.colIndexToA1(0), "A");
  assert.equal(aria.colIndexToA1(12), "M");
  assert.equal(aria.colIndexToA1(26), "AA");

  const label = aria.formatAriaCellLabel({
    row: 0,
    col: 12,
    value: "75869.64",
    formula: "=J2*K2*(1-L2)",
    isEdited: true,
    hasTibetan: false,
  });
  assert.equal(label, "M2, 75869.64, formula =J2*K2*(1-L2)");

  const win = aria.computeAriaWindow(999_990, 40, 1_000_000, 18, 32);
  assert.equal(win.startRow, 999_990);
  assert.equal(win.endRow, 1_000_000);
  assert.equal(win.endCol, 18);
});
