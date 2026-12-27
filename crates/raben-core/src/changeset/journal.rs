//! Four-phase crash-safe `commit.journal` (`PREPARE -> COMMIT -> FINALIZE -> RECOVERY`),
//! tiered OS advisory locking (`fs4`), and network filesystem detection (ADR-0006).

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::changeset::{ChangeSet, ChangeSetManager, ChangeSetStatus};
use crate::error::{ErrorCode, RabenError, Warning};
use crate::snapshot::{SnapshotStore, blake3_hex};
use crate::workspace::Workspace;

pub const ABSENT_SENTINEL: &str = "absent";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalItem {
    pub target_rel: String,
    pub tmp_rel: String,
    pub is_delete: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JournalPhase {
    Prepared,
    Committing,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryReport {
    pub changeset_id: String,
    /// `"rolled_back"` or `"rolled_forward"`.
    pub action: String,
}

/// Acquire `.raben/locks/workspace.lock` with tiered timeout (`lock_timeout_ms` or `maintenance_lock_timeout_ms`).
pub fn acquire_workspace_lock(ws_root: &Path, timeout_ms: u64) -> Result<File, RabenError> {
    let lock_dir = ws_root.join(".raben").join("locks");
    std::fs::create_dir_all(&lock_dir).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("failed to create locks dir: {e}"),
        )
    })?;
    let lock_path = lock_dir.join("workspace.lock");
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_WORKSPACE_LOCKED,
                format!("failed to open workspace.lock: {e}"),
            )
        })?;

    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1));
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return Err(RabenError::new(
                        ErrorCode::ERR_WORKSPACE_LOCKED,
                        format!("timed out waiting {timeout_ms} ms for workspace.lock"),
                    ));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::Error(e)) => {
                return Err(RabenError::new(
                    ErrorCode::ERR_WORKSPACE_LOCKED,
                    format!("workspace lock error: {e}"),
                ));
            }
        }
    }
}

/// Best-effort detection for SMB/NFS/cloud-mounted paths where advisory locks may degrade.
pub fn is_network_filesystem(path: &Path) -> bool {
    let s = path.to_string_lossy().to_ascii_lowercase();
    s.starts_with("\\\\") || s.contains("/smb/") || s.contains("/nfs/") || s.contains("/afp/")
}

pub fn warn_if_network_filesystem(path: &Path) {
    if is_network_filesystem(path) {
        eprintln!(
            "warn: workspace {} appears to reside on a network filesystem; advisory lock protection is degraded",
            path.display()
        );
    }
}

pub fn file_hash_or_absent(path: &Path) -> String {
    match std::fs::read(path) {
        Ok(bytes) => blake3_hex(&bytes),
        Err(_) => ABSENT_SENTINEL.to_string(),
    }
}

fn journal_path(ws_root: &Path, changeset_id: &str) -> PathBuf {
    ws_root
        .join(".raben")
        .join("changesets")
        .join(changeset_id)
        .join("commit.journal")
}

fn append_journal_line(path: &Path, line: &str) -> Result<(), RabenError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create journal dir: {e}"),
            )
        })?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to open commit.journal: {e}"),
            )
        })?;
    writeln!(f, "{line}").map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("failed to write commit.journal: {e}"),
        )
    })?;
    let _ = f.sync_all();
    Ok(())
}

/// Execute crash-safe 4-phase commit for a pending `ChangeSet`.
///
/// `on_after_rename` is used exclusively by crash-injection tests to simulate process
/// termination between individual atomic renames.
pub fn accept_with_journal(
    mgr: &ChangeSetManager,
    ws: &Workspace,
    changeset_id: &str,
    on_after_rename: Option<&dyn Fn(usize) -> Result<(), RabenError>>,
) -> Result<(ChangeSet, Vec<Warning>), RabenError> {
    let mut cs = mgr.get_status(changeset_id)?;
    if cs.status != ChangeSetStatus::Pending {
        return Err(RabenError::new(
            ErrorCode::ERR_CHANGESET_NOT_PENDING,
            format!("changeset {changeset_id} is not pending ({:?})", cs.status),
        ));
    }
    if cs.operations.iter().any(|op| op.invalidated) {
        return Err(RabenError::new(
            ErrorCode::ERR_CHANGESET_BLOB_INVALIDATED,
            format!("changeset {changeset_id} contains invalidated staged blob(s)"),
        ));
    }

    let warnings = Vec::new();
    warn_if_network_filesystem(ws.root());

    // Re-validate every target path against the write sandbox (guards against tampered changeset.json).
    for op in &cs.operations {
        let _ = ws.resolve_write(&op.path)?;
    }

    // Deduplicate operations by path keeping the latest staged op in deterministic order,
    // preventing temp-file collisions when a single ChangeSet modifies a file multiple times.
    let mut last_idx_by_path: BTreeMap<&str, usize> = BTreeMap::new();
    for (idx, op) in cs.operations.iter().enumerate() {
        last_idx_by_path.insert(op.path.as_str(), idx);
    }
    let effective_ops: Vec<(usize, &crate::changeset::ChangeOp)> = cs
        .operations
        .iter()
        .enumerate()
        .filter(|(idx, op)| last_idx_by_path.get(op.path.as_str()) == Some(idx))
        .collect();

    // Phase 1a (OUTSIDE lock): capture snapshots and stage sibling temp files + fsync.
    let snap_store = SnapshotStore::open(ws.root());
    let mut staged_items: Vec<JournalItem> = Vec::new();
    for (op_idx, op) in effective_ops {
        let target_abs = ws.root().join(&op.path);
        if target_abs.exists() && !op.is_delete {
            let meta_rel = op.meta_path.as_deref();
            let _ = snap_store.capture_pair(
                ws,
                &op.path,
                meta_rel,
                &format!("accept:{changeset_id}"),
            )?;
        }
        if op.is_delete {
            staged_items.push(JournalItem {
                target_rel: op.path.clone(),
                tmp_rel: String::new(),
                is_delete: true,
            });
            continue;
        }
        let blob_bytes_opt: Option<Vec<u8>> = if let Some(blob_rel) = &op.blob_rel_path {
            let blob_abs = ws
                .root()
                .join(".raben")
                .join("changesets")
                .join(changeset_id)
                .join(blob_rel);
            let bytes = std::fs::read(&blob_abs).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_NOT_FOUND,
                    format!("failed to read staged blob {blob_rel}: {e}"),
                )
            })?;
            Some(bytes)
        } else {
            op.content.as_ref().map(|s| s.as_bytes().to_vec())
        };
        let Some(raw_bytes) = blob_bytes_opt else {
            continue;
        };
        let parent = target_abs.parent().unwrap_or(ws.root());
        std::fs::create_dir_all(parent).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create parent dir for {}: {e}", op.path),
            )
        })?;
        let fname = target_abs
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file");
        let tmp_name = format!(".{fname}.raben-tmp-{changeset_id}-{op_idx}");
        let tmp_abs = parent.join(&tmp_name);
        let mut f = File::create(&tmp_abs).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create temp file {}: {e}", tmp_abs.display()),
            )
        })?;
        f.write_all(&raw_bytes).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("failed to write temp file: {e}"),
            )
        })?;
        let _ = f.sync_all();
        let tmp_rel = tmp_abs
            .strip_prefix(ws.root())
            .unwrap_or(&tmp_abs)
            .to_string_lossy()
            .replace('\\', "/");
        staged_items.push(JournalItem {
            target_rel: op.path.clone(),
            tmp_rel,
            is_delete: false,
        });

        // Couple paired sidecar `.meta.json` into the exact same atomic journal unit.
        if let (Some(mp), Some(mc)) = (&op.meta_path, &op.meta_content) {
            let meta_abs = ws.root().join(mp);
            let mparent = meta_abs.parent().unwrap_or(ws.root());
            std::fs::create_dir_all(mparent).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to create sidecar dir: {e}"),
                )
            })?;
            let mfname = meta_abs
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("meta.json");
            let mtmp_abs = mparent.join(format!(".{mfname}.raben-tmp-{changeset_id}-{op_idx}"));
            let mut mf = File::create(&mtmp_abs).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to create sidecar temp file: {e}"),
                )
            })?;
            mf.write_all(mc.as_bytes()).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_TOO_LARGE,
                    format!("failed to write sidecar temp file: {e}"),
                )
            })?;
            let _ = mf.sync_all();
            let mtmp_rel = mtmp_abs
                .strip_prefix(ws.root())
                .unwrap_or(&mtmp_abs)
                .to_string_lossy()
                .replace('\\', "/");
            staged_items.push(JournalItem {
                target_rel: mp.clone(),
                tmp_rel: mtmp_rel,
                is_delete: false,
            });
        }
    }

    // Phase 1b (INSIDE lock): verify all base_hashes (including "absent" TOCTOU sentinel).
    let lock = acquire_workspace_lock(ws.root(), ws.config().locking.maintenance_lock_timeout_ms)?;
    for (rel, expected_hash) in &cs.base_hashes {
        let actual = file_hash_or_absent(&ws.root().join(rel));
        if &actual != expected_hash {
            // Clean up staged temp files before returning stale error.
            for item in &staged_items {
                if !item.tmp_rel.is_empty() {
                    let _ = std::fs::remove_file(ws.root().join(&item.tmp_rel));
                }
            }
            cs.status = ChangeSetStatus::Stale;
            cs.rev += 1;
            let _ = mgr.save_changeset(&cs);
            return Err(RabenError::new(
                ErrorCode::ERR_CHANGESET_STALE,
                format!("target {rel} changed on disk since changeset {changeset_id} was staged"),
            )
            .with_detail("path", rel.clone())
            .with_detail("expected_blake3", expected_hash.clone())
            .with_detail("actual_blake3", actual));
        }
    }

    let jpath = journal_path(ws.root(), changeset_id);
    let manifest_json = serde_json::to_string(&staged_items).unwrap();
    append_journal_line(&jpath, &format!("PREPARED {manifest_json}"))?;

    // Phase 2: COMMIT — rename each temp file atomically and journal progress.
    append_journal_line(&jpath, "COMMIT")?;
    for (idx, item) in staged_items.iter().enumerate() {
        let target_abs = ws.root().join(&item.target_rel);
        if item.is_delete {
            if target_abs.exists() {
                let _ = std::fs::remove_file(&target_abs);
            }
        } else {
            let tmp_abs = ws.root().join(&item.tmp_rel);
            std::fs::rename(&tmp_abs, &target_abs).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("atomic rename failed for {}: {e}", item.target_rel),
                )
            })?;
        }
        append_journal_line(&jpath, &format!("RENAMED {}", item.target_rel))?;
        if let Some(hook) = on_after_rename {
            hook(idx)?;
        }
    }

    // Phase 3: FINALIZE.
    cs.status = ChangeSetStatus::Accepted;
    cs.rev += 1;
    mgr.save_changeset(&cs)?;
    append_journal_line(&jpath, "DONE")?;
    drop(lock);

    Ok((cs, warnings))
}

/// Phase 4: RECOVERY — scan `.raben/changesets/*/commit.journal` on startup and
/// roll back incomplete `PREPARED` journals or roll forward incomplete `COMMIT` journals.
pub fn recover_incomplete_journals(
    mgr: &ChangeSetManager,
    ws: &Workspace,
) -> Result<Vec<RecoveryReport>, RabenError> {
    let cs_dir = ws.root().join(".raben").join("changesets");
    let Ok(read_dir) = std::fs::read_dir(&cs_dir) else {
        return Ok(Vec::new());
    };
    let mut reports = Vec::new();
    for entry in read_dir.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let cs_id = entry.file_name().to_string_lossy().to_string();
        let jpath = entry.path().join("commit.journal");
        if !jpath.exists() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&jpath) else {
            continue;
        };
        let lines: Vec<&str> = raw.lines().collect();
        if lines.iter().any(|l| l.trim() == "DONE") {
            continue;
        }
        let Some(prepared_line) = lines.iter().find_map(|l| l.strip_prefix("PREPARED ")) else {
            continue;
        };
        let Ok(items) = serde_json::from_str::<Vec<JournalItem>>(prepared_line) else {
            continue;
        };
        let has_commit = lines.iter().any(|l| l.trim() == "COMMIT");
        if !has_commit {
            // Roll back PREPARE: remove sibling temp files and keep ChangeSet pending.
            for item in items {
                if !item.tmp_rel.is_empty() {
                    let _ = std::fs::remove_file(ws.root().join(item.tmp_rel));
                }
            }
            append_journal_line(&jpath, "DONE")?;
            reports.push(RecoveryReport {
                changeset_id: cs_id,
                action: "rolled_back".to_string(),
            });
        } else {
            // Roll forward COMMIT: finish any remaining temp renames and finalize ChangeSet.
            for item in items {
                let target_abs = ws.root().join(&item.target_rel);
                if item.is_delete {
                    if target_abs.exists() {
                        let _ = std::fs::remove_file(&target_abs);
                    }
                } else {
                    let tmp_abs = ws.root().join(&item.tmp_rel);
                    if tmp_abs.exists() {
                        let _ = std::fs::rename(&tmp_abs, &target_abs);
                    }
                }
            }
            if let Ok(mut cs) = mgr.get_status(&cs_id) {
                cs.status = ChangeSetStatus::Accepted;
                cs.rev += 1;
                let _ = mgr.save_changeset(&cs);
            }
            append_journal_line(&jpath, "DONE")?;
            reports.push(RecoveryReport {
                changeset_id: cs_id,
                action: "rolled_forward".to_string(),
            });
        }
    }
    let _ = BTreeMap::<String, String>::new();
    Ok(reports)
}
