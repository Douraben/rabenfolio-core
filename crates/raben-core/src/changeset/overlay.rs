//! Staged Overlay cache metadata (`2 GiB` LRU cap, `> 64 MiB` incremental delta flag)
//! and `blob_output` upstream invalidation (Contract 02 §1.2.1).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const DEFAULT_OVERLAY_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const INCREMENTAL_OVERLAY_THRESHOLD_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayEntry {
    pub op_id: String,
    pub path: String,
    pub size_bytes: u64,
    pub last_access_ms: u64,
    pub incremental_mode: bool,
    pub depends_on: Vec<String>,
    pub invalidated: bool,
}

#[derive(Debug, Clone, Default)]
pub struct StagedOverlayCache {
    max_bytes: u64,
    entries: BTreeMap<String, OverlayEntry>,
}

impl StagedOverlayCache {
    pub fn new(max_bytes: u64) -> Self {
        Self {
            max_bytes: max_bytes.max(1),
            entries: BTreeMap::new(),
        }
    }

    pub fn insert(&mut self, mut entry: OverlayEntry) {
        entry.incremental_mode = entry.size_bytes > INCREMENTAL_OVERLAY_THRESHOLD_BYTES;
        self.entries.insert(entry.op_id.clone(), entry);
        self.evict_lru();
    }

    pub fn get(&self, op_id: &str) -> Option<&OverlayEntry> {
        self.entries.get(op_id)
    }

    pub fn total_bytes(&self) -> u64 {
        self.entries.values().map(|e| e.size_bytes).sum()
    }

    /// Mark any cached `blob_output` depending on `upstream_path` as invalidated.
    pub fn invalidate_dependents(&mut self, upstream_path: &str) -> Vec<String> {
        let mut invalidated_ops = Vec::new();
        for entry in self.entries.values_mut() {
            if entry.depends_on.iter().any(|d| d == upstream_path) && !entry.invalidated {
                entry.invalidated = true;
                invalidated_ops.push(entry.op_id.clone());
            }
        }
        invalidated_ops
    }

    fn evict_lru(&mut self) {
        while self.total_bytes() > self.max_bytes && self.entries.len() > 1 {
            let oldest = self
                .entries
                .values()
                .min_by_key(|e| e.last_access_ms)
                .map(|e| e.op_id.clone());
            if let Some(id) = oldest {
                self.entries.remove(&id);
            } else {
                break;
            }
        }
    }
}
