//! ChangeSet lifecycle manager persisted under `.raben/changesets/<id>/changeset.json`.

pub mod diff;
pub mod journal;
pub mod overlay;
pub mod rebase;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{ErrorCode, RabenError};
use crate::schema::serialize_deterministic_json;
pub use diff::{
    BlobProvenanceSummary, ChangeSetDiffView, LargeTableDiff, NumericColDelta, SidecarFormulaDelta,
    SuspiciousCharHit, build_diff_view,
};
pub use journal::{
    ABSENT_SENTINEL, RecoveryReport, accept_with_journal, acquire_workspace_lock,
    file_hash_or_absent, is_network_filesystem, recover_incomplete_journals,
};
pub use overlay::{OverlayEntry, StagedOverlayCache};
pub use rebase::{rebase_changeset, split_changeset};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeSetStatus {
    Pending,
    Accepted,
    Rejected,
    Stale,
    Expired,
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeOp {
    pub op_id: String,
    pub path: String,
    pub kind: String,
    #[serde(default)]
    pub is_delete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_section_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_content: Option<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub invalidated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeSet {
    pub version: u32,
    pub id: String,
    pub rev: u64,
    pub actor: String,
    pub status: ChangeSetStatus,
    pub summary: String,
    /// Raw disk BLAKE3 hashes or `"absent"` sentinel for new files (includes paired `.meta.json`).
    pub base_hashes: BTreeMap<String, String>,
    pub operations: Vec<ChangeOp>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct ChangeSetManager {
    root: PathBuf,
}

impl ChangeSetManager {
    pub fn open(ws_root: &Path) -> Self {
        Self {
            root: ws_root.join(".raben").join("changesets"),
        }
    }

    fn cs_json_path(&self, id: &str) -> PathBuf {
        self.root.join(id).join("changeset.json")
    }

    pub fn save_changeset(&self, cs: &ChangeSet) -> Result<(), RabenError> {
        let dir = self.root.join(&cs.id);
        std::fs::create_dir_all(&dir).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create changeset dir {}: {e}", dir.display()),
            )
        })?;
        let text = serialize_deterministic_json(cs)?;
        std::fs::write(self.cs_json_path(&cs.id), text).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write changeset.json: {e}"),
            )
        })
    }

    pub fn get_status(&self, id: &str) -> Result<ChangeSet, RabenError> {
        let path = self.cs_json_path(id);
        let raw = std::fs::read_to_string(&path).map_err(|_| {
            RabenError::new(
                ErrorCode::ERR_CHANGESET_NOT_FOUND,
                format!("changeset not found: {id}"),
            )
        })?;
        serde_json::from_str(&raw).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("corrupt changeset.json for {id}: {e}"),
            )
        })
    }

    pub fn list_pending(&self) -> Vec<ChangeSet> {
        let Ok(rd) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in rd.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            if let Ok(cs) = self.get_status(&id)
                && cs.status == ChangeSetStatus::Pending
            {
                out.push(cs);
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Create a new ChangeSet or append an operation using optimistic `expected_rev` checking.
    pub fn create_or_append(
        &self,
        ws_root: &Path,
        id: &str,
        actor: &str,
        summary: &str,
        expected_rev: Option<u64>,
        op: ChangeOp,
    ) -> Result<ChangeSet, RabenError> {
        let mut cs = if self.cs_json_path(id).exists() {
            let existing = self.get_status(id)?;
            if existing.status != ChangeSetStatus::Pending {
                return Err(RabenError::new(
                    ErrorCode::ERR_CHANGESET_NOT_PENDING,
                    format!("changeset {id} is not pending"),
                ));
            }
            if let Some(rev) = expected_rev
                && existing.rev != rev
            {
                return Err(RabenError::new(
                    ErrorCode::ERR_CHANGESET_REV_CONFLICT,
                    format!("expected rev {rev}, found {}", existing.rev),
                )
                .with_detail("expected_rev", rev)
                .with_detail("actual_rev", existing.rev));
            }
            existing
        } else {
            ChangeSet {
                version: 1,
                id: id.to_string(),
                rev: 0,
                actor: actor.to_string(),
                status: ChangeSetStatus::Pending,
                summary: summary.to_string(),
                base_hashes: BTreeMap::new(),
                operations: Vec::new(),
                extra: BTreeMap::new(),
            }
        };

        cs.base_hashes
            .entry(op.path.clone())
            .or_insert_with(|| file_hash_or_absent(&ws_root.join(&op.path)));
        if let Some(mp) = &op.meta_path {
            cs.base_hashes
                .entry(mp.clone())
                .or_insert_with(|| file_hash_or_absent(&ws_root.join(mp)));
        }

        // Invalidate any prior blob_output ops depending on this modified path.
        for prev in &mut cs.operations {
            if prev.depends_on.iter().any(|d| d == &op.path) {
                prev.invalidated = true;
            }
        }

        cs.operations.push(op);
        cs.rev += 1;
        self.save_changeset(&cs)?;
        Ok(cs)
    }

    pub fn discard(&self, id: &str, actor: &str) -> Result<ChangeSet, RabenError> {
        let mut cs = self.get_status(id)?;
        if cs.actor != actor {
            return Err(RabenError::new(
                ErrorCode::ERR_CHANGESET_ACTOR_MISMATCH,
                format!("changeset {id} owned by {}, not {actor}", cs.actor),
            ));
        }
        if cs.status != ChangeSetStatus::Pending {
            return Err(RabenError::new(
                ErrorCode::ERR_CHANGESET_NOT_PENDING,
                format!("changeset {id} is not pending"),
            ));
        }
        cs.status = ChangeSetStatus::Rejected;
        cs.rev += 1;
        self.save_changeset(&cs)?;
        Ok(cs)
    }

    pub fn reject(&self, id: &str) -> Result<ChangeSet, RabenError> {
        let mut cs = self.get_status(id)?;
        if cs.status != ChangeSetStatus::Pending {
            return Err(RabenError::new(
                ErrorCode::ERR_CHANGESET_NOT_PENDING,
                format!("changeset {id} is not pending"),
            ));
        }
        cs.status = ChangeSetStatus::Rejected;
        cs.rev += 1;
        self.save_changeset(&cs)?;
        Ok(cs)
    }
}
