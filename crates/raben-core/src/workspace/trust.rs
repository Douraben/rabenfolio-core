//! Machine-local workspace trust store (`trusted_workspaces.json`, mode `0600` on Unix)
//! enforcing Contract 01 §1.2 and §1.3.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RabenError};
use crate::schema::serialize_deterministic_json;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustEntry {
    pub canonical_path: String,
    #[serde(default)]
    pub allow_auto: bool,
    #[serde(default)]
    pub allowed_mounts: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct TrustFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    workspaces: BTreeMap<String, TrustEntry>,
}

fn default_version() -> u32 {
    1
}

/// Manages local authorization for `auto` write policy and external `[mounts]`.
#[derive(Debug, Clone)]
pub struct TrustStore {
    file_path: PathBuf,
    data: TrustFile,
}

impl TrustStore {
    /// Resolve the default machine-local trust store path for the current OS.
    pub fn default_path() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var_os("APPDATA").map(|v| {
                PathBuf::from(v)
                    .join("RabenFolio")
                    .join("trusted_workspaces.json")
            })
        }
        #[cfg(not(windows))]
        {
            std::env::var_os("HOME").map(|v| {
                PathBuf::from(v)
                    .join(".config")
                    .join("raben")
                    .join("trusted_workspaces.json")
            })
        }
    }

    pub fn load_default() -> Self {
        match Self::default_path() {
            Some(path) => Self::load(&path).unwrap_or_else(|_| Self::empty(path)),
            None => Self::empty(PathBuf::from("trusted_workspaces.json")),
        }
    }

    pub fn empty(file_path: PathBuf) -> Self {
        Self {
            file_path,
            data: TrustFile {
                version: 1,
                workspaces: BTreeMap::new(),
            },
        }
    }

    pub fn load(file_path: &Path) -> Result<Self, RabenError> {
        if !file_path.exists() {
            return Ok(Self::empty(file_path.to_path_buf()));
        }
        let raw = std::fs::read_to_string(file_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read trust store {}: {e}", file_path.display()),
            )
        })?;
        let data: TrustFile = serde_json::from_str(&raw).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_TOO_LARGE,
                format!("invalid trust store {}: {e}", file_path.display()),
            )
        })?;
        Ok(Self {
            file_path: file_path.to_path_buf(),
            data,
        })
    }

    pub fn save(&self) -> Result<(), RabenError> {
        if let Some(parent) = self.file_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to create trust store dir: {e}"),
                )
            })?;
        }
        let json = serialize_deterministic_json(&self.data)?;
        std::fs::write(&self.file_path, json).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write trust store: {e}"),
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            let _ = std::fs::set_permissions(&self.file_path, perms);
        }
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.file_path
    }

    pub fn add(
        &mut self,
        workspace_root: &Path,
        allow_auto: bool,
    ) -> Result<TrustEntry, RabenError> {
        let canonical = canonical_key(workspace_root)?;
        let entry = self
            .data
            .workspaces
            .entry(canonical.clone())
            .or_insert_with(|| TrustEntry {
                canonical_path: canonical.clone(),
                allow_auto,
                allowed_mounts: BTreeMap::new(),
            });
        entry.allow_auto = allow_auto;
        let cloned = entry.clone();
        self.save()?;
        Ok(cloned)
    }

    pub fn allow_mount(
        &mut self,
        workspace_root: &Path,
        alias: &str,
        mount_abs_path: &Path,
    ) -> Result<(), RabenError> {
        let ws_key = canonical_key(workspace_root)?;
        let mount_key = canonical_key(mount_abs_path)?;
        let entry = self
            .data
            .workspaces
            .entry(ws_key.clone())
            .or_insert_with(|| TrustEntry {
                canonical_path: ws_key,
                allow_auto: false,
                allowed_mounts: BTreeMap::new(),
            });
        entry.allowed_mounts.insert(alias.to_string(), mount_key);
        self.save()
    }

    pub fn remove(&mut self, workspace_root: &Path) -> Result<bool, RabenError> {
        let key = canonical_key(workspace_root)?;
        let removed = self.data.workspaces.remove(&key).is_some();
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn list(&self) -> Vec<&TrustEntry> {
        self.data.workspaces.values().collect()
    }

    pub fn is_trusted(&self, canonical_workspace_root: &Path) -> bool {
        let key = canonical_workspace_root.to_string_lossy();
        self.data
            .workspaces
            .get(key.as_ref())
            .is_some_and(|e| e.allow_auto)
    }

    pub fn is_mount_allowed(
        &self,
        canonical_workspace_root: &Path,
        alias: &str,
        canonical_mount_target: &Path,
    ) -> bool {
        let ws_key = canonical_workspace_root.to_string_lossy();
        let target_key = canonical_mount_target.to_string_lossy();
        self.data
            .workspaces
            .get(ws_key.as_ref())
            .and_then(|e| e.allowed_mounts.get(alias))
            .is_some_and(|allowed| allowed == target_key.as_ref())
    }
}

fn canonical_key(path: &Path) -> Result<String, RabenError> {
    let canonical = std::fs::canonicalize(path).map_err(|e| {
        RabenError::new(
            ErrorCode::ERR_FILE_NOT_FOUND,
            format!("cannot canonicalize {}: {e}", path.display()),
        )
    })?;
    Ok(canonical.to_string_lossy().to_string())
}
