//! Read-only named reference mounts (`[mounts]`) and MCP `roots/list` sensitive
//! directory guardrails (Contract 01 §1.3, ADR-0010).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::{ErrorCode, RabenError, Warning, WarningCode};
use crate::workspace::sandbox::canonicalize_within_root;
use crate::workspace::trust::TrustStore;

/// Check whether `path` is a sensitive OS or credential directory forbidden for MCP `roots/list`.
pub fn is_sensitive_root_path(path: &Path) -> bool {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());

    // Refuse filesystem root (`/` or drive root).
    if canonical.parent().is_none() {
        return true;
    }

    let home_dirs = [
        std::env::var_os("HOME").map(PathBuf::from),
        std::env::var_os("USERPROFILE").map(PathBuf::from),
    ];

    for home in home_dirs.into_iter().flatten() {
        let canon_home = std::fs::canonicalize(&home).unwrap_or(home);
        // Refuse bare $HOME / %USERPROFILE%.
        if canonical == canon_home {
            return true;
        }
        // Refuse sensitive credential and Raben config directories and their descendants.
        let blocked = [
            canon_home.join(".ssh"),
            canon_home.join(".aws"),
            canon_home.join(".gnupg"),
            canon_home.join(".config").join("raben"),
        ];
        for b in blocked {
            let canon_b = std::fs::canonicalize(&b).unwrap_or(b);
            if canonical == canon_b || canonical.starts_with(&canon_b) {
                return true;
            }
        }
    }

    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        let raben_dir = appdata.join("RabenFolio");
        let canon_r = std::fs::canonicalize(&raben_dir).unwrap_or(raben_dir);
        if canonical == canon_r || canonical.starts_with(&canon_r) {
            return true;
        }
    }

    false
}

/// Active read-only mount table for a workspace session.
#[derive(Debug, Clone, Default)]
pub struct MountTable {
    mounts: BTreeMap<String, PathBuf>,
}

impl MountTable {
    pub fn build(
        canonical_ws_root: &Path,
        configured_mounts: &BTreeMap<String, String>,
        trust: &TrustStore,
        mcp_roots: &[PathBuf],
    ) -> (Self, Vec<Warning>) {
        let mut mounts = BTreeMap::new();
        let mut warnings = Vec::new();

        for (alias, raw_target) in configured_mounts {
            let candidate = Path::new(raw_target);
            let joined = if candidate.is_absolute() {
                candidate.to_path_buf()
            } else {
                canonical_ws_root.join(candidate)
            };
            let Ok(canonical_target) = std::fs::canonicalize(&joined) else {
                warnings.push(
                    Warning::new(
                        WarningCode::W_UNTRUSTED_MOUNT_IGNORED,
                        format!("mount @{alias} target does not exist and was ignored"),
                    )
                    .with_detail("alias", alias.clone()),
                );
                continue;
            };

            let inside_workspace = canonical_target.starts_with(canonical_ws_root);
            if !inside_workspace
                && !trust.is_mount_allowed(canonical_ws_root, alias, &canonical_target)
            {
                warnings.push(
                    Warning::new(
                        WarningCode::W_UNTRUSTED_MOUNT_IGNORED,
                        format!(
                            "external mount @{alias} is not authorized in trusted_workspaces.json and was ignored"
                        ),
                    )
                    .with_detail("alias", alias.clone())
                    .with_detail("target", canonical_target.to_string_lossy().to_string()),
                );
                continue;
            }
            mounts.insert(alias.clone(), canonical_target);
        }

        // Register safe MCP roots/list entries as @root_<n>/ read-only aliases.
        for (idx, root_path) in mcp_roots.iter().enumerate() {
            if is_sensitive_root_path(root_path) {
                warnings.push(
                    Warning::new(
                        WarningCode::W_UNTRUSTED_MOUNT_IGNORED,
                        format!(
                            "MCP root {} blocked by sensitive directory policy",
                            root_path.display()
                        ),
                    )
                    .with_detail("path", root_path.to_string_lossy().to_string()),
                );
                continue;
            }
            if let Ok(canon) = std::fs::canonicalize(root_path)
                && canon != canonical_ws_root
            {
                mounts.insert(format!("root_{idx}"), canon);
            }
        }

        (Self { mounts }, warnings)
    }

    pub fn aliases(&self) -> Vec<&str> {
        self.mounts.keys().map(String::as_str).collect()
    }

    pub fn get(&self, alias: &str) -> Option<&Path> {
        self.mounts.get(alias).map(PathBuf::as_path)
    }

    /// Resolve `@<alias>/<rel_path>` for read-only access inside the mounted root.
    pub fn resolve_read(&self, virtual_path: &str) -> Result<(String, PathBuf), RabenError> {
        let stripped = virtual_path.strip_prefix('@').ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("not a mount path: {virtual_path}"),
            )
        })?;
        let (alias, rel) = stripped.split_once('/').ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("mount path missing relative segment: {virtual_path}"),
            )
        })?;
        let root = self.mounts.get(alias).ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("mount alias @{alias} is not registered or not trusted"),
            )
            .with_detail("alias", alias)
        })?;
        let resolved = canonicalize_within_root(root, rel)?;
        Ok((alias.to_string(), resolved))
    }
}
