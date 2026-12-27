//! Workspace path sandboxing and unconditional protected control-path denylist
//! (Contract 01 §1.2, ADR-0010).

use std::path::{Component, Path, PathBuf};

use crate::error::{ErrorCode, RabenError};

/// Control files and directories inside a workspace that external write/delete tools
/// may never touch directly, blocking `.git/hooks` / IDE config RCE via prompt injection.
const PROTECTED_CONTROL_NAMES: &[&str] = &[
    ".git",
    ".raben",
    ".mcp.json",
    ".gitattributes",
    ".gitignore",
    ".cursor",
    ".claude",
    ".vscode",
    ".github",
];

/// Return `true` if a relative path's leading component matches any protected control path.
pub fn is_protected_control_path(rel_components: &[&str]) -> bool {
    let Some(first) = rel_components.first() else {
        return false;
    };
    let lower = first.to_ascii_lowercase();
    PROTECTED_CONTROL_NAMES.contains(&lower.as_str())
}

/// Normalize a user-supplied relative path into safe forward-slash string components.
///
/// Rejects absolute paths, drive prefixes, and any `..` traversal component.
pub fn normalize_rel_components(rel_path: &str) -> Result<Vec<String>, RabenError> {
    if rel_path.is_empty() || rel_path.contains('\0') {
        return Err(
            RabenError::new(ErrorCode::ERR_PATH_ESCAPE, "empty or invalid relative path")
                .with_detail("path", rel_path),
        );
    }

    let unified = rel_path.replace('\\', "/");
    if unified.starts_with('/') {
        return Err(
            RabenError::new(ErrorCode::ERR_PATH_ESCAPE, "absolute path is not allowed")
                .with_detail("path", rel_path),
        );
    }

    let path = Path::new(&unified);
    let mut parts = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => {
                let s = seg.to_str().ok_or_else(|| {
                    RabenError::new(ErrorCode::ERR_PATH_ESCAPE, "non-UTF-8 path component")
                })?;
                if s.is_empty() {
                    continue;
                }
                parts.push(s.to_string());
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("path escapes workspace root: {rel_path}"),
                )
                .with_detail("path", rel_path));
            }
        }
    }

    if parts.is_empty() {
        return Err(RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            "path resolves to root directory",
        )
        .with_detail("path", rel_path));
    }
    Ok(parts)
}

/// Resolve `rel_path` strictly inside canonical `root`, catching symlinks that escape
/// even when the target leaf file does not exist yet.
pub fn canonicalize_within_root(root: &Path, rel_path: &str) -> Result<PathBuf, RabenError> {
    let canonical_root = std::fs::canonicalize(root).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("cannot canonicalize root {}: {e}", root.display()),
        )
    })?;
    let parts = normalize_rel_components(rel_path)?;

    let mut candidate = canonical_root.clone();
    for part in &parts {
        candidate.push(part);
    }

    // Walk upward until we hit an existing prefix so symlinks at any ancestor are verified.
    let mut existing = candidate.as_path();
    let mut missing_tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        // Also catch broken symlinks via symlink_metadata so they cannot slip past exists().
        if let Ok(meta) = std::fs::symlink_metadata(existing)
            && meta.file_type().is_symlink()
        {
            return Err(RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("symlink target escapes or is invalid: {rel_path}"),
            )
            .with_detail("path", rel_path));
        }
        let Some(name) = existing.file_name() else {
            break;
        };
        missing_tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }

    let resolved_existing = std::fs::canonicalize(existing).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("failed to resolve path {rel_path}: {e}"),
        )
        .with_detail("path", rel_path)
    })?;

    if !resolved_existing.starts_with(&canonical_root) {
        return Err(RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("path resolves outside root via symlink: {rel_path}"),
        )
        .with_detail("path", rel_path));
    }

    let mut final_path = resolved_existing;
    for seg in missing_tail.into_iter().rev() {
        final_path.push(seg);
    }
    if !final_path.starts_with(&canonical_root) {
        return Err(RabenError::new(
            ErrorCode::ERR_PATH_ESCAPE,
            format!("resolved path escapes root: {rel_path}"),
        )
        .with_detail("path", rel_path));
    }

    Ok(final_path)
}
