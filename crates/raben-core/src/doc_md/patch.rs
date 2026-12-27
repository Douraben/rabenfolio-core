//! Section-level Markdown patching with optimistic `expected_section_sha` conflict
//! detection and `outline_delta` reporting (`wasm32`-clean).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::doc_md::outline::{SectionInfo, md_get_outline, split_lines_keep_endings};
use crate::error::{ErrorCode, RabenError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MdPatchMode {
    Replace,
    InsertBefore,
    InsertAfter,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdPatchRequest {
    pub section_id: String,
    pub mode: MdPatchMode,
    pub content: Option<String>,
    pub expected_section_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MdPatchResult {
    pub updated_content: String,
    pub outline_delta: Vec<SectionInfo>,
    pub added_lines: usize,
    pub removed_lines: usize,
}

/// Apply a deterministic section-level patch while preserving document line endings
/// and leaving unrelated sections byte-for-byte untouched.
pub fn md_apply_patch(content: &str, req: &MdPatchRequest) -> Result<MdPatchResult, RabenError> {
    let before = md_get_outline(content);
    let target = before
        .sections
        .iter()
        .find(|s| s.section_id == req.section_id)
        .ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_SECTION_NOT_FOUND,
                format!("section not found: {}", req.section_id),
            )
            .with_detail("section_id", req.section_id.clone())
        })?;

    if let Some(expected) = &req.expected_section_sha
        && expected != &target.section_sha
    {
        return Err(RabenError::new(
            ErrorCode::ERR_SECTION_CONFLICT,
            format!("section {} sha mismatch", req.section_id),
        )
        .with_detail("section_id", req.section_id.clone())
        .with_detail("expected_section_sha", expected.clone())
        .with_detail("actual_section_sha", target.section_sha.clone()));
    }

    let uses_crlf = content.contains("\r\n");
    let eol = if uses_crlf { "\r\n" } else { "\n" };
    let lines = split_lines_keep_endings(content);
    let start_idx = target.start_line - 1;
    let end_idx = target.end_line;

    let normalize_payload = |raw: &str| -> String {
        let lf = raw.replace("\r\n", "\n");
        let mut s = if uses_crlf {
            lf.replace('\n', "\r\n")
        } else {
            lf
        };
        if !s.is_empty() && !s.ends_with('\n') {
            s.push_str(eol);
        }
        s
    };

    let mut updated = String::with_capacity(content.len() + 256);
    let (added_lines, removed_lines) = match req.mode {
        MdPatchMode::Replace => {
            let payload = normalize_payload(req.content.as_deref().unwrap_or(""));
            for line in &lines[..start_idx] {
                updated.push_str(line);
            }
            updated.push_str(&payload);
            for line in &lines[end_idx..] {
                updated.push_str(line);
            }
            (payload.lines().count(), end_idx - start_idx)
        }
        MdPatchMode::InsertBefore => {
            let payload = normalize_payload(req.content.as_deref().unwrap_or(""));
            for line in &lines[..start_idx] {
                updated.push_str(line);
            }
            updated.push_str(&payload);
            for line in &lines[start_idx..] {
                updated.push_str(line);
            }
            (payload.lines().count(), 0)
        }
        MdPatchMode::InsertAfter => {
            let payload = normalize_payload(req.content.as_deref().unwrap_or(""));
            for line in &lines[..end_idx] {
                updated.push_str(line);
            }
            updated.push_str(&payload);
            for line in &lines[end_idx..] {
                updated.push_str(line);
            }
            (payload.lines().count(), 0)
        }
        MdPatchMode::Delete => {
            for line in &lines[..start_idx] {
                updated.push_str(line);
            }
            for line in &lines[end_idx..] {
                updated.push_str(line);
            }
            (0, end_idx - start_idx)
        }
    };

    let after = md_get_outline(&updated);
    let before_map: HashMap<&str, &str> = before
        .sections
        .iter()
        .map(|s| (s.section_id.as_str(), s.section_sha.as_str()))
        .collect();
    let outline_delta: Vec<SectionInfo> = after
        .sections
        .into_iter()
        .filter(|s| before_map.get(s.section_id.as_str()) != Some(&s.section_sha.as_str()))
        .collect();

    Ok(MdPatchResult {
        updated_content: updated,
        outline_delta,
        added_lines,
        removed_lines,
    })
}
