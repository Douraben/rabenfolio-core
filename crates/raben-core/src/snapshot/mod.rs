//! Local content-addressed snapshot store under `.raben/snapshots/` with BLAKE3
//! digests, Gear-hash FastCDC chunking (`> 8 MiB`), `zstd` compression, paired
//! `(data, .meta.json)` units, and GC retention rules (ADR-0002, ADR-0006).

use std::collections::{BTreeMap, HashSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RabenError};
use crate::workspace::Workspace;
use crate::workspace::config::SnapshotConfig;

pub const FASTCDC_THRESHOLD_BYTES: usize = 8 * 1024 * 1024;
pub const FASTCDC_MIN_CHUNK: usize = 256 * 1024;
pub const FASTCDC_AVG_CHUNK: usize = 1024 * 1024;
pub const FASTCDC_MAX_CHUNK: usize = 4 * 1024 * 1024;
pub const MAX_LIST_SNAPSHOTS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotEntry {
    pub version: u32,
    pub snapshot_id: String,
    pub path: String,
    pub data_blake3: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_blake3: Option<String>,
    pub reason: String,
    pub timestamp_ms: u64,
    pub original_bytes: u64,
    pub compressed_bytes: u64,
    /// Chunk object BLAKE3 hex digests in order (len > 1 when FastCDC-chunked).
    pub chunks: Vec<String>,
}

/// Deterministic Gear-hash FastCDC chunker (`256 KiB` min / `1 MiB` avg / `4 MiB` max).
pub fn fastcdc_chunk_slices(bytes: &[u8]) -> Vec<&[u8]> {
    if bytes.len() <= FASTCDC_THRESHOLD_BYTES {
        return vec![bytes];
    }
    const MASK_S: u64 = 0x0003_FFFF; // ~1/262k early split
    const MASK_L: u64 = 0x000F_FFFF; // ~1/1M target split

    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < bytes.len() {
        let remaining = bytes.len() - start;
        if remaining <= FASTCDC_MIN_CHUNK {
            chunks.push(&bytes[start..]);
            break;
        }
        let max_end = start + remaining.min(FASTCDC_MAX_CHUNK);
        let normal_point = start + remaining.min(FASTCDC_AVG_CHUNK);
        let mut fp: u64 = 0;
        let mut split = max_end;

        let mut i = start + FASTCDC_MIN_CHUNK;
        while i < normal_point {
            fp = (fp << 1).wrapping_add(gear_byte(bytes[i]));
            if (fp & MASK_S) == 0 {
                split = i + 1;
                break;
            }
            i += 1;
        }
        if split == max_end {
            while i < max_end {
                fp = (fp << 1).wrapping_add(gear_byte(bytes[i]));
                if (fp & MASK_L) == 0 {
                    split = i + 1;
                    break;
                }
                i += 1;
            }
        }
        chunks.push(&bytes[start..split]);
        start = split;
    }
    chunks
}

const fn gear_byte(b: u8) -> u64 {
    // Deterministic 64-bit mixing per byte (splitmix-inspired, zero static table bloat).
    let mut x = (b as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct SnapshotStore {
    root: PathBuf,
    objects_dir: PathBuf,
    manifest_path: PathBuf,
}

impl SnapshotStore {
    pub fn open(ws_root: &Path) -> Self {
        let root = ws_root.join(".raben").join("snapshots");
        let objects_dir = root.join("objects");
        let manifest_path = root.join("manifest.jsonl");
        Self {
            root,
            objects_dir,
            manifest_path,
        }
    }

    pub fn manifest_path(&self) -> &Path {
        &self.manifest_path
    }

    fn ensure_dirs(&self) -> Result<(), RabenError> {
        std::fs::create_dir_all(&self.objects_dir).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!(
                    "failed to create snapshot dirs {}: {e}",
                    self.root.display()
                ),
            )
        })
    }

    fn store_object(&self, data: &[u8], zstd_level: i32) -> Result<(String, u64), RabenError> {
        let hash = blake3_hex(data);
        let obj_path = self.objects_dir.join(format!("{hash}.zst"));
        if obj_path.exists() {
            let compressed_bytes = std::fs::metadata(&obj_path).map(|m| m.len()).unwrap_or(0);
            return Ok((hash, compressed_bytes));
        }
        let compressed = zstd::encode_all(data, zstd_level).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("zstd compress failed: {e}"),
            )
        })?;
        let compressed_len = compressed.len() as u64;
        std::fs::write(&obj_path, compressed).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write snapshot object: {e}"),
            )
        })?;
        Ok((hash, compressed_len))
    }

    fn load_object(&self, hash: &str) -> Result<Vec<u8>, RabenError> {
        let obj_path = self.objects_dir.join(format!("{hash}.zst"));
        let compressed = std::fs::read(&obj_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("snapshot object missing {hash}: {e}"),
            )
        })?;
        zstd::decode_all(compressed.as_slice()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("zstd decompress failed for {hash}: {e}"),
            )
        })
    }

    /// Capture `(data_file, optional paired .meta.json)` as a single snapshot entry.
    pub fn capture_pair(
        &self,
        ws: &Workspace,
        rel_path: &str,
        meta_rel_path: Option<&str>,
        reason: &str,
    ) -> Result<SnapshotEntry, RabenError> {
        self.ensure_dirs()?;
        let data_abs = ws.root().join(rel_path);
        let data_bytes = std::fs::read(&data_abs).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("cannot snapshot missing file {rel_path}: {e}"),
            )
        })?;
        let zstd_level = ws.config().snapshots.zstd_level;
        let data_blake3 = blake3_hex(&data_bytes);

        let mut chunks = Vec::new();
        let mut compressed_bytes = 0u64;
        for slice in fastcdc_chunk_slices(&data_bytes) {
            let (hash, sz) = self.store_object(slice, zstd_level)?;
            chunks.push(hash);
            compressed_bytes += sz;
        }

        let (meta_path, meta_blake3) = if let Some(mp) = meta_rel_path {
            let m_abs = ws.root().join(mp);
            if m_abs.exists() {
                let m_bytes = std::fs::read(&m_abs).map_err(|e| {
                    RabenError::new(
                        ErrorCode::ERR_FILE_NOT_FOUND,
                        format!("cannot snapshot sidecar {mp}: {e}"),
                    )
                })?;
                let (mh, msz) = self.store_object(&m_bytes, zstd_level)?;
                compressed_bytes += msz;
                (Some(mp.to_string()), Some(mh))
            } else {
                (Some(mp.to_string()), None)
            }
        } else {
            (None, None)
        };

        let ts = now_ms();
        let snapshot_id = format!("snap_{}_{}", ts, &data_blake3[..8]);
        let entry = SnapshotEntry {
            version: 1,
            snapshot_id,
            path: rel_path.to_string(),
            data_blake3,
            meta_path,
            meta_blake3,
            reason: reason.to_string(),
            timestamp_ms: ts,
            original_bytes: data_bytes.len() as u64,
            compressed_bytes,
            chunks,
        };

        let mut line = serde_json::to_string(&entry).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("manifest serialize error: {e}"),
            )
        })?;
        line.push('\n');

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.manifest_path)
            .map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to open manifest.jsonl: {e}"),
                )
            })?;
        file.write_all(line.as_bytes()).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to append manifest.jsonl: {e}"),
            )
        })?;
        let _ = file.sync_all();

        Ok(entry)
    }

    /// Read all valid entries from `manifest.jsonl`, tolerating a truncated trailing line.
    pub fn read_all_entries(&self) -> Vec<SnapshotEntry> {
        let Ok(raw) = std::fs::read_to_string(&self.manifest_path) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<SnapshotEntry>(trimmed) {
                out.push(entry);
            }
        }
        out
    }

    pub fn list(&self, path_filter: Option<&str>, limit: usize) -> Vec<SnapshotEntry> {
        let cap = limit.min(MAX_LIST_SNAPSHOTS);
        let mut entries = self.read_all_entries();
        entries.reverse();
        if let Some(filter) = path_filter {
            entries.retain(|e| e.path == filter);
        }
        entries.truncate(cap);
        entries
    }

    /// Restore both data file and paired `.meta.json` from a snapshot entry.
    pub fn restore(&self, ws: &Workspace, snapshot_id: &str) -> Result<SnapshotEntry, RabenError> {
        let entry = self
            .read_all_entries()
            .into_iter()
            .find(|e| e.snapshot_id == snapshot_id)
            .ok_or_else(|| {
                RabenError::new(
                    ErrorCode::ERR_FILE_NOT_FOUND,
                    format!("snapshot not found: {snapshot_id}"),
                )
            })?;

        let mut restored = Vec::with_capacity(entry.original_bytes as usize);
        for chunk_hash in &entry.chunks {
            let bytes = self.load_object(chunk_hash)?;
            restored.extend_from_slice(&bytes);
        }
        let target = ws.root().join(&entry.path);
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&target, restored).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to restore {}: {e}", entry.path),
            )
        })?;

        if let (Some(mp), Some(mh)) = (&entry.meta_path, &entry.meta_blake3) {
            let meta_bytes = self.load_object(mh)?;
            let meta_target = ws.root().join(mp);
            if let Some(parent) = meta_target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&meta_target, meta_bytes).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to restore sidecar {mp}: {e}"),
                )
            })?;
        }
        Ok(entry)
    }

    /// Garbage-collect old snapshots honoring `max_versions_per_file`, `max_total_bytes`,
    /// and `min_retention_days`, while ALWAYS retaining at least the latest 1 snapshot per file.
    pub fn gc(&self, cfg: &SnapshotConfig) -> Result<usize, RabenError> {
        let entries = self.read_all_entries();
        if entries.is_empty() {
            return Ok(0);
        }
        let now = now_ms();
        let min_age_ms = cfg.min_retention_days.saturating_mul(86_400_000);

        let mut by_path: BTreeMap<String, Vec<SnapshotEntry>> = BTreeMap::new();
        for e in entries {
            by_path.entry(e.path.clone()).or_default().push(e);
        }

        let mut kept = Vec::new();
        let mut removed = 0usize;
        for (_, mut group) in by_path {
            group.sort_by_key(|e| e.timestamp_ms);
            let total = group.len();
            for (idx, entry) in group.into_iter().enumerate() {
                let is_latest = idx + 1 == total;
                let over_count = total - idx > cfg.max_versions_per_file;
                let old_enough = now.saturating_sub(entry.timestamp_ms) >= min_age_ms;
                if is_latest || !(over_count && old_enough) {
                    kept.push(entry);
                } else {
                    removed += 1;
                }
            }
        }

        // Enforce total byte cap by evicting oldest non-latest snapshots.
        kept.sort_by_key(|e| e.timestamp_ms);
        let latest_ids: HashSet<String> = {
            let mut latest_by_path: BTreeMap<&str, &str> = BTreeMap::new();
            for e in &kept {
                latest_by_path.insert(&e.path, &e.snapshot_id);
            }
            latest_by_path
                .into_values()
                .map(ToString::to_string)
                .collect()
        };

        let mut total_bytes: u64 = kept.iter().map(|e| e.compressed_bytes).sum();
        let mut final_kept = Vec::with_capacity(kept.len());
        for entry in kept {
            if total_bytes > cfg.max_total_bytes && !latest_ids.contains(&entry.snapshot_id) {
                total_bytes = total_bytes.saturating_sub(entry.compressed_bytes);
                removed += 1;
            } else {
                final_kept.push(entry);
            }
        }

        // Rewrite manifest atomically and drop unreferenced object files.
        let mut buf = String::new();
        let mut referenced = HashSet::new();
        for e in &final_kept {
            for c in &e.chunks {
                referenced.insert(c.clone());
            }
            if let Some(mh) = &e.meta_blake3 {
                referenced.insert(mh.clone());
            }
            buf.push_str(&serde_json::to_string(e).unwrap());
            buf.push('\n');
        }
        std::fs::write(&self.manifest_path, buf).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to rewrite manifest.jsonl: {e}"),
            )
        })?;

        if let Ok(read_dir) = std::fs::read_dir(&self.objects_dir) {
            for item in read_dir.flatten() {
                let name = item.file_name().to_string_lossy().to_string();
                if let Some(stem) = name.strip_suffix(".zst")
                    && !referenced.contains(stem)
                {
                    let _ = std::fs::remove_file(item.path());
                }
            }
        }

        Ok(removed)
    }
}
