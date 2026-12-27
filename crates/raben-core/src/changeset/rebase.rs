//! Non-overlapping Markdown section rebase and dependency-aware ChangeSet split
//! (Contract 02 §1.3 and §1.4).

use crate::changeset::journal::file_hash_or_absent;
use crate::changeset::{ChangeSet, ChangeSetManager, ChangeSetStatus};
use crate::doc_md::{MdPatchMode, MdPatchRequest, md_apply_patch, md_get_outline};
use crate::error::{ErrorCode, RabenError, Warning, WarningCode};
use crate::workspace::Workspace;

/// Rebase a stale `.md` ChangeSet when external edits only touched non-overlapping sections.
pub fn rebase_changeset(
    mgr: &ChangeSetManager,
    ws: &Workspace,
    changeset_id: &str,
) -> Result<ChangeSet, RabenError> {
    let mut cs = mgr.get_status(changeset_id)?;
    for op in &mut cs.operations {
        if !op.path.ends_with(".md") {
            continue;
        }
        let (Some(section_id), Some(expected_sha)) = (&op.section_id, &op.expected_section_sha)
        else {
            continue;
        };
        let abs = ws.root().join(&op.path);
        let current = std::fs::read_to_string(&abs).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("cannot rebase missing file {}: {e}", op.path),
            )
        })?;
        let outline = md_get_outline(&current);
        let sec = outline
            .sections
            .iter()
            .find(|s| s.section_id == *section_id)
            .ok_or_else(|| {
                RabenError::new(
                    ErrorCode::ERR_SECTION_NOT_FOUND,
                    format!("section {section_id} no longer exists in {}", op.path),
                )
            })?;
        if &sec.section_sha != expected_sha {
            return Err(RabenError::new(
                ErrorCode::ERR_SECTION_CONFLICT,
                format!("target section {section_id} was modified externally"),
            ));
        }
        let patched = md_apply_patch(
            &current,
            &MdPatchRequest {
                section_id: section_id.clone(),
                mode: MdPatchMode::Replace,
                content: op.patch_content.clone().or_else(|| op.content.clone()),
                expected_section_sha: Some(expected_sha.clone()),
            },
        )?;
        op.content = Some(patched.updated_content);
        cs.base_hashes
            .insert(op.path.clone(), file_hash_or_absent(&abs));
    }

    cs.status = ChangeSetStatus::Pending;
    cs.rev += 1;
    mgr.save_changeset(&cs)?;
    Ok(cs)
}

/// Split excluded paths into a separate child ChangeSet, flagging stale dependents.
pub fn split_changeset(
    mgr: &ChangeSetManager,
    changeset_id: &str,
    exclude_paths: &[&str],
    strict: bool,
) -> Result<(ChangeSet, ChangeSet, Vec<Warning>), RabenError> {
    let mut parent = mgr.get_status(changeset_id)?;
    let mut warnings = Vec::new();

    // Check whether any kept operation depends on an excluded path (or vice versa).
    for op in &parent.operations {
        let kept = !exclude_paths.contains(&op.path.as_str());
        if kept {
            for dep in &op.depends_on {
                if exclude_paths.contains(&dep.as_str()) {
                    if strict {
                        return Err(RabenError::new(
                            ErrorCode::ERR_CHANGESET_DEPENDENT_STALE,
                            format!(
                                "excluding {dep} leaves dependent operation {} stale",
                                op.path
                            ),
                        )
                        .with_detail("excluded", dep.clone())
                        .with_detail("dependent", op.path.clone()));
                    }
                    warnings.push(
                        Warning::new(
                            WarningCode::W_FORMULA_DEPENDENT_STALE,
                            format!(
                                "excluding {dep} may leave dependent {} stale after accept",
                                op.path
                            ),
                        )
                        .with_detail("excluded", dep.clone())
                        .with_detail("dependent", op.path.clone()),
                    );
                }
            }
        }
    }

    let mut kept_ops = Vec::new();
    let mut excluded_ops = Vec::new();
    for op in parent.operations.drain(..) {
        if exclude_paths.contains(&op.path.as_str()) {
            excluded_ops.push(op);
        } else {
            kept_ops.push(op);
        }
    }

    let mut child_hashes = std::collections::BTreeMap::new();
    for p in exclude_paths {
        if let Some(h) = parent.base_hashes.remove(*p) {
            child_hashes.insert((*p).to_string(), h);
        }
    }

    parent.operations = kept_ops;
    parent.rev += 1;
    mgr.save_changeset(&parent)?;

    let child_id = format!("{changeset_id}_split");
    let child = ChangeSet {
        version: 1,
        id: child_id,
        rev: 1,
        actor: parent.actor.clone(),
        status: ChangeSetStatus::Pending,
        summary: format!("Split from {changeset_id}"),
        base_hashes: child_hashes,
        operations: excluded_ops,
        extra: Default::default(),
    };
    mgr.save_changeset(&child)?;

    Ok((parent, child, warnings))
}
