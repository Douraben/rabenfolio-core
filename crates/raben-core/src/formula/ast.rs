//! Pure-Rust Excel A1 formula AST and parser (`wasm32`-clean).
//!
//! Supports intra-sheet and cross-sheet references (`'Summary.csv'!B2`, `Sheet1!A1:B10`),
//! structured column references (`[@revenue]`), error literals, postfix `%`, and empty
//! call arguments (`IF(A1,,2)`).

use crate::error::{ErrorCode, RabenError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellRef {
    /// Optional external/cross-sheet qualifier (e.g. `"Summary.csv"` or `"Sheet1"`).
    pub sheet: Option<String>,
    /// 0-based column index.
    pub col: usize,
    /// 0-based row index (row 0 = A1 = header or first row depending on caller).
    pub row: usize,
    pub abs_col: bool,
    pub abs_row: bool,
}

impl CellRef {
    pub fn local(col: usize, row: usize) -> Self {
        Self {
            sheet: None,
            col,
            row,
            abs_col: false,
            abs_row: false,
        }
    }

    pub fn with_sheet(mut self, sheet: Option<String>) -> Self {
        self.sheet = sheet;
        self
    }

    pub fn to_a1_string(&self) -> String {
        let mut s = String::new();
        if let Some(sh) = &self.sheet {
            let needs_quote = sh.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            if needs_quote {
                s.push('\'');
                s.push_str(&sh.replace('\'', "''"));
                s.push('\'');
            } else {
                s.push_str(sh);
            }
            s.push('!');
        }
        if self.abs_col {
            s.push('$');
        }
        let mut n = self.col + 1;
        let mut letters = Vec::new();
        while n > 0 {
            let rem = (n - 1) % 26;
            letters.push((b'A' + rem as u8) as char);
            n = (n - 1) / 26;
        }
        for ch in letters.into_iter().rev() {
            s.push(ch);
        }
        if self.abs_row {
            s.push('$');
        }
        s.push_str(&(self.row + 1).to_string());
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Concat,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    ErrorLiteral(String),
    EmptyArg,
    Cell(CellRef),
    Range(CellRef, CellRef),
    StructuredCol(String),
    UnaryNeg(Box<Expr>),
    Percent(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    FuncCall { name: String, args: Vec<Expr> },
}

/// Convert Excel column letters (e.g. `"A"`, `"Z"`, `"AA"`) to 0-based index.
pub fn parse_col_letters(s: &str) -> Option<usize> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut acc: usize = 0;
    for b in s.bytes() {
        let digit = (b.to_ascii_uppercase() - b'A') as usize + 1;
        acc = acc.checked_mul(26)?.checked_add(digit)?;
    }
    Some(acc - 1)
}

/// Format 0-based `(col, row)` as Excel A1 coordinate (e.g. `(0, 0) -> "A1"`).
pub fn format_a1(col: usize, row: usize) -> String {
    let mut n = col + 1;
    let mut letters = Vec::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        letters.push((b'A' + rem as u8) as char);
        n = (n - 1) / 26;
    }
    let col_str: String = letters.into_iter().rev().collect();
    format!("{col_str}{}", row + 1)
}

/// Parse an A1 coordinate like `"$B$12"` or `"C5"` into a `CellRef` (`sheet: None`).
pub fn parse_cell_ref(s: &str) -> Option<CellRef> {
    parse_cell_ref_with_sheet(s, None)
}

/// Parse an A1 coordinate attaching an optional sheet qualifier.
pub fn parse_cell_ref_with_sheet(s: &str, sheet: Option<String>) -> Option<CellRef> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let abs_col = if bytes.get(i) == Some(&b'$') {
        i += 1;
        true
    } else {
        false
    };
    let col_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
        i += 1;
    }
    let col = parse_col_letters(&s[col_start..i])?;
    let abs_row = if bytes.get(i) == Some(&b'$') {
        i += 1;
        true
    } else {
        false
    };
    let row_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i != bytes.len() || row_start == i {
        return None;
    }
    let row_1based: usize = s[row_start..i].parse().ok()?;
    if row_1based == 0 {
        return None;
    }
    Some(CellRef {
        sheet,
        col,
        row: row_1based - 1,
        abs_col,
        abs_row,
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Bool(bool),
    ErrorLit(String),
    Ident(String),
    SheetPrefix(String),
    StructuredCol(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Amp,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    LParen,
    RParen,
    Comma,
    Colon,
}

fn is_known_error_literal(s: &str) -> bool {
    matches!(
        s.to_ascii_uppercase().as_str(),
        "#REF!" | "#DIV/0!" | "#VALUE!" | "#NAME?" | "#N/A" | "#NUM!" | "#CYCLE!"
    )
}

fn tokenize(input: &str) -> Result<Vec<Token>, RabenError> {
    let src = input.trim();
    let body = src.strip_prefix('=').unwrap_or(src);
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            '&' => {
                tokens.push(Token::Amp);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            ':' => {
                tokens.push(Token::Colon);
                i += 1;
            }
            '=' => {
                tokens.push(Token::Eq);
                i += 1;
            }
            '<' => {
                if chars.get(i + 1) == Some(&'>') {
                    tokens.push(Token::Ne);
                    i += 2;
                } else if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token::Le);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            '>' => {
                if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token::Ge);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
            }
            '#' => {
                let start = i;
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric()
                        || matches!(chars[i], '/' | '!' | '?' | '_'))
                {
                    let c = chars[i];
                    i += 1;
                    if c == '!' || c == '?' {
                        break;
                    }
                }
                let lit: String = chars[start..i].iter().collect();
                if is_known_error_literal(&lit) {
                    tokens.push(Token::ErrorLit(lit.to_ascii_uppercase()));
                } else {
                    return Err(RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        format!("invalid error literal '{lit}' in formula: {input}"),
                    ));
                }
            }
            '\'' => {
                // Quoted sheet name prefix: `'Summary.csv'!B2` or `'Q4 明细'!C2:C10`
                i += 1;
                let mut sheet = String::new();
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            sheet.push('\'');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        sheet.push(chars[i]);
                        i += 1;
                    }
                }
                if !closed || chars.get(i) != Some(&'!') {
                    return Err(RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        format!("expected '!' after quoted sheet name in formula: {input}"),
                    ));
                }
                i += 1;
                tokens.push(Token::SheetPrefix(sheet));
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '"' {
                        if chars.get(i + 1) == Some(&'"') {
                            s.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        s.push(chars[i]);
                        i += 1;
                    }
                }
                if !closed {
                    return Err(RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        format!("unclosed string literal in formula: {input}"),
                    ));
                }
                tokens.push(Token::Text(s));
            }
            '[' => {
                i += 1;
                if chars.get(i) != Some(&'@') {
                    return Err(RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        format!("invalid structured reference in formula: {input}"),
                    ));
                }
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        "unclosed structured reference",
                    ));
                }
                let name: String = chars[start..i].iter().collect();
                i += 1;
                tokens.push(Token::StructuredCol(name));
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                // Support scientific notation like 1e5 or 1.5e-3.
                if chars.get(i).is_some_and(|c| *c == 'e' || *c == 'E') {
                    i += 1;
                    if chars.get(i).is_some_and(|c| *c == '+' || *c == '-') {
                        i += 1;
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let num_str: String = chars[start..i].iter().collect();
                let val: f64 = num_str.parse().map_err(|_| {
                    RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        format!("invalid number literal: {num_str}"),
                    )
                })?;
                tokens.push(Token::Number(val));
            }
            c if c.is_ascii_alphabetic() || c == '$' || c == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric()
                        || chars[i] == '$'
                        || chars[i] == '_'
                        || chars[i] == '.')
                {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                if chars.get(i) == Some(&'!') {
                    i += 1;
                    tokens.push(Token::SheetPrefix(ident));
                } else {
                    let upper = ident.to_ascii_uppercase();
                    if upper == "TRUE" {
                        tokens.push(Token::Bool(true));
                    } else if upper == "FALSE" {
                        tokens.push(Token::Bool(false));
                    } else {
                        tokens.push(Token::Ident(ident));
                    }
                }
            }
            other => {
                return Err(RabenError::new(
                    ErrorCode::ERR_FORMULA_SYNTAX,
                    format!("unexpected character '{other}' in formula: {input}"),
                ));
            }
        }
    }

    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_comparison(&mut self) -> Result<Expr, RabenError> {
        let mut left = self.parse_concat()?;
        while let Some(op) = match self.peek() {
            Some(Token::Eq) => Some(BinaryOp::Eq),
            Some(Token::Ne) => Some(BinaryOp::Ne),
            Some(Token::Lt) => Some(BinaryOp::Lt),
            Some(Token::Le) => Some(BinaryOp::Le),
            Some(Token::Gt) => Some(BinaryOp::Gt),
            Some(Token::Ge) => Some(BinaryOp::Ge),
            _ => None,
        } {
            self.next();
            let right = self.parse_concat()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Expr, RabenError> {
        let mut left = self.parse_additive()?;
        while matches!(self.peek(), Some(Token::Amp)) {
            self.next();
            let right = self.parse_additive()?;
            left = Expr::Binary(BinaryOp::Concat, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, RabenError> {
        let mut left = self.parse_multiplicative()?;
        while let Some(op) = match self.peek() {
            Some(Token::Plus) => Some(BinaryOp::Add),
            Some(Token::Minus) => Some(BinaryOp::Sub),
            _ => None,
        } {
            self.next();
            let right = self.parse_multiplicative()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, RabenError> {
        let mut left = self.parse_power()?;
        while let Some(op) = match self.peek() {
            Some(Token::Star) => Some(BinaryOp::Mul),
            Some(Token::Slash) => Some(BinaryOp::Div),
            _ => None,
        } {
            self.next();
            let right = self.parse_power()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    // Excel exponentiation `^` is left-associative (2^3^2 == 64).
    fn parse_power(&mut self) -> Result<Expr, RabenError> {
        let mut left = self.parse_unary()?;
        while matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let right = self.parse_unary()?;
            left = Expr::Binary(BinaryOp::Pow, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, RabenError> {
        if matches!(self.peek(), Some(Token::Minus)) {
            self.next();
            return Ok(Expr::UnaryNeg(Box::new(self.parse_unary()?)));
        }
        if matches!(self.peek(), Some(Token::Plus)) {
            self.next();
            return self.parse_unary();
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Expr, RabenError> {
        let mut expr = self.parse_primary()?;
        while matches!(self.peek(), Some(Token::Percent)) {
            self.next();
            expr = Expr::Percent(Box::new(expr));
        }
        Ok(expr)
    }

    fn parse_cell_or_range(
        &mut self,
        name: &str,
        sheet: Option<String>,
    ) -> Result<Expr, RabenError> {
        let start_ref = parse_cell_ref_with_sheet(name, sheet.clone()).ok_or_else(|| {
            RabenError::new(
                ErrorCode::ERR_FORMULA_SYNTAX,
                format!("unknown identifier in formula: {name}"),
            )
        })?;
        if matches!(self.peek(), Some(Token::Colon)) {
            self.next();
            // Optional redundant sheet prefix on range end: `Sheet1!A1:Sheet1!B2`.
            let end_sheet = if let Some(Token::SheetPrefix(sh)) = self.peek() {
                let s = sh.clone();
                self.next();
                Some(s)
            } else {
                sheet
            };
            let Some(Token::Ident(end_name)) = self.next() else {
                return Err(RabenError::new(
                    ErrorCode::ERR_FORMULA_SYNTAX,
                    "expected cell reference after ':'",
                ));
            };
            let end_ref = parse_cell_ref_with_sheet(&end_name, end_sheet).ok_or_else(|| {
                RabenError::new(
                    ErrorCode::ERR_FORMULA_SYNTAX,
                    format!("invalid range end reference: {end_name}"),
                )
            })?;
            Ok(Expr::Range(start_ref, end_ref))
        } else {
            Ok(Expr::Cell(start_ref))
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, RabenError> {
        match self.next() {
            Some(Token::Number(n)) => Ok(Expr::Number(n)),
            Some(Token::Text(s)) => Ok(Expr::Text(s)),
            Some(Token::Bool(b)) => Ok(Expr::Bool(b)),
            Some(Token::ErrorLit(e)) => Ok(Expr::ErrorLiteral(e)),
            Some(Token::StructuredCol(name)) => Ok(Expr::StructuredCol(name)),
            Some(Token::SheetPrefix(sheet)) => {
                let Some(Token::Ident(name)) = self.next() else {
                    return Err(RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        format!("expected cell reference after '{sheet}!'"),
                    ));
                };
                self.parse_cell_or_range(&name, Some(sheet))
            }
            Some(Token::LParen) => {
                let expr = self.parse_comparison()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return Err(RabenError::new(
                        ErrorCode::ERR_FORMULA_SYNTAX,
                        "expected closing ')'",
                    ));
                }
                Ok(expr)
            }
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.next();
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Token::RParen)) {
                        loop {
                            if matches!(self.peek(), Some(Token::Comma | Token::RParen)) {
                                args.push(Expr::EmptyArg);
                            } else {
                                args.push(self.parse_comparison()?);
                            }
                            if matches!(self.peek(), Some(Token::Comma)) {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.next(), Some(Token::RParen)) {
                        return Err(RabenError::new(
                            ErrorCode::ERR_FORMULA_SYNTAX,
                            format!("unclosed argument list for {name}"),
                        ));
                    }
                    Ok(Expr::FuncCall {
                        name: name.to_ascii_uppercase(),
                        args,
                    })
                } else {
                    self.parse_cell_or_range(&name, None)
                }
            }
            other => Err(RabenError::new(
                ErrorCode::ERR_FORMULA_SYNTAX,
                format!("unexpected token in formula: {other:?}"),
            )),
        }
    }
}

/// Parse an Excel A1 formula string into an AST.
pub fn parse_a1_formula(input: &str) -> Result<Expr, RabenError> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return Err(RabenError::new(
            ErrorCode::ERR_FORMULA_SYNTAX,
            "empty formula",
        ));
    }
    let mut parser = Parser { tokens, pos: 0 };
    let expr = parser.parse_comparison()?;
    if parser.pos < parser.tokens.len() {
        return Err(RabenError::new(
            ErrorCode::ERR_FORMULA_SYNTAX,
            format!("unexpected trailing tokens in formula: {input}"),
        ));
    }
    Ok(expr)
}

/// Extract all unique referenced cross-sheet qualifiers from a formula string (sorted).
pub fn extract_sheet_dependencies(formula: &str) -> Vec<String> {
    let Ok(expr) = parse_a1_formula(formula) else {
        return Vec::new();
    };
    let mut deps = std::collections::BTreeSet::new();
    collect_sheet_deps(&expr, &mut deps);
    deps.into_iter().collect()
}

fn collect_sheet_deps(expr: &Expr, out: &mut std::collections::BTreeSet<String>) {
    match expr {
        Expr::Cell(c) => {
            if let Some(sh) = &c.sheet {
                out.insert(sh.clone());
            }
        }
        Expr::Range(a, b) => {
            if let Some(sh) = &a.sheet {
                out.insert(sh.clone());
            }
            if let Some(sh) = &b.sheet {
                out.insert(sh.clone());
            }
        }
        Expr::UnaryNeg(inner) | Expr::Percent(inner) => collect_sheet_deps(inner, out),
        Expr::Binary(_, l, r) => {
            collect_sheet_deps(l, out);
            collect_sheet_deps(r, out);
        }
        Expr::FuncCall { args, .. } => {
            for a in args {
                collect_sheet_deps(a, out);
            }
        }
        _ => {}
    }
}

/// Rewrite sheet qualifiers inside a formula string using `mapper` while preserving syntax.
///
/// Used by bidirectional `.xlsx <-> .csv` interop (`Summary!B2` <-> `'Summary.csv'!B2`).
pub fn rewrite_sheet_refs<F>(formula: &str, mut mapper: F) -> Result<String, RabenError>
where
    F: FnMut(&str) -> Option<String>,
{
    let expr = parse_a1_formula(formula)?;
    let prefix = if formula.trim_start().starts_with('=') {
        "="
    } else {
        ""
    };
    Ok(format!("{prefix}{}", format_expr(&expr, &mut mapper)))
}

fn op_precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            1
        }
        BinaryOp::Concat => 2,
        BinaryOp::Add | BinaryOp::Sub => 3,
        BinaryOp::Mul | BinaryOp::Div => 4,
        BinaryOp::Pow => 5,
    }
}

fn format_expr<F>(expr: &Expr, mapper: &mut F) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    format_expr_prec(expr, mapper, 0, false)
}

fn format_expr_prec<F>(expr: &Expr, mapper: &mut F, parent_prec: u8, is_right: bool) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    match expr {
        Expr::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{n:.0}")
            } else {
                format!("{n}")
            }
        }
        Expr::Text(s) => format!("\"{}\"", s.replace('"', "\"\"")),
        Expr::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Expr::ErrorLiteral(e) => e.clone(),
        Expr::EmptyArg => String::new(),
        Expr::StructuredCol(c) => format!("[@{c}]"),
        Expr::Cell(c) => {
            let mut cc = c.clone();
            if let Some(sh) = &c.sheet
                && let Some(mapped) = mapper(sh)
            {
                cc.sheet = Some(mapped);
            }
            cc.to_a1_string()
        }
        Expr::Range(a, b) => {
            let mut ca = a.clone();
            let mut cb = b.clone();
            if let Some(sh) = &a.sheet
                && let Some(mapped) = mapper(sh)
            {
                ca.sheet = Some(mapped.clone());
                if cb.sheet.as_deref() == Some(sh.as_str()) {
                    cb.sheet = Some(mapped);
                }
            }
            let left = ca.to_a1_string();
            let right = if cb.sheet == ca.sheet {
                let mut local = cb.clone();
                local.sheet = None;
                local.to_a1_string()
            } else {
                cb.to_a1_string()
            };
            format!("{left}:{right}")
        }
        Expr::UnaryNeg(inner) => {
            let inner_str = match inner.as_ref() {
                Expr::Binary(..) | Expr::UnaryNeg(_) => {
                    format!("({})", format_expr_prec(inner, mapper, 0, false))
                }
                _ => format_expr_prec(inner, mapper, 6, false),
            };
            format!("-{inner_str}")
        }
        Expr::Percent(inner) => {
            let inner_str = match inner.as_ref() {
                Expr::Binary(..) | Expr::UnaryNeg(_) => {
                    format!("({})", format_expr_prec(inner, mapper, 0, false))
                }
                _ => format_expr_prec(inner, mapper, 7, false),
            };
            format!("{inner_str}%")
        }
        Expr::Binary(op, l, r) => {
            let prec = op_precedence(*op);
            let sym = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Pow => "^",
                BinaryOp::Eq => "=",
                BinaryOp::Ne => "<>",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::Concat => "&",
            };
            let ls = format_expr_prec(l, mapper, prec, false);
            let rs = format_expr_prec(r, mapper, prec, true);
            let body = format!("{ls} {sym} {rs}");
            if prec < parent_prec || (is_right && prec == parent_prec) {
                format!("({body})")
            } else {
                body
            }
        }
        Expr::FuncCall { name, args } => {
            let rendered: Vec<String> = args.iter().map(|a| format_expr(a, mapper)).collect();
            format!("{name}({})", rendered.join(","))
        }
    }
}
