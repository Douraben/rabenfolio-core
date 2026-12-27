//! Workspace session, trust enforcement, path sandboxing, and read-only mount resolution.

pub mod config;
pub mod mounts;
pub mod sandbox;
pub mod search;
pub mod trust;

use std::path::{Path, PathBuf};

use crate::error::{ErrorCode, RabenError, Warning, WarningCode};
use crate::schema::SchemaStatus;
use config::{DEFAULT_WORKSPACE_TOML, RABEN_GITIGNORE_CONTENT, WorkspaceConfig, WritePolicy};
use mounts::MountTable;
use sandbox::{canonicalize_within_root, is_protected_control_path, normalize_rel_components};
use trust::TrustStore;

/// Caller context when opening a workspace (MCP enforces Workspace Trust strictly).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    Cli,
    Mcp { cli_write_mode: Option<WritePolicy> },
}

/// Resolved read target pointing either to the workspace or a read-only mount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedPath {
    Workspace { path: PathBuf },
    ReadOnlyMount { alias: String, path: PathBuf },
}

impl ResolvedPath {
    pub fn as_path(&self) -> &Path {
        match self {
            Self::Workspace { path } | Self::ReadOnlyMount { path, .. } => path.as_path(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
    config: WorkspaceConfig,
    schema_status: SchemaStatus,
    effective_policy: WritePolicy,
    mounts: MountTable,
}

impl Workspace {
    /// Idempotently initialize `.raben/workspace.toml` and `.raben/.gitignore`.
    pub fn init(root: &Path) -> Result<PathBuf, RabenError> {
        let canonical = std::fs::canonicalize(root).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("workspace root not found {}: {e}", root.display()),
            )
        })?;
        let raben_dir = canonical.join(".raben");
        std::fs::create_dir_all(&raben_dir).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to create .raben/: {e}"),
            )
        })?;
        let gitignore = raben_dir.join(".gitignore");
        if !gitignore.exists() {
            std::fs::write(&gitignore, RABEN_GITIGNORE_CONTENT).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to write .raben/.gitignore: {e}"),
                )
            })?;
        }
        let config_path = raben_dir.join("workspace.toml");
        if !config_path.exists() {
            std::fs::write(&config_path, DEFAULT_WORKSPACE_TOML).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to write .raben/workspace.toml: {e}"),
                )
            })?;
        }
        Ok(canonical)
    }

    pub fn open(root: &Path, mode: OpenMode) -> Result<(Self, Vec<Warning>), RabenError> {
        let trust = TrustStore::load_default();
        Self::open_with_trust_store(root, mode, &trust, &[])
    }

    pub fn open_with_trust_store(
        root: &Path,
        mode: OpenMode,
        trust: &TrustStore,
        mcp_roots: &[PathBuf],
    ) -> Result<(Self, Vec<Warning>), RabenError> {
        let canonical_root = std::fs::canonicalize(root).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("workspace root not found {}: {e}", root.display()),
            )
        })?;

        let config_path = canonical_root.join(".raben").join("workspace.toml");
        let (config, schema_status) = if config_path.exists() {
            WorkspaceConfig::load(&config_path)?
        } else {
            (WorkspaceConfig::default(), SchemaStatus::Current)
        };

        let mut warnings = Vec::new();
        let mut effective_policy = config.write_policy;

        if schema_status.is_read_only() {
            effective_policy = WritePolicy::Readonly;
        } else if let OpenMode::Mcp { cli_write_mode } = mode {
            if let Some(cli_policy) = cli_write_mode {
                effective_policy = cli_policy;
            }
            if effective_policy == WritePolicy::Auto && !trust.is_trusted(&canonical_root) {
                effective_policy = WritePolicy::Review;
                warnings.push(
                    Warning::new(
                        WarningCode::W_UNTRUSTED_AUTO_POLICY_DOWNGRADED,
                        "write_policy=auto downgraded to review because workspace is not in trusted_workspaces.json",
                    )
                    .with_detail("workspace", canonical_root.to_string_lossy().to_string()),
                );
            }
        }

        let (mounts, mount_warnings) =
            MountTable::build(&canonical_root, &config.mounts, trust, mcp_roots);
        warnings.extend(mount_warnings);

        Ok((
            Self {
                root: canonical_root,
                config,
                schema_status,
                effective_policy,
                mounts,
            },
            warnings,
        ))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config(&self) -> &WorkspaceConfig {
        &self.config
    }

    pub fn schema_status(&self) -> SchemaStatus {
        self.schema_status
    }

    pub fn effective_write_policy(&self) -> WritePolicy {
        self.effective_policy
    }

    pub fn mounts(&self) -> &MountTable {
        &self.mounts
    }

    /// Resolve a workspace path or authorized `@<alias>/...` path for reading.
    pub fn resolve_read(&self, virtual_path: &str) -> Result<ResolvedPath, RabenError> {
        if virtual_path.starts_with('@') {
            let (alias, path) = self.mounts.resolve_read(virtual_path)?;
            return Ok(ResolvedPath::ReadOnlyMount { alias, path });
        }
        let path = canonicalize_within_root(&self.root, virtual_path)?;
        Ok(ResolvedPath::Workspace { path })
    }

    /// Resolve a workspace path for external write/delete tools.
    ///
    /// Unconditionally blocks read-only mode, `@mount` targets, protected control
    /// paths, `..` traversal, and escaping symlinks.
    pub fn resolve_write(&self, rel_path: &str) -> Result<PathBuf, RabenError> {
        if self.effective_policy == WritePolicy::Readonly {
            return Err(RabenError::new(
                ErrorCode::ERR_WRITE_MODE_READONLY,
                "workspace is opened in readonly mode",
            )
            .with_detail("path", rel_path));
        }
        if rel_path.starts_with('@') {
            return Err(RabenError::new(
                ErrorCode::ERR_WRITE_MODE_READONLY,
                "read-only reference mounts cannot be modified",
            )
            .with_detail("path", rel_path));
        }
        let parts = normalize_rel_components(rel_path)?;
        let part_refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        if is_protected_control_path(&part_refs) {
            return Err(RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("write to protected control path is forbidden: {rel_path}"),
            )
            .with_detail("path", rel_path)
            .with_detail("reason", "protected_control_path"));
        }
        let resolved = canonicalize_within_root(&self.root, rel_path)?;
        // Re-check the canonicalized relative path so in-workspace symlinks pointing
        // to `.git/**`, `.raben/**`, or IDE configs cannot bypass the denylist.
        if let Ok(canon_rel) = resolved.strip_prefix(&self.root) {
            let canon_parts: Vec<String> = canon_rel
                .components()
                .filter_map(|c| c.as_os_str().to_str().map(ToString::to_string))
                .collect();
            let canon_refs: Vec<&str> = canon_parts.iter().map(String::as_str).collect();
            if is_protected_control_path(&canon_refs) {
                return Err(RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("write to protected control path via symlink is forbidden: {rel_path}"),
                )
                .with_detail("path", rel_path)
                .with_detail("reason", "protected_control_path"));
            }
        }
        Ok(resolved)
    }
}
