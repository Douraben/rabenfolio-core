/**
 * Zero-copy Little-Endian Binary Columnar Frame v1 decoder and O(1) LRU tile cache
 * matching `src-tauri/src/tile.rs`.
 */

export const FRAME_HEADER_BYTES = 32;
export const FRAME_VERSION = 1;

export const CELL_FLAG_NUMERIC = 1 << 0;
export const CELL_FLAG_EDITED = 1 << 1;
export const CELL_FLAG_FORMULA = 1 << 2;
export const CELL_FLAG_TIBETAN = 1 << 3;

const CELL_LEN_MASK = 0x00ff_ffff;
const utf8Decoder = new TextDecoder("utf-8");

export interface DecodedTile {
  readonly version: number;
  readonly frameFlags: number;
  readonly tileRow: number;
  readonly tileCol: number;
  readonly rowCount: number;
  readonly colCount: number;
  readonly tibetanRowMask: bigint;
  readonly byteLength: number;
  getCellText(rowOffset: number, colOffset: number): string;
  getCellFlags(rowOffset: number, colOffset: number): number;
  rowHasTibetan(rowOffset: number): boolean;
}

export function normalizeRawBytes(payload: ArrayBuffer | ArrayBufferView | number[]): Uint8Array {
  if (payload instanceof ArrayBuffer) {
    return new Uint8Array(payload);
  }
  if (ArrayBuffer.isView(payload)) {
    return new Uint8Array(payload.buffer, payload.byteOffset, payload.byteLength);
  }
  if (Array.isArray(payload)) {
    return new Uint8Array(payload);
  }
  throw new Error(`Unsupported binary channel payload type: ${typeof payload}`);
}

export function decodeTileBinary(payload: ArrayBuffer | ArrayBufferView | number[]): DecodedTile {
  const bytes = normalizeRawBytes(payload);
  if (bytes.byteLength < FRAME_HEADER_BYTES) {
    throw new Error(`Tile frame truncated: ${bytes.byteLength} < ${FRAME_HEADER_BYTES}`);
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  // Magic: "RFTL" (0x52, 0x46, 0x54, 0x4C)
  if (bytes[0] !== 0x52 || bytes[1] !== 0x46 || bytes[2] !== 0x54 || bytes[3] !== 0x4c) {
    throw new Error("Invalid tile frame magic (expected RFTL)");
  }
  const version = view.getUint16(4, true);
  if (version !== FRAME_VERSION) {
    throw new Error(`Unsupported tile frame version: ${version}`);
  }
  const frameFlags = view.getUint16(6, true);
  const tileRow = view.getUint32(8, true);
  const tileCol = view.getUint32(12, true);
  const rowCount = view.getUint16(16, true);
  const colCount = view.getUint16(18, true);
  const tibetanRowMask = view.getBigUint64(20, true);
  const stringBlobLen = view.getUint32(28, true);

  const indexLen = colCount * rowCount * 8;
  const poolStart = FRAME_HEADER_BYTES + indexLen;
  if (poolStart + stringBlobLen > bytes.byteLength) {
    throw new Error(
      `Tile frame payload underflow: need ${poolStart + stringBlobLen}, got ${bytes.byteLength}`,
    );
  }

  const pool = bytes.subarray(poolStart, poolStart + stringBlobLen);

  return {
    version,
    frameFlags,
    tileRow,
    tileCol,
    rowCount,
    colCount,
    tibetanRowMask,
    byteLength: bytes.byteLength,
    getCellText(rowOffset: number, colOffset: number): string {
      const entry = FRAME_HEADER_BYTES + (colOffset * rowCount + rowOffset) * 8;
      const offset = view.getUint32(entry, true);
      const packed = view.getUint32(entry + 4, true);
      const len = packed & CELL_LEN_MASK;
      if (len === 0) {
        return "";
      }
      return utf8Decoder.decode(pool.subarray(offset, offset + len));
    },
    getCellFlags(rowOffset: number, colOffset: number): number {
      const entry = FRAME_HEADER_BYTES + (colOffset * rowCount + rowOffset) * 8;
      const packed = view.getUint32(entry + 4, true);
      return packed >>> 24;
    },
    rowHasTibetan(rowOffset: number): boolean {
      return ((tibetanRowMask >> BigInt(rowOffset)) & 1n) === 1n;
    },
  };
}

export class TileLruCache {
  private readonly maxEntries: number;
  private readonly map = new Map<string, DecodedTile>();
  public hits = 0;
  public misses = 0;

  constructor(maxEntries = 256) {
    this.maxEntries = maxEntries;
  }

  static key(tileRow: number, tileCol: number): string {
    return `${tileRow}:${tileCol}`;
  }

  get(tileRow: number, tileCol: number): DecodedTile | undefined {
    const k = TileLruCache.key(tileRow, tileCol);
    const hit = this.map.get(k);
    if (!hit) {
      this.misses += 1;
      return undefined;
    }
    this.hits += 1;
    // Refresh recency in O(1) via Map insertion order.
    this.map.delete(k);
    this.map.set(k, hit);
    return hit;
  }

  peek(tileRow: number, tileCol: number): DecodedTile | undefined {
    return this.map.get(TileLruCache.key(tileRow, tileCol));
  }

  set(tile: DecodedTile): void {
    const k = TileLruCache.key(tile.tileRow, tile.tileCol);
    if (this.map.has(k)) {
      this.map.delete(k);
    } else if (this.map.size >= this.maxEntries) {
      const oldest = this.map.keys().next().value;
      if (oldest !== undefined) {
        this.map.delete(oldest);
      }
    }
    this.map.set(k, tile);
  }

  delete(tileRow: number, tileCol: number): void {
    this.map.delete(TileLruCache.key(tileRow, tileCol));
  }

  get size(): number {
    return this.map.size;
  }

  hitRate(): number {
    const total = this.hits + this.misses;
    return total === 0 ? 0 : this.hits / total;
  }

  resetStats(): void {
    this.hits = 0;
    this.misses = 0;
  }
}
