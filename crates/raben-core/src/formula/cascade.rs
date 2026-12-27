//! Row-key anchor relocation, cross-CSV formula dependency DAG (`formula-deps.json`),
//! topological cascade recalculation, cycle detection (`ERR_FORMULA_CYCLE`), and
//! `TODAY()`/`NOW()` volatile freeze semantics (Contract 01 §2.5, §6.3, §6.6, §6.7; ADR-0005).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RabenError};
use crate::formula::ast::extract_sheet_dependencies;
use crate::formula::eval_scalar::{
    CellVal, EvalClock, EvalContext, SheetGrid, eval_scalar_formula_with_context,
};

/// Declarative anchor persisted alongside a formula when `row_key` is declared (Contract 01 §6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellFormulaAnchor {
    pub row_key_value: String,
    pub column: String,
    pub formula: String,
    pub original_row_1based: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorRelocation {
    pub anchor: CellFormulaAnchor,
    pub new_row_1based: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnchorDriftReason {
    MissingKey,
    DuplicateKey { count: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorDrift {
    pub anchor: CellFormulaAnchor,
    pub reason: AnchorDriftReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriftReport {
    pub relocated: Vec<AnchorRelocation>,
    pub drifts: Vec<AnchorDrift>,
}

/// Relocate row-anchored cell formulas against new disk `row_key` values.
/// Unique hits relocate silently; missing or duplicate keys emit drift items (Contract 01 §6.3).
pub fn relocate_anchors(anchors: &[CellFormulaAnchor], new_row_keys: &[String]) -> DriftReport {
    let mut index: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (idx, key) in new_row_keys.iter().enumerate() {
        index.entry(key.as_str()).or_default().push(idx + 1);
    }

    let mut report = DriftReport::default();
    for anchor in anchors {
        match index.get(anchor.row_key_value.as_str()) {
            Some(hits) if hits.len() == 1 => {
                report.relocated.push(AnchorRelocation {
                    anchor: anchor.clone(),
                    new_row_1based: hits[0],
                });
            }
            Some(hits) => {
                report.drifts.push(AnchorDrift {
                    anchor: anchor.clone(),
                    reason: AnchorDriftReason::DuplicateKey { count: hits.len() },
                });
            }
            None => {
                report.drifts.push(AnchorDrift {
                    anchor: anchor.clone(),
                    reason: AnchorDriftReason::MissingKey,
                });
            }
        }
    }
    report
}

/// Workspace-level reverse dependency index persisted at `.raben/cache/state/formula-deps.json`.
/// Maps `downstream_csv -> [upstream_csv, ...]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyGraph {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub deps: BTreeMap<String, Vec<String>>,
}

fn default_version() -> u32 {
    1
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self {
            version: 1,
            deps: BTreeMap::new(),
        }
    }

    pub fn add_dependency(&mut self, downstream: impl Into<String>, upstream: impl Into<String>) {
        let down = downstream.into();
        let up = upstream.into();
        let list = self.deps.entry(down).or_default();
        if !list.contains(&up) {
            list.push(up);
            list.sort();
        }
    }

    /// Extract and register all cross-sheet dependencies found in a sheet's `cell_formulas`.
    pub fn register_sheet_formulas(
        &mut self,
        downstream: &str,
        cell_formulas: &BTreeMap<String, String>,
    ) {
        let mut ups = BTreeSet::new();
        for f in cell_formulas.values() {
            for dep in extract_sheet_dependencies(f) {
                ups.insert(dep);
            }
        }
        if !ups.is_empty() {
            self.deps
                .insert(downstream.to_string(), ups.into_iter().collect());
        } else {
            self.deps.remove(downstream);
        }
    }

    /// Direct and transitive downstream dependents of `root_upstream` in topological order.
    /// Returns `ERR_FORMULA_CYCLE` if a cross-CSV cycle is reachable from `root_upstream`.
    pub fn cascade_order_from(&self, root_upstream: &str) -> Result<Vec<String>, RabenError> {
        let mut forward: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (down, ups) in &self.deps {
            for up in ups {
                forward.entry(up.clone()).or_default().push(down.clone());
            }
        }

        let mut reachable = BTreeSet::new();
        let mut q = VecDeque::new();
        q.push_back(root_upstream.to_string());
        reachable.insert(root_upstream.to_string());
        while let Some(u) = q.pop_front() {
            if let Some(nexts) = forward.get(&u) {
                for v in nexts {
                    if reachable.insert(v.clone()) {
                        q.push_back(v.clone());
                    }
                }
            }
        }

        let mut indegree: BTreeMap<String, usize> =
            reachable.iter().map(|n| (n.clone(), 0usize)).collect();
        for n in &reachable {
            if let Some(nexts) = forward.get(n) {
                for v in nexts {
                    if reachable.contains(v) {
                        *indegree.entry(v.clone()).or_insert(0) += 1;
                    }
                }
            }
        }

        let mut ready: VecDeque<String> = indegree
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(k, _)| k.clone())
            .collect();
        let mut order = Vec::with_capacity(reachable.len());
        while let Some(u) = ready.pop_front() {
            order.push(u.clone());
            if let Some(nexts) = forward.get(&u) {
                for v in nexts {
                    if let Some(d) = indegree.get_mut(v) {
                        *d -= 1;
                        if *d == 0 {
                            ready.push_back(v.clone());
                        }
                    }
                }
            }
        }

        if order.len() != reachable.len() {
            let cycle_nodes: Vec<String> = indegree
                .into_iter()
                .filter(|(_, d)| *d > 0)
                .map(|(k, _)| k)
                .collect();
            return Err(RabenError::new(
                ErrorCode::ERR_FORMULA_CYCLE,
                format!("cross-CSV formula cycle detected involving {cycle_nodes:?}"),
            )
            .with_detail("nodes", serde_json::json!(cycle_nodes)));
        }

        order.retain(|n| n != root_upstream);
        Ok(order)
    }
}

/// Multi-sheet workbook cascade runner coupling `DependencyGraph` with real formula evaluation.
#[derive(Debug, Clone, Default)]
pub struct WorkbookCascade {
    pub sheets: BTreeMap<String, SheetGrid>,
    pub graph: DependencyGraph,
}

impl WorkbookCascade {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_sheet(&mut self, name: impl Into<String>, grid: SheetGrid) {
        let name_str = name.into();
        self.graph
            .register_sheet_formulas(&name_str, &grid.cell_formulas);
        self.sheets.insert(name_str, grid);
    }

    /// Re-evaluate `root_upstream` and propagate downstream in topological order.
    pub fn recalc_from(
        &mut self,
        root_upstream: &str,
        ctx: &EvalContext,
    ) -> Result<Vec<String>, RabenError> {
        let order = self.graph.cascade_order_from(root_upstream)?;

        if let Some(mut root_grid) = self.sheets.remove(root_upstream) {
            root_grid.recalc_all(ctx)?;
            self.sheets.insert(root_upstream.to_string(), root_grid);
        }

        for down_name in &order {
            let upstream_names = self.graph.deps.get(down_name).cloned().unwrap_or_default();
            let mut down_grid = self.sheets.remove(down_name).unwrap_or_default();
            for up_name in upstream_names {
                if let Some(up_grid) = self.sheets.get(&up_name) {
                    down_grid.attach_sheet(up_name, up_grid.clone());
                }
            }
            down_grid.recalc_all(ctx)?;
            self.sheets.insert(down_name.clone(), down_grid);
        }

        Ok(order)
    }
}

/// Evaluate a volatile cell formula (`TODAY()` / `NOW()`) under freeze semantics (Contract 01 §6.7).
pub fn eval_volatile_cell(
    formula: &str,
    persisted_disk_value: CellVal,
    clock: &EvalClock,
) -> Result<CellVal, RabenError> {
    let ctx = EvalContext {
        clock: clock.clone(),
        frozen_cell_value: Some(persisted_disk_value),
    };
    let empty_ext = BTreeMap::new();
    let empty_formulas = BTreeMap::new();
    eval_scalar_formula_with_context(formula, &[], &empty_formulas, &empty_ext, &ctx)
}

#[cfg(feature = "full")]
pub mod fs_index {
    use std::path::{Path, PathBuf};

    use walkdir::WalkDir;

    use super::DependencyGraph;
    use crate::error::{ErrorCode, RabenError};
    use crate::schema::serialize_deterministic_json;
    use crate::sheet_csv::SheetSidecar;

    pub fn formula_deps_path(ws_root: &Path) -> PathBuf {
        ws_root
            .join(".raben")
            .join("cache")
            .join("state")
            .join("formula-deps.json")
    }

    /// Validate that a relative sheet path contains no `..` / root / prefix components
    /// and resolves strictly inside `canonical(ws_root)`.
    fn validate_ws_rel_path(ws_root: &Path, rel: &str) -> Result<PathBuf, RabenError> {
        let normalized = rel.replace('\\', "/");
        if normalized.is_empty() || normalized.starts_with('/') {
            return Err(RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("cross-sheet reference escapes workspace: {rel}"),
            ));
        }
        for comp in Path::new(&normalized).components() {
            if matches!(
                comp,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            ) {
                return Err(RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("cross-sheet reference escapes workspace: {rel}"),
                ));
            }
        }
        let canon_root = std::fs::canonicalize(ws_root).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("invalid workspace root: {e}"),
            )
        })?;
        let candidate = canon_root.join(&normalized);
        if candidate.exists() || std::fs::symlink_metadata(&candidate).is_ok() {
            let canon = std::fs::canonicalize(&candidate).map_err(|_| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("dangling or escaping symlink in sheet ref: {rel}"),
                )
            })?;
            if !canon.starts_with(&canon_root) {
                return Err(RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("cross-sheet reference escapes workspace: {rel}"),
                ));
            }
            return Ok(canon);
        }
        Ok(candidate)
    }

    /// Resolve a sheet qualifier (like `'Summary.csv'` or `'data/Summary.csv'`) relative to
    /// the referring sheet's directory inside the workspace. Rejects traversal qualifiers.
    pub fn resolve_sheet_ref_rel(downstream_rel: &str, qualifier: &str) -> String {
        let q = qualifier.replace('\\', "/");
        if q.contains('/') {
            return q;
        }
        if let Some((parent, _)) = downstream_rel.rsplit_once('/') {
            format!("{parent}/{q}")
        } else {
            q
        }
    }

    /// Scan `.raben/meta/sheets/**/*.meta.json` and rebuild the workspace `formula-deps.json` index.
    pub fn rebuild_formula_deps(ws_root: &Path) -> Result<DependencyGraph, RabenError> {
        let meta_root = ws_root.join(".raben").join("meta").join("sheets");
        let mut graph = DependencyGraph::new();
        if meta_root.exists() {
            for entry in WalkDir::new(&meta_root).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path();
                let Ok(rel_meta) = path.strip_prefix(&meta_root) else {
                    continue;
                };
                let rel_str = rel_meta.to_string_lossy().replace('\\', "/");
                let Some(csv_rel) = rel_str.strip_suffix(".meta.json") else {
                    continue;
                };
                if let Ok((sidecar, _)) = SheetSidecar::load(path) {
                    let mut normalized_ups = std::collections::BTreeSet::new();
                    for formula in sidecar.cell_formulas.values() {
                        for dep in crate::formula::ast::extract_sheet_dependencies(formula) {
                            normalized_ups.insert(resolve_sheet_ref_rel(csv_rel, &dep));
                        }
                    }
                    if !normalized_ups.is_empty() {
                        graph
                            .deps
                            .insert(csv_rel.to_string(), normalized_ups.into_iter().collect());
                    }
                }
            }
        }
        save_formula_deps(ws_root, &graph)?;
        Ok(graph)
    }

    pub fn load_or_rebuild_formula_deps(ws_root: &Path) -> Result<DependencyGraph, RabenError> {
        let path = formula_deps_path(ws_root);
        if path.exists()
            && let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(graph) = serde_json::from_str::<DependencyGraph>(&raw)
        {
            return Ok(graph);
        }
        rebuild_formula_deps(ws_root)
    }

    pub fn save_formula_deps(ws_root: &Path, graph: &DependencyGraph) -> Result<(), RabenError> {
        let path = formula_deps_path(ws_root);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_PATH_ESCAPE,
                    format!("failed to create formula-deps dir: {e}"),
                )
            })?;
        }
        let json = serialize_deterministic_json(graph)?;
        std::fs::write(&path, json).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write formula-deps.json: {e}"),
            )
        })
    }

    /// Return the mirrored sidecar path `.raben/meta/sheets/<csv_rel>.meta.json` (sandboxed).
    pub fn sidecar_path_for(ws_root: &Path, csv_rel: &str) -> PathBuf {
        let safe = csv_rel.replace('\\', "/");
        let sanitized: Vec<&str> = safe
            .split('/')
            .filter(|seg| !seg.is_empty() && *seg != ".." && *seg != ".")
            .collect();
        ws_root
            .join(".raben")
            .join("meta")
            .join("sheets")
            .join(format!("{}.meta.json", sanitized.join("/")))
    }

    fn is_strict_numeric_preserving_leading_zeros(field: &str) -> Option<f64> {
        let t = field.trim();
        if t.is_empty() {
            return None;
        }
        // Preserve identifier-like leading zeros such as `"00123"` as text.
        let unsigned = t.strip_prefix(['+', '-']).unwrap_or(t);
        if unsigned.len() > 1
            && unsigned.starts_with('0')
            && !unsigned.starts_with("0.")
            && !unsigned.starts_with("0e")
            && !unsigned.starts_with("0E")
        {
            return None;
        }
        if !t
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
        {
            return None;
        }
        t.parse::<f64>().ok().filter(|n| n.is_finite())
    }

    /// Read a CSV file on disk into a `SheetGrid` attached with its sidecar `cell_formulas`.
    pub fn load_csv_grid(
        ws_root: &Path,
        csv_rel: &str,
    ) -> Result<
        (
            crate::formula::eval_scalar::SheetGrid,
            SheetSidecar,
            crate::sheet_csv::CsvDialect,
        ),
        RabenError,
    > {
        let csv_path = validate_ws_rel_path(ws_root, csv_rel)?;
        let bytes = std::fs::read(&csv_path).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_FILE_NOT_FOUND,
                format!("failed to read csv {csv_rel}: {e}"),
            )
        })?;
        let (decoded, dialect) = crate::sheet_csv::sniff_and_decode_csv(&bytes, "auto")?;
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(false)
            .delimiter(dialect.delimiter as u8)
            .from_reader(decoded.as_bytes());
        let mut cells = Vec::new();
        for rec in rdr.records() {
            let rec = rec.map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_ENCODING_DECODE_FAILED,
                    format!("malformed CSV row in {csv_rel}: {e}"),
                )
            })?;
            let row = rec
                .iter()
                .map(|field| {
                    if field.is_empty() {
                        crate::formula::eval_scalar::CellVal::Empty
                    } else if crate::sheet_csv::contains_tibetan_digits(field) {
                        crate::formula::eval_scalar::CellVal::Text(field.to_string())
                    } else if let Some(n) = is_strict_numeric_preserving_leading_zeros(field) {
                        crate::formula::eval_scalar::CellVal::num(n)
                    } else if field.eq_ignore_ascii_case("true") {
                        crate::formula::eval_scalar::CellVal::Bool(true)
                    } else if field.eq_ignore_ascii_case("false") {
                        crate::formula::eval_scalar::CellVal::Bool(false)
                    } else {
                        crate::formula::eval_scalar::CellVal::Text(field.to_string())
                    }
                })
                .collect();
            cells.push(row);
        }
        let meta_path = sidecar_path_for(ws_root, csv_rel);
        let sidecar = if meta_path.exists() {
            SheetSidecar::load(&meta_path)?.0
        } else {
            SheetSidecar::new(csv_rel)
        };
        let grid = crate::formula::eval_scalar::SheetGrid::from_cells(cells)
            .with_formulas(sidecar.cell_formulas.clone());
        Ok((grid, sidecar, dialect))
    }

    /// Write a `SheetGrid` back to disk preserving encoding, BOM, delimiter, and line ending.
    pub fn write_csv_grid(
        ws_root: &Path,
        csv_rel: &str,
        grid: &crate::formula::eval_scalar::SheetGrid,
        dialect: &crate::sheet_csv::CsvDialect,
    ) -> Result<String, RabenError> {
        let abs = validate_ws_rel_path(ws_root, csv_rel)?;
        let mut buf = Vec::new();
        {
            let mut wtr = csv::WriterBuilder::new()
                .delimiter(dialect.delimiter as u8)
                .from_writer(&mut buf);
            for row in &grid.cells {
                let record: Vec<String> = row.iter().map(|c| c.to_display_string()).collect();
                wtr.write_record(&record).map_err(|e| {
                    RabenError::new(
                        ErrorCode::ERR_FILE_TOO_LARGE,
                        format!("CSV write error: {e}"),
                    )
                })?;
            }
            wtr.flush().map_err(|e| {
                RabenError::new(
                    ErrorCode::ERR_FILE_TOO_LARGE,
                    format!("CSV flush error: {e}"),
                )
            })?;
        }
        let text = String::from_utf8(buf).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_ENCODING_DECODE_FAILED,
                format!("UTF-8 error: {e}"),
            )
        })?;
        let encoded = crate::sheet_csv::encode_csv_preserving_dialect(&text, dialect);
        std::fs::write(&abs, encoded).map_err(|e| {
            RabenError::new(
                ErrorCode::ERR_PATH_ESCAPE,
                format!("failed to write {csv_rel}: {e}"),
            )
        })?;
        Ok(text)
    }

    /// Recalculate a CSV sheet and cascade through all downstream dependents in topological order.
    /// Returns the ordered list of updated relative CSV paths (including `root_rel` when it has formulas).
    pub fn recalc_csv_cascade(
        ws_root: &Path,
        root_rel: &str,
        recalculate_volatile: bool,
    ) -> Result<Vec<String>, RabenError> {
        let _ = validate_ws_rel_path(ws_root, root_rel)?;
        let graph = rebuild_formula_deps(ws_root)?;
        let order = graph.cascade_order_from(root_rel)?;
        let ctx = crate::formula::eval_scalar::EvalContext {
            clock: crate::formula::eval_scalar::EvalClock::from_system_utc(recalculate_volatile),
            frozen_cell_value: None,
        };

        let mut updated = Vec::new();
        let (mut root_grid, _root_sc, root_dialect) = load_csv_grid(ws_root, root_rel)?;
        if !root_grid.cell_formulas.is_empty() {
            // Attach root's own external sheets if it references any.
            for dep_q in root_grid
                .cell_formulas
                .values()
                .flat_map(|f| crate::formula::ast::extract_sheet_dependencies(f))
                .collect::<std::collections::BTreeSet<_>>()
            {
                let dep_rel = resolve_sheet_ref_rel(root_rel, &dep_q);
                if let Ok((up_grid, _, _)) = load_csv_grid(ws_root, &dep_rel) {
                    root_grid.attach_sheet(dep_q, up_grid);
                }
            }
            root_grid.recalc_all(&ctx)?;
            write_csv_grid(ws_root, root_rel, &root_grid, &root_dialect)?;
            updated.push(root_rel.to_string());
        }

        for down_rel in order {
            let (mut down_grid, _sc, down_dialect) = load_csv_grid(ws_root, &down_rel)?;
            let quals: std::collections::BTreeSet<String> = down_grid
                .cell_formulas
                .values()
                .flat_map(|f| crate::formula::ast::extract_sheet_dependencies(f))
                .collect();
            for q in quals {
                let up_rel = resolve_sheet_ref_rel(&down_rel, &q);
                if let Ok((up_grid, _, _)) = load_csv_grid(ws_root, &up_rel) {
                    down_grid.attach_sheet(q, up_grid);
                }
            }
            down_grid.recalc_all(&ctx)?;
            write_csv_grid(ws_root, &down_rel, &down_grid, &down_dialect)?;
            updated.push(down_rel);
        }

        Ok(updated)
    }
}
