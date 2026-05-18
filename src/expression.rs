use crate::CellRef;
use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

pub const ROWS: usize = 100;
pub const COLS: usize = 26;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Expression {
    Number(f64),
    Text(String),
    Ref(CellRef),
    Add(Box<Expression>, Box<Expression>),
    Sub(Box<Expression>, Box<Expression>),
    Mul(Box<Expression>, Box<Expression>),
    Div(Box<Expression>, Box<Expression>),
    Sum(CellRef, CellRef),
}

pub fn parse_value(text: &str) -> Result<Expression, String> {
    let trimmed = text.trim();
    if let Some(formula) = trimmed.strip_prefix('=') {
        ExpressionParser::new(formula).parse()
    } else if trimmed.is_empty() {
        Ok(Expression::Text(String::new()))
    } else if let Ok(number) = trimmed.parse::<f64>() {
        Ok(Expression::Number(number))
    } else {
        Ok(Expression::Text(trimmed.to_owned()))
    }
}

pub fn dependencies(expression: &Expression) -> SmallVec<[CellRef; 8]> {
    let mut deps = SmallVec::new();
    collect_deps_into(expression, &mut deps);
    deps.sort();
    deps.dedup();
    deps
}

pub fn evaluate_cell<F>(
    cell: CellRef,
    expression_for: F,
    visiting: &mut FxHashSet<CellRef>,
) -> Result<f64, String>
where
    F: Fn(CellRef) -> Result<Expression, String> + Copy,
{
    if !visiting.insert(cell) {
        return Err("CYCLE".to_owned());
    }
    let expression = expression_for(cell)?;
    let value = evaluate_expression(&expression, expression_for, visiting);
    visiting.remove(&cell);
    value
}

pub fn evaluate_expression<F>(
    expression: &Expression,
    expression_for: F,
    visiting: &mut FxHashSet<CellRef>,
) -> Result<f64, String>
where
    F: Fn(CellRef) -> Result<Expression, String> + Copy,
{
    match expression {
        Expression::Number(value) => Ok(*value),
        Expression::Text(text) if text.is_empty() => Ok(0.0),
        Expression::Text(_) => Err("VALUE".to_owned()),
        Expression::Ref(cell) => evaluate_cell(*cell, expression_for, visiting),
        Expression::Add(left, right) => Ok(evaluate_expression(left, expression_for, visiting)?
            + evaluate_expression(right, expression_for, visiting)?),
        Expression::Sub(left, right) => Ok(evaluate_expression(left, expression_for, visiting)?
            - evaluate_expression(right, expression_for, visiting)?),
        Expression::Mul(left, right) => Ok(evaluate_expression(left, expression_for, visiting)?
            * evaluate_expression(right, expression_for, visiting)?),
        Expression::Div(left, right) => Ok(evaluate_expression(left, expression_for, visiting)?
            / evaluate_expression(right, expression_for, visiting)?),
        Expression::Sum(start, end) => {
            let row_min = start.row.min(end.row);
            let row_max = start.row.max(end.row);
            let col_min = start.col.min(end.col);
            let col_max = start.col.max(end.col);
            let mut total = 0.0;
            for row in row_min..=row_max {
                for col in col_min..=col_max {
                    total += evaluate_cell(CellRef::new(row, col), expression_for, visiting)?;
                }
            }
            Ok(total)
        }
    }
}

fn collect_deps_into(expression: &Expression, deps: &mut SmallVec<[CellRef; 8]>) {
    match expression {
        Expression::Ref(cell) => deps.push(*cell),
        Expression::Add(left, right)
        | Expression::Sub(left, right)
        | Expression::Mul(left, right)
        | Expression::Div(left, right) => {
            collect_deps_into(left, deps);
            collect_deps_into(right, deps);
        }
        Expression::Sum(start, end) => {
            for row in start.row.min(end.row)..=start.row.max(end.row) {
                for col in start.col.min(end.col)..=start.col.max(end.col) {
                    deps.push(CellRef::new(row, col));
                }
            }
        }
        Expression::Number(_) | Expression::Text(_) => {}
    }
}

struct ExpressionParser<'a> {
    chars: Vec<char>,
    pos: usize,
    _src: &'a str,
}

impl<'a> ExpressionParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            _src: src,
        }
    }

    fn parse(mut self) -> Result<Expression, String> {
        let expr = self.parse_expr()?;
        self.skip_ws();
        if self.pos == self.chars.len() {
            Ok(expr)
        } else {
            Err("PARSE".to_owned())
        }
    }

    fn parse_expr(&mut self) -> Result<Expression, String> {
        let mut left = self.parse_term()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('+') => {
                    self.pos += 1;
                    left = Expression::Add(Box::new(left), Box::new(self.parse_term()?));
                }
                Some('-') => {
                    self.pos += 1;
                    left = Expression::Sub(Box::new(left), Box::new(self.parse_term()?));
                }
                _ => return Ok(left),
            }
        }
    }

    fn parse_term(&mut self) -> Result<Expression, String> {
        let mut left = self.parse_factor()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('*') => {
                    self.pos += 1;
                    left = Expression::Mul(Box::new(left), Box::new(self.parse_factor()?));
                }
                Some('/') => {
                    self.pos += 1;
                    left = Expression::Div(Box::new(left), Box::new(self.parse_factor()?));
                }
                _ => return Ok(left),
            }
        }
    }

    fn parse_factor(&mut self) -> Result<Expression, String> {
        self.skip_ws();
        match self.peek() {
            Some('(') => {
                self.pos += 1;
                let expr = self.parse_expr()?;
                self.expect(')')?;
                Ok(expr)
            }
            Some(ch) if ch.is_ascii_digit() => self.parse_number(),
            Some(ch) if ch.is_ascii_alphabetic() => self.parse_ident_or_call(),
            _ => Err("PARSE".to_owned()),
        }
    }

    fn parse_number(&mut self) -> Result<Expression, String> {
        let start = self.pos;
        while matches!(self.peek(), Some(ch) if ch.is_ascii_digit() || ch == '.') {
            self.pos += 1;
        }
        self.chars[start..self.pos]
            .iter()
            .collect::<String>()
            .parse::<f64>()
            .map(Expression::Number)
            .map_err(|_| "NUMBER".to_owned())
    }

    fn parse_ident_or_call(&mut self) -> Result<Expression, String> {
        let ident = self.parse_word();
        self.skip_ws();
        if ident.eq_ignore_ascii_case("sum") && self.peek() == Some('(') {
            self.pos += 1;
            let start_word = self.parse_word();
            let start = self.parse_cell_ref(&start_word)?;
            self.expect(':')?;
            let end_word = self.parse_word();
            let end = self.parse_cell_ref(&end_word)?;
            self.expect(')')?;
            return Ok(Expression::Sum(start, end));
        }
        self.parse_cell_ref(&ident).map(Expression::Ref)
    }

    fn parse_word(&mut self) -> String {
        let start = self.pos;
        while matches!(self.peek(), Some(ch) if ch.is_ascii_alphanumeric() || ch == '_') {
            self.pos += 1;
        }
        self.chars[start..self.pos].iter().collect()
    }

    fn parse_cell_ref(&self, word: &str) -> Result<CellRef, String> {
        let mut letters = String::new();
        let mut digits = String::new();
        for ch in word.chars() {
            if ch.is_ascii_alphabetic() && digits.is_empty() {
                letters.push(ch.to_ascii_uppercase());
            } else if ch.is_ascii_digit() {
                digits.push(ch);
            } else {
                return Err("REF".to_owned());
            }
        }
        if letters.len() != 1 || digits.is_empty() {
            return Err("REF".to_owned());
        }
        let col = (letters.as_bytes()[0] - b'A') as usize;
        let row = digits.parse::<usize>().map_err(|_| "REF".to_owned())?;
        if row >= ROWS || col >= COLS {
            return Err("REF".to_owned());
        }
        Ok(CellRef::new(row, col))
    }

    fn expect(&mut self, expected: char) -> Result<(), String> {
        self.skip_ws();
        if self.peek() == Some(expected) {
            self.pos += 1;
            Ok(())
        } else {
            Err("PARSE".to_owned())
        }
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(ch) if ch.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }
}
