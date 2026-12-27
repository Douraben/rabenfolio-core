//! SQL AST whitelist sandbox and type-safe `$param` / `:param` binder (Contract 02 §2.3).

use sqlparser::ast::{
    Expr, JoinConstraint, JoinOperator, ObjectName, ObjectNamePart, Query, Select, Statement,
    TableFactor, TableWithJoins, UnaryOperator, Value, ValueWithSpan, VisitMut, VisitorMut,
};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::Span;
use std::collections::HashMap;
use std::ops::ControlFlow;

pub const ERR_SQL_FORBIDDEN_CONSTRUCT: &str = "ERR_SQL_FORBIDDEN_CONSTRUCT";
pub const ERR_SQL_TIMEOUT: &str = "ERR_SQL_TIMEOUT";
pub const ERR_SQL_SYNTAX: &str = "ERR_SQL_SYNTAX";
pub const ERR_FILE_TOO_LARGE: &str = "ERR_FILE_TOO_LARGE";
pub const MAX_CROSS_JOIN_PRODUCT: u64 = 1_000_000;

const FORBIDDEN_FUNCTIONS: &[&str] = &[
    "read_csv",
    "read_csv_auto",
    "read_parquet",
    "read_json",
    "read_ndjson",
    "read_ipc",
    "read_excel",
    "read_xlsx",
    "scan_csv",
    "scan_parquet",
    "scan_ndjson",
    "scan_ipc",
    "read_blob",
    "read_text",
    "load_extension",
    "pragma_database_list",
];

#[derive(Debug, Clone)]
pub struct TableMeta {
    pub row_count: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum SqlParam {
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Date(String),
    Null,
}

#[derive(Debug, Clone)]
pub struct SqlSandboxError {
    pub code: &'static str,
    pub message: String,
    pub node: Option<String>,
}

impl SqlSandboxError {
    pub fn forbidden(node: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: ERR_SQL_FORBIDDEN_CONSTRUCT,
            message: message.into(),
            node: Some(node.into()),
        }
    }

    pub fn syntax(message: impl Into<String>) -> Self {
        Self {
            code: ERR_SQL_SYNTAX,
            message: message.into(),
            node: None,
        }
    }

    pub fn timeout(timeout_ms: u64) -> Self {
        Self {
            code: ERR_SQL_TIMEOUT,
            message: format!("SQL execution exceeded {timeout_ms} ms timeout"),
            node: None,
        }
    }

    pub fn file_too_large(file_bytes: u64, estimated_bytes: u64, limit_bytes: u64) -> Self {
        Self {
            code: ERR_FILE_TOO_LARGE,
            message: format!(
                "file size {file_bytes} B requires estimated {estimated_bytes} B RAM, exceeding {limit_bytes} B budget"
            ),
            node: Some("MemoryBudget".to_owned()),
        }
    }
}

impl std::fmt::Display for SqlSandboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.node {
            Some(node) => write!(f, "{} [node={}]: {}", self.code, node, self.message),
            None => write!(f, "{}: {}", self.code, self.message),
        }
    }
}

/// Validate a SQL query against Contract 02 §2.3 and bind `$name` / `:name` parameters in the AST.
pub fn validate_and_bind_sql(
    sql: &str,
    registered_tables: &HashMap<String, TableMeta>,
    params: &HashMap<String, SqlParam>,
) -> Result<String, SqlSandboxError> {
    if sql.trim().is_empty() {
        return Err(SqlSandboxError::syntax("SQL query is empty"));
    }

    let mut statements = Parser::parse_sql(&GenericDialect {}, sql)
        .map_err(|e| SqlSandboxError::syntax(format!("SQL parse error: {e}")))?;

    if statements.len() != 1 {
        return Err(SqlSandboxError::forbidden(
            "MultipleStatements",
            format!("expected exactly 1 statement, found {}", statements.len()),
        ));
    }

    let stmt = statements.remove(0);
    let mut query = match stmt {
        Statement::Query(q) => q,
        other => {
            let node = statement_variant_name(&other);
            return Err(SqlSandboxError::forbidden(
                node,
                "only a single read-only SELECT/WITH/UNION Query is allowed",
            ));
        }
    };

    let registered_lc: HashMap<String, TableMeta> = registered_tables
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
        .collect();
    let params_lc: HashMap<String, SqlParam> = params
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
        .collect();

    let mut visitor = SandboxVisitor {
        registered: &registered_lc,
        params: &params_lc,
        cte_stack: Vec::new(),
    };

    if let ControlFlow::Break(err) = query.visit(&mut visitor) {
        return Err(*err);
    }

    Ok(query.to_string())
}

struct SandboxVisitor<'a> {
    registered: &'a HashMap<String, TableMeta>,
    params: &'a HashMap<String, SqlParam>,
    cte_stack: Vec<Vec<String>>,
}

impl<'a> SandboxVisitor<'a> {
    fn is_cte_in_scope(&self, name_lc: &str) -> bool {
        self.cte_stack
            .iter()
            .rev()
            .any(|scope| scope.iter().any(|cte| cte == name_lc))
    }

    fn known_rows_for_name(&self, name: &ObjectName) -> Option<u64> {
        if name.0.len() != 1 {
            return None;
        }
        let ident = name.0[0].as_ident()?;
        let lc = ident.value.to_ascii_lowercase();
        if self.is_cte_in_scope(&lc) {
            // Conservatively treat CTE row counts as unknown so unguarded CROSS JOINs are blocked.
            return None;
        }
        self.registered.get(&lc).and_then(|m| m.row_count)
    }

    fn known_rows_for_factor(&self, factor: &TableFactor) -> Option<u64> {
        match factor {
            TableFactor::Table { name, args, .. } if args.is_none() => {
                self.known_rows_for_name(name)
            }
            _ => None,
        }
    }

    fn check_cartesian_product(
        &self,
        node: &'static str,
        left: Option<u64>,
        right: Option<u64>,
    ) -> Result<Option<u64>, Box<SqlSandboxError>> {
        match (left, right) {
            (Some(l), Some(r)) => match l.checked_mul(r) {
                Some(prod) if prod <= MAX_CROSS_JOIN_PRODUCT => Ok(Some(prod)),
                _ => Err(Box::new(SqlSandboxError::forbidden(
                    node,
                    format!(
                        "cartesian join product ({l} * {r}) exceeds {MAX_CROSS_JOIN_PRODUCT} limit"
                    ),
                ))),
            },
            _ => Err(Box::new(SqlSandboxError::forbidden(
                node,
                "unguarded cartesian join requires known table row counts whose product is <= 1,000,000",
            ))),
        }
    }

    fn check_table_with_joins(
        &self,
        twj: &TableWithJoins,
    ) -> Result<Option<u64>, Box<SqlSandboxError>> {
        let mut current_rows = self.known_rows_for_factor(&twj.relation);
        for join in &twj.joins {
            let right_rows = self.known_rows_for_factor(&join.relation);
            match &join.join_operator {
                JoinOperator::CrossJoin(JoinConstraint::None) => {
                    current_rows =
                        self.check_cartesian_product("CrossJoin", current_rows, right_rows)?;
                }
                JoinOperator::CrossJoin(_) => {
                    // Explicit ON/USING on CROSS JOIN is non-standard; conservatively validate product too.
                    current_rows =
                        self.check_cartesian_product("CrossJoin", current_rows, right_rows)?;
                }
                JoinOperator::Join(JoinConstraint::None)
                | JoinOperator::Inner(JoinConstraint::None)
                | JoinOperator::Left(JoinConstraint::None)
                | JoinOperator::LeftOuter(JoinConstraint::None)
                | JoinOperator::Right(JoinConstraint::None)
                | JoinOperator::RightOuter(JoinConstraint::None)
                | JoinOperator::FullOuter(JoinConstraint::None) => {
                    current_rows = self.check_cartesian_product(
                        "JoinWithoutConstraint",
                        current_rows,
                        right_rows,
                    )?;
                }
                JoinOperator::CrossApply | JoinOperator::OuterApply => {
                    return Err(Box::new(SqlSandboxError::forbidden(
                        "CrossApply",
                        "CROSS APPLY / OUTER APPLY is forbidden in sandboxed SQL",
                    )));
                }
                _ => {
                    // Constrained joins (ON / USING / NATURAL) keep unknown aggregate output count.
                    current_rows = None;
                }
            }
        }
        Ok(current_rows)
    }
}

impl<'a> VisitorMut for SandboxVisitor<'a> {
    type Break = Box<SqlSandboxError>;

    fn pre_visit_query(&mut self, query: &mut Query) -> ControlFlow<Self::Break> {
        let mut names = Vec::new();
        if let Some(with) = &query.with {
            for cte in &with.cte_tables {
                names.push(cte.alias.name.value.to_ascii_lowercase());
            }
        }
        self.cte_stack.push(names);
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _query: &mut Query) -> ControlFlow<Self::Break> {
        self.cte_stack.pop();
        ControlFlow::Continue(())
    }

    fn pre_visit_select(&mut self, select: &mut Select) -> ControlFlow<Self::Break> {
        if select.into.is_some() {
            return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                "SelectInto",
                "SELECT INTO is forbidden in sandboxed SQL",
            )));
        }

        if !select.from.is_empty() {
            let mut accum_rows = match self.check_table_with_joins(&select.from[0]) {
                Ok(r) => r,
                Err(e) => return ControlFlow::Break(e),
            };
            for twj in select.from.iter().skip(1) {
                let rhs_rows = match self.check_table_with_joins(twj) {
                    Ok(r) => r,
                    Err(e) => return ControlFlow::Break(e),
                };
                accum_rows =
                    match self.check_cartesian_product("ImplicitCrossJoin", accum_rows, rhs_rows) {
                        Ok(prod) => prod,
                        Err(e) => return ControlFlow::Break(e),
                    };
            }
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(
        &mut self,
        table_factor: &mut TableFactor,
    ) -> ControlFlow<Self::Break> {
        match table_factor {
            TableFactor::Table { name, args, .. } => {
                if args.is_some() {
                    return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                        "TableFunction",
                        format!("table function '{name}' is forbidden in sandboxed SQL"),
                    )));
                }
                if name.0.len() != 1 {
                    return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                        "QualifiedTableName",
                        format!("multi-part table reference '{name}' is forbidden"),
                    )));
                }
                let ident = match &name.0[0] {
                    ObjectNamePart::Identifier(id) => id,
                    ObjectNamePart::Function(_) => {
                        return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                            "TableFunction",
                            format!("function table reference '{name}' is forbidden"),
                        )));
                    }
                };
                if ident.quote_style == Some('\'') {
                    return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                        "StringLiteralTable",
                        "string literal table references are forbidden",
                    )));
                }
                if ident.value.starts_with('$') || ident.value.starts_with(':') {
                    return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                        "ParameterizedTableName",
                        "parameter placeholders are not permitted as table identifiers",
                    )));
                }
                let lc = ident.value.to_ascii_lowercase();
                if !self.registered.contains_key(&lc) && !self.is_cte_in_scope(&lc) {
                    return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                        "UnregisteredTable",
                        format!(
                            "table '{}' is not registered in the workspace sandbox",
                            ident.value
                        ),
                    )));
                }
                ControlFlow::Continue(())
            }
            TableFactor::Derived { .. } => ControlFlow::Continue(()),
            TableFactor::NestedJoin {
                table_with_joins, ..
            } => {
                if let Err(e) = self.check_table_with_joins(table_with_joins) {
                    return ControlFlow::Break(e);
                }
                ControlFlow::Continue(())
            }
            other => ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                table_factor_variant_name(other),
                "unsupported table factor is forbidden in sandboxed SQL",
            ))),
        }
    }

    fn pre_visit_expr(&mut self, expr: &mut Expr) -> ControlFlow<Self::Break> {
        match expr {
            Expr::Function(func) => {
                let fn_name = func
                    .name
                    .0
                    .last()
                    .map(|part| match part {
                        ObjectNamePart::Identifier(id) => id.value.to_ascii_lowercase(),
                        other => other
                            .to_string()
                            .trim_matches(|c| matches!(c, '"' | '`' | '\''))
                            .to_ascii_lowercase(),
                    })
                    .unwrap_or_default();
                if FORBIDDEN_FUNCTIONS.contains(&fn_name.as_str()) {
                    return ControlFlow::Break(Box::new(SqlSandboxError::forbidden(
                        "ForbiddenFunction",
                        format!("function '{fn_name}' is forbidden in sandboxed SQL"),
                    )));
                }
                ControlFlow::Continue(())
            }
            Expr::Value(ValueWithSpan {
                value: Value::Placeholder(raw),
                ..
            }) => {
                let Some(name) = raw.strip_prefix('$').or_else(|| raw.strip_prefix(':')) else {
                    return ControlFlow::Break(Box::new(SqlSandboxError::syntax(format!(
                        "unsupported placeholder syntax '{raw}'; use $name or :name"
                    ))));
                };
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return ControlFlow::Break(Box::new(SqlSandboxError::syntax(format!(
                        "invalid parameter name '{raw}'"
                    ))));
                }
                let Some(param) = self.params.get(&name.to_ascii_lowercase()) else {
                    return ControlFlow::Break(Box::new(SqlSandboxError::syntax(format!(
                        "missing value for SQL parameter '{raw}'"
                    ))));
                };
                match param_to_expr(param) {
                    Ok(bound) => {
                        *expr = bound;
                        ControlFlow::Continue(())
                    }
                    Err(e) => ControlFlow::Break(Box::new(e)),
                }
            }
            _ => ControlFlow::Continue(()),
        }
    }
}

fn param_to_expr(param: &SqlParam) -> Result<Expr, SqlSandboxError> {
    let sp = Span::empty();
    let val_expr = |v: Value| Expr::Value(ValueWithSpan { value: v, span: sp });
    match param {
        SqlParam::String(s) => Ok(val_expr(Value::SingleQuotedString(s.clone()))),
        SqlParam::Int(i) => {
            if *i < 0 {
                let abs = (*i as i128).abs().to_string();
                Ok(Expr::UnaryOp {
                    op: UnaryOperator::Minus,
                    expr: Box::new(val_expr(Value::Number(abs, false))),
                })
            } else {
                Ok(val_expr(Value::Number(i.to_string(), false)))
            }
        }
        SqlParam::Float(f) => {
            if !f.is_finite() {
                return Err(SqlSandboxError::syntax(
                    "non-finite float parameter (NaN/Infinity) is not allowed",
                ));
            }
            if *f < 0.0 {
                Ok(Expr::UnaryOp {
                    op: UnaryOperator::Minus,
                    expr: Box::new(val_expr(Value::Number(f.abs().to_string(), false))),
                })
            } else {
                Ok(val_expr(Value::Number(f.to_string(), false)))
            }
        }
        SqlParam::Bool(b) => Ok(val_expr(Value::Boolean(*b))),
        SqlParam::Date(d) => {
            if !is_valid_iso_date(d) {
                return Err(SqlSandboxError::syntax(format!(
                    "invalid ISO date parameter '{d}'; expected YYYY-MM-DD"
                )));
            }
            Ok(val_expr(Value::SingleQuotedString(d.clone())))
        }
        SqlParam::Null => Ok(val_expr(Value::Null)),
    }
}

fn is_valid_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let digits_ok = b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit);
    if !digits_ok {
        return false;
    }
    let year: u32 = s[..4].parse().unwrap_or(0);
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..10].parse().unwrap_or(0);
    if year == 0 || !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

fn statement_variant_name(stmt: &Statement) -> &'static str {
    match stmt {
        Statement::Copy { .. } => "Copy",
        Statement::Drop { .. } => "Drop",
        Statement::CreateTable { .. } => "CreateTable",
        Statement::Insert { .. } => "Insert",
        Statement::Update { .. } => "Update",
        Statement::Delete { .. } => "Delete",
        Statement::Set(_) => "Set",
        Statement::Pragma { .. } => "Pragma",
        Statement::AttachDuckDBDatabase { .. } => "AttachDatabase",
        Statement::Install { .. } => "Install",
        Statement::Load { .. } => "Load",
        _ => "NonQueryStatement",
    }
}

fn table_factor_variant_name(tf: &TableFactor) -> &'static str {
    match tf {
        TableFactor::TableFunction { .. } => "TableFunction",
        TableFactor::Function { .. } => "Function",
        TableFactor::UNNEST { .. } => "UNNEST",
        TableFactor::JsonTable { .. } => "JsonTable",
        TableFactor::OpenJsonTable { .. } => "OpenJsonTable",
        TableFactor::Pivot { .. } => "Pivot",
        TableFactor::Unpivot { .. } => "Unpivot",
        _ => "ForbiddenTableFactor",
    }
}
