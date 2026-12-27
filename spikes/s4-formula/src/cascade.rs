//! Row-key anchor relocation, cross-CSV dependency graph cascade recalculation,
//! cycle detection (`ERR_FORMULA_CYCLE`), and `TODAY()`/`NOW()` volatile freeze (ADR-0005).

use crate::eval_scalar::{
    CellValue, EvalClock, EvalContext, FormulaError, SheetGrid, eval_formula_with_context,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const ERR_FORMULA_CYCLE: &str = "ERR_FORMULA_CYCLE";

/// Declarative anchor persisted alongside a formula when `row_key` is declared (Contract 01 §6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellFormulaAnchor {
    pub row_key_value: String,
    pub column: String,
    pub formula: String,
    pub original_row_1based: usize,
}

/// Outcome of relocating anchored formulas after external CSV insert/delete/sort.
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

/// Relocate row-anchored cell formulas against the new disk `row_key` column values.
/// Unique key hits relocate silently; missing or duplicate keys emit drift items
/// instead of silently overwriting disk values (Contract 01 §6.3).
pub fn relocate_anchors(anchors: &[CellFormulaAnchor], new_row_keys: &[String]) -> DriftReport {
    let mut index: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (idx, key) in new_row_keys.iter().enumerate() {
        index.entry(key.as_str()).or_default().push(idx + 1); // 1-based data row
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

/// Local reverse-dependency index persisted at `.raben/cache/state/formula-deps.json` (Contract 01 §2.5).
/// Maps `downstream_csv -> [upstream_csv, ...]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyGraph {
    pub deps: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleError {
    pub code: &'static str,
    pub message: String,
    pub nodes: Vec<String>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self::default()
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

    /// Compute topological recalculation order starting from a modified `upstream` file
    /// using Kahn's algorithm. Detects cross-CSV cycles and returns `ERR_FORMULA_CYCLE`.
    pub fn cascade_order_from(&self, root_upstream: &str) -> Result<Vec<String>, CycleError> {
        let mut nodes: BTreeSet<String> = BTreeSet::new();
        nodes.insert(root_upstream.to_owned());
        let mut forward: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (down, ups) in &self.deps {
            nodes.insert(down.clone());
            for up in ups {
                nodes.insert(up.clone());
                forward.entry(up.clone()).or_default().push(down.clone());
            }
        }

        // First detect any cycle in the graph reachable from `root_upstream`.
        let mut reachable: BTreeSet<String> = BTreeSet::new();
        let mut q = VecDeque::new();
        q.push_back(root_upstream.to_owned());
        reachable.insert(root_upstream.to_owned());
        while let Some(u) = q.pop_front() {
            if let Some(nexts) = forward.get(&u) {
                for v in nexts {
                    if reachable.insert(v.clone()) {
                        q.push_back(v.clone());
                    }
                }
            }
        }

        let mut indegree: BTreeMap<String, usize> = BTreeMap::new();
        for n in &reachable {
            indegree.insert(n.clone(), 0);
        }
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
            return Err(CycleError {
                code: ERR_FORMULA_CYCLE,
                message: format!(
                    "cross-CSV formula cycle detected involving {:?}",
                    cycle_nodes
                ),
                nodes: cycle_nodes,
            });
        }

        // Remove the already-updated root upstream so callers receive downstream recalc order.
        order.retain(|n| n != root_upstream);
        Ok(order)
    }
}

/// End-to-end multi-CSV workbook cascade runner coupling `DependencyGraph` with real formula evaluation.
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
        self.sheets.insert(name.into(), grid);
    }

    pub fn add_dependency(&mut self, downstream: impl Into<String>, upstream: impl Into<String>) {
        self.graph.add_dependency(downstream, upstream);
    }

    /// Propagate changes from `root_upstream` downstream in topological order,
    /// attaching each upstream sheet snapshot and re-evaluating every formula cell.
    pub fn recalc_from(&mut self, root_upstream: &str) -> Result<Vec<String>, CycleError> {
        let order = self.graph.cascade_order_from(root_upstream)?;
        let ctx = EvalContext::default();

        // Re-evaluate root upstream first if it contains intra-sheet formulas.
        if let Some(mut root_grid) = self.sheets.remove(root_upstream) {
            root_grid.recalc_all(&ctx);
            self.sheets.insert(root_upstream.to_owned(), root_grid);
        }

        for down_name in &order {
            let upstream_names = self.graph.deps.get(down_name).cloned().unwrap_or_default();
            let mut down_grid = self.sheets.remove(down_name).unwrap_or_default();
            for up_name in upstream_names {
                if let Some(up_grid) = self.sheets.get(&up_name) {
                    down_grid.attach_sheet(up_name, up_grid.clone());
                }
            }
            down_grid.recalc_all(&ctx);
            self.sheets.insert(down_name.clone(), down_grid);
        }

        Ok(order)
    }
}

/// Evaluate a volatile cell formula (`TODAY()` / `NOW()`) under freeze semantics (Contract 01 §6.7).
/// When `recalculate_volatile` is `false` (normal open or cache rebuild), returns the exact
/// persisted disk value with zero diff.
pub fn eval_volatile_cell(
    formula: &str,
    persisted_disk_value: CellValue,
    clock: &EvalClock,
) -> Result<CellValue, FormulaError> {
    let mut grid = SheetGrid::new();
    let ctx = EvalContext {
        clock: clock.clone(),
        frozen_cell_value: Some(persisted_disk_value),
    };
    let val = eval_formula_with_context(formula, &mut grid, &ctx);
    match val {
        CellValue::Error(e) => Err(e),
        other => Ok(other),
    }
}
