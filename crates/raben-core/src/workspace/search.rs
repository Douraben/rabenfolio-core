//! Bounded workspace file listing and content search including authorized
//! read-only `@<mount>/` aliases (Contract 02 §2.1).

use std::path::Path;

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::error::RabenError;
use crate::workspace::Workspace;

pub const MAX_LIST_ENTRIES: usize = 500;
pub const MAX_SEARCH_HITS: usize = 50;
pub const MAX_SEARCH_BYTES: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub is_mount: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListFilesResult {
    pub entries: Vec<FileEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub path: String,
    pub line: usize,
    pub snippet: String,
    pub is_header: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    pub truncated: bool,
}

fn should_skip_dir(name: &str) -> bool {
    matches!(name, ".git" | ".raben" | "node_modules" | "target")
}

fn matches_ext(path: &Path, extensions: Option<&[&str]>) -> bool {
    let Some(exts) = extensions else {
        return true;
    };
    if exts.is_empty() {
        return true;
    }
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    exts.iter()
        .any(|wanted| wanted.trim_start_matches('.').eq_ignore_ascii_case(ext))
}

/// List workspace files and authorized read-only `@mount/` entries (hard cap `500`).
pub fn workspace_list_files(
    ws: &Workspace,
    subpath: Option<&str>,
    extensions: Option<&[&str]>,
    max_entries: usize,
) -> Result<ListFilesResult, RabenError> {
    let cap = max_entries.min(MAX_LIST_ENTRIES);
    let mut entries = Vec::new();
    let mut truncated = false;

    let base = match subpath {
        Some(rel) if !rel.is_empty() => ws.resolve_read(rel)?.as_path().to_path_buf(),
        _ => ws.root().to_path_buf(),
    };

    let walker = WalkDir::new(&base)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                return !should_skip_dir(&e.file_name().to_string_lossy());
            }
            true
        });

    for item in walker.flatten() {
        if !item.file_type().is_file() {
            continue;
        }
        if !matches_ext(item.path(), extensions) {
            continue;
        }
        if entries.len() >= cap {
            truncated = true;
            break;
        }
        let rel = item
            .path()
            .strip_prefix(ws.root())
            .unwrap_or(item.path())
            .to_string_lossy()
            .replace('\\', "/");
        let size = item.metadata().map(|m| m.len()).unwrap_or(0);
        entries.push(FileEntry {
            path: rel,
            size,
            is_mount: false,
        });
    }

    if !truncated && subpath.is_none() {
        for alias in ws.mounts().aliases() {
            let Some(mount_root) = ws.mounts().get(alias) else {
                continue;
            };
            for item in WalkDir::new(mount_root)
                .sort_by_file_name()
                .into_iter()
                .flatten()
            {
                if !item.file_type().is_file() || !matches_ext(item.path(), extensions) {
                    continue;
                }
                if entries.len() >= cap {
                    truncated = true;
                    break;
                }
                let rel = item
                    .path()
                    .strip_prefix(mount_root)
                    .unwrap_or(item.path())
                    .to_string_lossy()
                    .replace('\\', "/");
                let size = item.metadata().map(|m| m.len()).unwrap_or(0);
                entries.push(FileEntry {
                    path: format!("@{alias}/{rel}"),
                    size,
                    is_mount: true,
                });
            }
        }
    }

    Ok(ListFilesResult { entries, truncated })
}

/// Case-insensitive full-text and CSV header search (hard cap `50` hits / `16 KB`).
pub fn workspace_search(
    ws: &Workspace,
    query: &str,
    scope: Option<&str>,
    max_hits: usize,
) -> Result<SearchResult, RabenError> {
    let cap = max_hits.min(MAX_SEARCH_HITS);
    let needle = query.to_lowercase();
    let list = workspace_list_files(
        ws,
        scope,
        Some(&["md", "csv", "tsv", "html", "txt"]),
        MAX_LIST_ENTRIES,
    )?;

    let mut hits = Vec::new();
    let mut bytes_used = 0usize;
    let mut truncated = false;

    for entry in list.entries {
        if hits.len() >= cap {
            truncated = true;
            break;
        }
        let Ok(resolved) = ws.resolve_read(&entry.path) else {
            continue;
        };
        let Ok(content) = std::fs::read_to_string(resolved.as_path()) else {
            continue;
        };
        let is_csv = entry.path.ends_with(".csv") || entry.path.ends_with(".tsv");
        for (idx, line) in content.lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                let snippet: String = line.chars().take(160).collect();
                let hit_bytes = snippet.len() + entry.path.len() + 16;
                if hits.len() >= cap || bytes_used + hit_bytes > MAX_SEARCH_BYTES {
                    truncated = true;
                    break;
                }
                bytes_used += hit_bytes;
                hits.push(SearchHit {
                    path: entry.path.clone(),
                    line: idx + 1,
                    snippet,
                    is_header: is_csv && idx == 0,
                });
            }
        }
        if truncated {
            break;
        }
    }

    Ok(SearchResult { hits, truncated })
}
