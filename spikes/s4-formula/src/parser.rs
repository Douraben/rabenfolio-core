//! Excel A1 and structured column formula lexer & recursive-descent parser.

use std::fmt;

/// Error returned when a formula cannot be tokenized or parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
}

impl ParseError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

/// Single Excel cell coordinate (0-indexed row & col) with optional sheet prefix.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CellRef {
    pub sheet: Option<String>,
    pub col: u32,
    pub row: u32,
    pub abs_col: bool,
    pub abs_row: bool,
}

impl CellRef {
    pub fn to_a1(&self) -> String {
        format!("{}{}", col_index_to_letters(self.col), self.row + 1)
    }
}

/// Rectangular Excel range coordinate.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RangeRef {
    pub sheet: Option<String>,
    pub start_col: u32,
    pub start_row: u32,
    pub end_col: u32,
    pub end_row: u32,
}

impl RangeRef {
    pub fn normalized(&self) -> Self {
        Self {
            sheet: self.sheet.clone(),
            start_col: self.start_col.min(self.end_col),
            start_row: self.start_row.min(self.end_row),
            end_col: self.start_col.max(self.end_col),
            end_row: self.start_row.max(self.end_row),
        }
    }

    pub fn height(&self) -> u32 {
        let n = self.normalized();
        n.end_row - n.start_row + 1
    }

    pub fn width(&self) -> u32 {
        let n = self.normalized();
        n.end_col - n.start_col + 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Plus,
    Minus,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    ErrorLiteral(String),
    Cell(CellRef),
    Range(RangeRef),
    ColumnRef(String),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    EmptyArg,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(String),
    Ident(String),
    QuotedSheet(String),
    ColumnRef(String),
    LParen,
    RParen,
    Comma,
    Colon,
    Bang,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Amp,
    Percent,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    Eof,
}

/// Convert 0-based column index to Excel letters (`0 -> "A"`, `25 -> "Z"`, `26 -> "AA"`).
pub fn col_index_to_letters(mut col: u32) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push((b'A' + (col % 26) as u8) as char);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

/// Parse Excel column letters (`"A" -> 0`, `"AA" -> 26`).
pub fn col_letters_to_index(letters: &str) -> Option<u32> {
    if letters.is_empty() || !letters.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut idx: u32 = 0;
    for b in letters.bytes() {
        let v = (b.to_ascii_uppercase() - b'A' + 1) as u32;
        idx = idx.checked_mul(26)?.checked_add(v)?;
    }
    idx.checked_sub(1)
}

/// Parse an A1 cell token such as `A1`, `$B$12`, `AA3`.
pub fn parse_a1_cell(raw: &str, sheet: Option<String>) -> Option<CellRef> {
    let bytes = raw.as_bytes();
    let mut i = 0;
    let abs_col = if bytes.get(i) == Some(&b'$') {
        i += 1;
        true
    } else {
        false
    };
    let col_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == col_start {
        return None;
    }
    let abs_row = if bytes.get(i) == Some(&b'$') {
        i += 1;
        true
    } else {
        false
    };
    let row_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == row_start || i != bytes.len() {
        return None;
    }
    let col =
        col_letters_to_index(&raw[col_start..if abs_row { row_start - 1 } else { row_start }])?;
    let row_1based: u32 = raw[row_start..].parse().ok()?;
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

fn tokenize(input: &str) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        match ch {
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
            '!' => {
                tokens.push(Token::Bang);
                i += 1;
            }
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
            '&' => {
                tokens.push(Token::Amp);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            '=' => {
                tokens.push(Token::Eq);
                i += 1;
            }
            '<' => {
                if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token::Lte);
                    i += 2;
                } else if chars.get(i + 1) == Some(&'>') {
                    tokens.push(Token::Neq);
                    i += 2;
                } else {
                    tokens.push(Token::Lt);
                    i += 1;
                }
            }
            '>' => {
                if chars.get(i + 1) == Some(&'=') {
                    tokens.push(Token::Gte);
                    i += 2;
                } else {
                    tokens.push(Token::Gt);
                    i += 1;
                }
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
                    return Err(ParseError::new("unterminated string literal"));
                }
                tokens.push(Token::Text(s));
            }
            '\'' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            s.push('\'');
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
                    return Err(ParseError::new("unterminated quoted sheet identifier"));
                }
                tokens.push(Token::QuotedSheet(s));
            }
            '[' => {
                if chars.get(i + 1) != Some(&'@') {
                    return Err(ParseError::new(
                        "expected structured column reference [@name]",
                    ));
                }
                i += 2;
                let mut name = String::new();
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == ']' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    name.push(chars[i]);
                    i += 1;
                }
                if !closed || name.is_empty() {
                    return Err(ParseError::new("unterminated or empty [@col] reference"));
                }
                tokens.push(Token::ColumnRef(name));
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
                let err_lit: String = chars[start..i].iter().collect();
                let upper = err_lit.to_ascii_uppercase();
                match upper.as_str() {
                    "#REF!" | "#DIV/0!" | "#VALUE!" | "#NAME?" | "#N/A" | "#NUM!" | "#CYCLE!" => {
                        tokens.push(Token::Error(upper));
                    }
                    _ => return Err(ParseError::new(format!("unknown error literal {err_lit}"))),
                }
            }
            c if c.is_ascii_digit()
                || (c == '.' && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit())) =>
            {
                let start = i;
                let mut saw_dot = false;
                while i < chars.len() {
                    let cur = chars[i];
                    if cur.is_ascii_digit() {
                        i += 1;
                    } else if cur == '.' && !saw_dot {
                        saw_dot = true;
                        i += 1;
                    } else if (cur == 'e' || cur == 'E') && i > start {
                        i += 1;
                        if matches!(chars.get(i), Some('+') | Some('-')) {
                            i += 1;
                        }
                    } else {
                        break;
                    }
                }
                let num_str: String = chars[start..i].iter().collect();
                let val = num_str
                    .parse::<f64>()
                    .map_err(|_| ParseError::new(format!("invalid number literal '{num_str}'")))?;
                tokens.push(Token::Number(val));
            }
            c if c.is_ascii_alphabetic() || c == '_' || c == '$' => {
                let start = i;
                i += 1;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '$' | '.'))
                {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                let upper = ident.to_ascii_uppercase();
                if upper == "TRUE" {
                    tokens.push(Token::Bool(true));
                } else if upper == "FALSE" {
                    tokens.push(Token::Bool(false));
                } else {
                    tokens.push(Token::Ident(ident));
                }
            }
            other => {
                return Err(ParseError::new(format!("unexpected character '{other}'")));
            }
        }
    }

    tokens.push(Token::Eof);
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn peek_next(&self) -> &Token {
        self.tokens.get(self.pos + 1).unwrap_or(&Token::Eof)
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn parse_comparison(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_concat()?;
        loop {
            let op = match self.peek() {
                Token::Eq => BinaryOp::Eq,
                Token::Neq => BinaryOp::Neq,
                Token::Lt => BinaryOp::Lt,
                Token::Lte => BinaryOp::Lte,
                Token::Gt => BinaryOp::Gt,
                Token::Gte => BinaryOp::Gte,
                _ => break,
            };
            self.bump();
            let right = self.parse_concat()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_concat(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_additive()?;
        while matches!(self.peek(), Token::Amp) {
            self.bump();
            let right = self.parse_additive()?;
            left = Expr::Binary {
                op: BinaryOp::Concat,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_multiplicative()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.bump();
            let right = self.parse_multiplicative()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_power()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinaryOp::Mul,
                Token::Slash => BinaryOp::Div,
                _ => break,
            };
            self.bump();
            let right = self.parse_power()?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_power(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary()?;
        // Excel exponentiation `^` is left-associative: `2^3^2 == (2^3)^2 == 64`.
        while matches!(self.peek(), Token::Caret) {
            self.bump();
            let right = self.parse_unary()?;
            left = Expr::Binary {
                op: BinaryOp::Pow,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek() {
            Token::Plus => {
                self.bump();
                let inner = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Plus,
                    expr: Box::new(inner),
                })
            }
            Token::Minus => {
                self.bump();
                let inner = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Minus,
                    expr: Box::new(inner),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary()?;
        while matches!(self.peek(), Token::Percent) {
            self.bump();
            expr = Expr::Unary {
                op: UnaryOp::Percent,
                expr: Box::new(expr),
            };
        }
        Ok(expr)
    }

    fn parse_cell_or_range(
        &mut self,
        sheet: Option<String>,
        first_raw: &str,
    ) -> Result<Expr, ParseError> {
        let start = parse_a1_cell(first_raw, sheet.clone())
            .ok_or_else(|| ParseError::new(format!("invalid cell reference '{first_raw}'")))?;
        if matches!(self.peek(), Token::Colon) {
            self.bump();
            let end_raw = match self.bump() {
                Token::Ident(s) => s,
                other => {
                    return Err(ParseError::new(format!(
                        "expected cell ref after ':', got {other:?}"
                    )));
                }
            };
            let end = parse_a1_cell(&end_raw, sheet.clone())
                .ok_or_else(|| ParseError::new(format!("invalid range end cell '{end_raw}'")))?;
            Ok(Expr::Range(RangeRef {
                sheet,
                start_col: start.col,
                start_row: start.row,
                end_col: end.col,
                end_row: end.row,
            }))
        } else {
            Ok(Expr::Cell(start))
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        match self.bump() {
            Token::Number(n) => Ok(Expr::Number(n)),
            Token::Text(s) => Ok(Expr::Text(s)),
            Token::Bool(b) => Ok(Expr::Bool(b)),
            Token::Error(e) => Ok(Expr::ErrorLiteral(e)),
            Token::ColumnRef(name) => Ok(Expr::ColumnRef(name)),
            Token::LParen => {
                let inner = self.parse_comparison()?;
                if !matches!(self.bump(), Token::RParen) {
                    return Err(ParseError::new("expected closing ')'"));
                }
                Ok(inner)
            }
            Token::QuotedSheet(sheet) => {
                if !matches!(self.bump(), Token::Bang) {
                    return Err(ParseError::new("expected '!' after quoted sheet name"));
                }
                let cell_raw = match self.bump() {
                    Token::Ident(s) => s,
                    other => {
                        return Err(ParseError::new(format!(
                            "expected cell reference after '!', got {other:?}"
                        )));
                    }
                };
                self.parse_cell_or_range(Some(sheet), &cell_raw)
            }
            Token::Ident(ident) => {
                if matches!(self.peek(), Token::LParen) {
                    self.bump();
                    let args = self.parse_arg_list()?;
                    Ok(Expr::Call {
                        name: ident.to_ascii_uppercase(),
                        args,
                    })
                } else if matches!(self.peek(), Token::Bang) {
                    self.bump();
                    let cell_raw = match self.bump() {
                        Token::Ident(s) => s,
                        other => {
                            return Err(ParseError::new(format!(
                                "expected cell reference after '{ident}!', got {other:?}"
                            )));
                        }
                    };
                    self.parse_cell_or_range(Some(ident), &cell_raw)
                } else if parse_a1_cell(&ident, None).is_some() {
                    self.parse_cell_or_range(None, &ident)
                } else {
                    if matches!(self.peek_next(), Token::Eof) && ident.is_empty() {
                        return Err(ParseError::new("unexpected empty identifier"));
                    }
                    // Bare unknown identifier evaluates to #NAME? in Excel.
                    Ok(Expr::ErrorLiteral("#NAME?".to_owned()))
                }
            }
            other => Err(ParseError::new(format!("unexpected token {other:?}"))),
        }
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Expr>, ParseError> {
        let mut args = Vec::new();
        if matches!(self.peek(), Token::RParen) {
            self.bump();
            return Ok(args);
        }
        loop {
            if matches!(self.peek(), Token::Comma) {
                args.push(Expr::EmptyArg);
                self.bump();
                continue;
            }
            if matches!(self.peek(), Token::RParen) {
                // Trailing comma means an empty final argument, e.g. IF(TRUE, 1, )
                args.push(Expr::EmptyArg);
                self.bump();
                break;
            }
            args.push(self.parse_comparison()?);
            match self.bump() {
                Token::Comma => continue,
                Token::RParen => break,
                other => {
                    return Err(ParseError::new(format!(
                        "expected ',' or ')' in function arguments, got {other:?}"
                    )));
                }
            }
        }
        Ok(args)
    }
}

/// Parse an Excel formula string (leading `=` is optional).
pub fn parse_formula(input: &str) -> Result<Expr, ParseError> {
    let trimmed = input.trim();
    let body = trimmed.strip_prefix('=').unwrap_or(trimmed).trim();
    if body.is_empty() {
        return Err(ParseError::new("empty formula"));
    }
    let tokens = tokenize(body)?;
    let mut parser = Parser::new(tokens);
    let expr = parser.parse_comparison()?;
    if !matches!(parser.peek(), Token::Eof) {
        return Err(ParseError::new(format!(
            "unexpected trailing token {:?}",
            parser.peek()
        )));
    }
    Ok(expr)
}
