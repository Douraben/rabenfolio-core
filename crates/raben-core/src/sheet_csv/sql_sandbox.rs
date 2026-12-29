//! `sqlparser` AST whitelist sandbox with typed `$param` scalar binding and
//! `CROSS JOIN` row-product guard (Contract 02 §2.3, ADR-0010).

use std::collections::BTreeMap;
use std::ops::ControlFlow;

use serde::{Deserialize, Serialize};
use sqlparser::ast::{
    JoinConstraint, JoinOperator, ObjectNamePart, Query, SetExpr, Statement, TableFactor, Visit,
    Visitor,
};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;

use crate::error::{ErrorCode, RabenError};

pub const MAX_CROSS_JOIN_ROWS: u64 = 1_000_000;

/// Typed scalar parameter values allowed for `$param` / `:param` AST binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ScalarParam {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
}

impl ScalarParam {
    pub fn to_sql_literal(&self) -> String {
        match self {
            Self::Null => "NULL".to_string(),
            Self::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
            Self::Int(i) => i.to_string(),
            Self::Float(f) => {
                if f.is_finite() {
                    format!("{f}")
                } else {
                    "NULL".to_string()
                }
            }
            Self::String(s) => format!("'{}'", s.replace('\'', "''")),
        }
    }
}

/// Bind `$name` / `:name` placeholders (outside single-quoted strings) as typed SQL literals.
fn bind_scalar_params(
    sql: &str,
    params: &BTreeMap<String, ScalarParam>,
) -> Result<String, RabenError> {
    if params.is_empty() && !sql.contains('$') {
        return Ok(sql.to_string());
    }
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len() + 32);
    let mut i = 0;
    let mut in_single_quote = false;

    while i < chars.len() {
        let ch = chars[i];
        if in_single_quote {
            out.push(ch);
            if ch == '\'' {
                if chars.get(i + 1) == Some(&'\'') {
                    out.push('\'');
                    i += 2;
                    continue;
                }
                in_single_quote = false;
            }
            i += 1;
            continue;
        }
        if ch == '\'' {
            in_single_quote = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if (ch == '$' || ch == ':')
            && chars
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == '_')
        {
            let start = i + 1;
            let mut end = start;
            while chars
                .get(end)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
            {
                end += 1;
            }
            let name: String = chars[start..end].iter().collect();
            let param = params.get(&name).ok_or_else(|| {
                RabenError::new(
                    ErrorCode::ERR_SQL_SYNTAX,
                    format!("unbound SQL parameter: ${name}"),
                )
                .with_detail("param", name)
            })?;
            out.push_str(&param.to_sql_literal());
            i = end;
            continue;
        }
        out.push(ch);
        i += 1;
    }

    Ok(out)
}

struct SandboxVisitor<'a> {
    allowed_tables: Vec<String>,
    cte_names: Vec<String>,
    table_rows: &'a BTreeMap<String, u64>,
}

impl SandboxVisitor<'_> {
    fn is_allowed_table(&self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        self.allowed_tables.contains(&lower) || self.cte_names.contains(&lower)
    }

    fn row_count_for(&self, factor: &TableFactor) -> Option<u64> {
        match factor {
            TableFactor::Table { name, .. } => {
                let raw = extract_table_name(name).to_ascii_lowercase();
                self.table_rows.get(&raw).copied()
            }
            _ => None,
        }
    }
}

fn extract_table_name(name: &sqlparser::ast::ObjectName) -> String {
    name.0
        .iter()
        .filter_map(|p| match p {
            ObjectNamePart::Identifier(ident) => Some(ident.value.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(".")
}

impl Visitor for SandboxVisitor<'_> {
    type Break = RabenError;

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        if let Some(with) = &query.with {
            for cte in &with.cte_tables {
                self.cte_names
                    .push(cte.alias.name.value.to_ascii_lowercase());
            }
        }
        if let SetExpr::Select(select) = query.body.as_ref() {
            // Check implicit comma cross joins (`FROM a, b`).
            if select.from.len() > 1 {
                let mut product: u128 = 1;
                let mut known_all = true;
                for item in &select.from {
                    if let Some(rows) = self.row_count_for(&item.relation) {
                        product = product.saturating_mul(rows as u128);
                    } else {
                        known_all = false;
                    }
                }
                if !known_all || product > MAX_CROSS_JOIN_ROWS as u128 {
                    return ControlFlow::Break(
                        RabenError::new(
                            ErrorCode::ERR_SQL_FORBIDDEN_CONSTRUCT,
                            "implicit cartesian comma-join exceeds 1,000,000 row product guard",
                        )
                        .with_detail("node", "ImplicitCrossJoin"),
                    );
                }
            }
            for item in &select.from {
                let base_rows = self.row_count_for(&item.relation);
                for join in &item.joins {
                    let is_cross = matches!(
                        join.join_operator,
                        JoinOperator::CrossJoin(_)
                            | JoinOperator::Inner(JoinConstraint::None)
                            | JoinOperator::Join(JoinConstraint::None)
                    );
                    if is_cross {
                        let right_rows = self.row_count_for(&join.relation);
                        match (base_rows, right_rows) {
                            (Some(l), Some(r))
                                if (l as u128).saturating_mul(r as u128)
                                    <= MAX_CROSS_JOIN_ROWS as u128 => {}
                            _ => {
                                return ControlFlow::Break(
                                    RabenError::new(
                                        ErrorCode::ERR_SQL_FORBIDDEN_CONSTRUCT,
                                        "CROSS JOIN exceeds 1,000,000 row product limit",
                                    )
                                    .with_detail("node", "CrossJoin"),
                                );
                            }
                        }
                    }
                }
            }
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(&mut self, tf: &TableFactor) -> ControlFlow<Self::Break> {
        if let TableFactor::Table { name, args, .. } = tf {
            let table_name = extract_table_name(name);
            if args.is_some() {
                return ControlFlow::Break(
                    RabenError::new(
                        ErrorCode::ERR_SQL_FORBIDDEN_CONSTRUCT,
                        format!("table function is forbidden: {table_name}"),
                    )
                    .with_detail("node", "TableFunction")
                    .with_detail("table", table_name),
                );
            }
            if !self.is_allowed_table(&table_name) {
                return ControlFlow::Break(
                    RabenError::new(
                        ErrorCode::ERR_SQL_FORBIDDEN_CONSTRUCT,
                        format!(
                            "unregistered table alias: {table_name} (allowed: {})",
                            self.allowed_tables.join(", ")
                        ),
                    )
                    .with_detail("node", "UnregisteredTable")
                    .with_detail("table", table_name)
                    .with_detail("allowed_tables", self.allowed_tables.clone()),
                );
            }
        }
        ControlFlow::Continue(())
    }
}

/// Validate a SQL query against the AST whitelist and bind typed scalar `$param` values.
pub fn validate_and_bind_sql(
    sql: &str,
    allowed_tables: &[&str],
    table_rows: &BTreeMap<String, u64>,
    params: &BTreeMap<String, ScalarParam>,
) -> Result<String, RabenError> {
    let bound = bind_scalar_params(sql, params)?;
    let dialect = GenericDialect {};
    let stmts = Parser::parse_sql(&dialect, &bound)
        .map_err(|e| RabenError::new(ErrorCode::ERR_SQL_SYNTAX, format!("SQL parse error: {e}")))?;

    if stmts.len() != 1 {
        return Err(RabenError::new(
            ErrorCode::ERR_SQL_FORBIDDEN_CONSTRUCT,
            "only a single read-only SQL statement is permitted",
        )
        .with_detail("node", "MultiStatement"));
    }

    let Statement::Query(_) = &stmts[0] else {
        return Err(RabenError::new(
            ErrorCode::ERR_SQL_READONLY_VIOLATION,
            format!("non-query SQL statement is forbidden: {}", stmts[0]),
        )
        .with_detail("node", "NonQueryStatement"));
    };

    let mut visitor = SandboxVisitor {
        allowed_tables: allowed_tables
            .iter()
            .map(|t| t.to_ascii_lowercase())
            .collect(),
        cte_names: Vec::new(),
        table_rows,
    };
    if let ControlFlow::Break(err) = stmts[0].visit(&mut visitor) {
        return Err(err);
    }

    Ok(bound)
}
