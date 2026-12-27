//! Cross-platform `data-raben-cite` digital lineage hashing & workspace checker
//! (Contract 01 §2.5, Contract 03 §1.2).
//!
//! All committed provenance hashes normalize `\r\n -> \n` after UTF-8 decoding so
//! Windows (`autocrlf=true`) and macOS/Linux produce identical `source_sha12` digests.

use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{ErrorCode, RabenError};
use crate::sheet_csv::sniff_and_decode_csv;
use crate::workspace::Workspace;

/// Compute the 12-hex-character SHA-256 prefix of a UTF-8 text source after `\r\n -> \n`.
pub fn compute_lf_sha12_from_text(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let mut hasher = Sha256::new();
    hasher.update(normalized.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex[..12].to_string()
}

/// Compute `source_sha12` from raw disk bytes (sniffing encoding for CSV/text sources).
pub fn compute_lf_source_sha12(bytes: &[u8]) -> String {
    let text = match sniff_and_decode_csv(bytes, "auto") {
        Ok((decoded, _)) => decoded,
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    };
    compute_lf_sha12_from_text(&text)
}

/// Compute short digest of a SQL query or cell coordinate for `data-raben-cite`.
pub fn compute_query_digest(query_or_cell: &str) -> String {
    let collapsed = query_or_cell
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    compute_lf_sha12_from_text(&collapsed)
}

/// Format canonical `data-raben-cite` attribute value:
/// `<rel_source_path>#<query_or_cell_digest>@sha256:<source_sha12>`.
pub fn format_data_raben_cite(rel_source: &str, query_or_cell: &str, source_sha12: &str) -> String {
    let rel_norm = rel_source.replace('\\', "/");
    let digest = compute_query_digest(query_or_cell);
    format!("{rel_norm}#{digest}@sha256:{source_sha12}")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedCitation {
    pub raw: String,
    pub source_path: String,
    pub query_digest: String,
    pub expected_sha12: String,
}

/// Parse `<source>#<digest>@sha256:<sha12>`.
pub fn parse_data_raben_cite(raw: &str) -> Option<ParsedCitation> {
    let (lhs, sha_part) = raw.rsplit_once("@sha256:")?;
    let (source_path, query_digest) = lhs.rsplit_once('#')?;
    if source_path.is_empty()
        || sha_part.len() != 12
        || !sha_part.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    Some(ParsedCitation {
        raw: raw.to_string(),
        source_path: source_path.to_string(),
        query_digest: query_digest.to_string(),
        expected_sha12: sha_part.to_ascii_lowercase(),
    })
}

/// Extract all `data-raben-cite="..."` values from an HTML document.
pub fn extract_html_citations(html: &str) -> Vec<ParsedCitation> {
    let re = Regex::new(r#"data-raben-cite="([^"]+)""#).expect("valid cite regex");
    re.captures_iter(html)
        .filter_map(|cap| parse_data_raben_cite(&cap[1]))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckIssue {
    pub kind: String,
    pub file: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_sha12: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_sha12: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceCheckReport {
    pub citations_checked: usize,
    pub links_checked: usize,
    pub formula_files_checked: usize,
    pub issues: Vec<CheckIssue>,
}

impl WorkspaceCheckReport {
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }
}

/// Verify all `data-raben-cite` lineage hashes, local Markdown links, and formula cycles
/// across a workspace (`raben check [--strict] [--json]`).
pub fn check_workspace(ws: &Workspace) -> Result<WorkspaceCheckReport, RabenError> {
    let mut report = WorkspaceCheckReport::default();
    let cite_re = Regex::new(r#"data-raben-cite="([^"]+)""#).expect("valid cite regex");
    let link_re = Regex::new(r#"\]\(([^)#]+)(?:#[^)]*)?\)"#).expect("valid link regex");

    let entries = crate::workspace::search::workspace_list_files(ws, None, None, 500)?;
    for entry in entries.entries {
        if entry.is_mount {
            continue;
        }
        let abs = ws.root().join(&entry.path);
        if entry.path.ends_with(".html")
            && let Ok(html) = std::fs::read_to_string(&abs)
        {
            for cap in cite_re.captures_iter(&html) {
                let raw = &cap[1];
                let Some(parsed) = parse_data_raben_cite(raw) else {
                    report.issues.push(CheckIssue {
                        kind: "malformed_citation".to_string(),
                        file: entry.path.clone(),
                        message: format!("malformed data-raben-cite attribute: {raw}"),
                        source: None,
                        expected_sha12: None,
                        actual_sha12: None,
                    });
                    continue;
                };
                report.citations_checked += 1;
                match ws.resolve_read(&parsed.source_path) {
                    Ok(src_res) => {
                        let bytes = std::fs::read(src_res.as_path()).map_err(|e| {
                            RabenError::new(
                                ErrorCode::ERR_FILE_NOT_FOUND,
                                format!("failed to read {}: {e}", parsed.source_path),
                            )
                        })?;
                        let actual = compute_lf_source_sha12(&bytes);
                        if actual != parsed.expected_sha12 {
                            report.issues.push(CheckIssue {
                                kind: "citation_stale".to_string(),
                                file: entry.path.clone(),
                                message: format!(
                                    "data-raben-cite stale for {}: expected {}, actual {}",
                                    parsed.source_path, parsed.expected_sha12, actual
                                ),
                                source: Some(parsed.source_path),
                                expected_sha12: Some(parsed.expected_sha12),
                                actual_sha12: Some(actual),
                            });
                        }
                    }
                    Err(_) => {
                        report.issues.push(CheckIssue {
                            kind: "citation_missing_source".to_string(),
                            file: entry.path.clone(),
                            message: format!(
                                "data-raben-cite references missing source: {}",
                                parsed.source_path
                            ),
                            source: Some(parsed.source_path),
                            expected_sha12: Some(parsed.expected_sha12),
                            actual_sha12: None,
                        });
                    }
                }
            }
        } else if entry.path.ends_with(".md")
            && let Ok(md) = std::fs::read_to_string(&abs)
        {
            let base_dir = Path::new(&entry.path).parent().unwrap_or(Path::new(""));
            for cap in link_re.captures_iter(&md) {
                let target = cap[1].trim();
                if target.is_empty()
                    || target.starts_with("http://")
                    || target.starts_with("https://")
                    || target.starts_with("mailto:")
                    || target.starts_with("data:")
                    || target.starts_with('#')
                {
                    continue;
                }
                report.links_checked += 1;
                let has_parent_escape = Path::new(target).components().any(|c| {
                    matches!(
                        c,
                        std::path::Component::RootDir | std::path::Component::Prefix(_)
                    )
                });
                let resolved_path = base_dir.join(target);
                let inside_ws = !has_parent_escape
                    && std::fs::canonicalize(ws.root())
                        .ok()
                        .zip(std::fs::canonicalize(ws.root().join(&resolved_path)).ok())
                        .is_some_and(|(root, target_c)| target_c.starts_with(root));
                if !inside_ws {
                    report.issues.push(CheckIssue {
                        kind: "broken_link".to_string(),
                        file: entry.path.clone(),
                        message: format!("broken or escaping relative link: {target}"),
                        source: Some(target.to_string()),
                        expected_sha12: None,
                        actual_sha12: None,
                    });
                }
            }
        }
    }

    // Validate workspace cross-CSV formula dependency graph has no cycles.
    if let Ok(graph) = crate::formula::cascade::fs_index::rebuild_formula_deps(ws.root()) {
        for down in graph.deps.keys() {
            report.formula_files_checked += 1;
            if let Err(err) = graph.cascade_order_from(down) {
                report.issues.push(CheckIssue {
                    kind: "formula_cycle".to_string(),
                    file: down.clone(),
                    message: err.message,
                    source: None,
                    expected_sha12: None,
                    actual_sha12: None,
                });
            }
        }
    }

    Ok(report)
}
