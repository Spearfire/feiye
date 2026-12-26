//! Calculations: `AFSimple_Calculate` and Acrobat's simplified field notation.

use crate::format::number_of;
use crate::model::{Calculate, Op};
use crate::tree::Node;
use feiye_core::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    Field(String),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
}

const MAX_DEPTH: u32 = 64;
/// Also bounds how deep a long chain of operators can nest.
const MAX_LENGTH: usize = 4000;

impl Expr {
    /// Names containing spaces or operators are written with backslashes: `unit\ price * qty`.
    pub fn parse(s: &str) -> Result<Expr> {
        let mut p = Parser { c: s.chars().collect(), i: 0 };
        if p.c.len() > MAX_LENGTH {
            return Err(p.error("it is too long"));
        }
        let e = p.sum(0)?;
        match p.peek() {
            None => Ok(e),
            Some(c) => Err(p.error(&format!("“{c}” was not expected here"))),
        }
    }

    pub fn eval(&self, value: &impl Fn(&str) -> f64) -> f64 {
        match self {
            Expr::Num(n) => *n,
            Expr::Field(f) => value(f),
            Expr::Neg(e) => -e.eval(value),
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval(value), b.eval(value));
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    _ => a / b,
                }
            }
        }
    }

    pub fn fields(&self) -> Vec<&str> {
        match self {
            Expr::Num(_) => vec![],
            Expr::Field(f) => vec![f],
            Expr::Neg(e) => e.fields(),
            Expr::Bin(_, a, b) => [a.fields(), b.fields()].concat(),
        }
    }

    /// The equivalent script, for viewers that run scripts instead of reading the notation.
    pub fn to_js(&self, quote: &impl Fn(&str) -> String) -> String {
        match self {
            Expr::Num(n) => n.to_string(),
            Expr::Field(f) => format!("AFMakeNumber(getField({}).value)", quote(f)),
            Expr::Neg(e) => format!("(-{})", e.to_js(quote)),
            Expr::Bin(op, a, b) => format!("({}{op}{})", a.to_js(quote), b.to_js(quote)),
        }
    }

    pub fn rename(&mut self, f: &impl Fn(&str) -> Option<String>) {
        match self {
            Expr::Num(_) => {}
            Expr::Field(n) => {
                if let Some(new) = f(n) {
                    *n = new;
                }
            }
            Expr::Neg(e) => e.rename(f),
            Expr::Bin(_, a, b) => {
                a.rename(f);
                b.rename(f);
            }
        }
    }
}

/// Back to the notation. Only as many brackets as needed.
impl std::fmt::Display for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let level = |e: &Expr| match e {
            Expr::Bin('+' | '-', ..) => 1,
            Expr::Bin(..) => 2,
            Expr::Neg(_) => 3,
            _ => 4,
        };
        let part = |e: &Expr, min: u8| if level(e) < min { format!("({e})") } else { e.to_string() };
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Field(name) => {
                name.chars().try_for_each(|c| if is_name(c) { write!(f, "{c}") } else { write!(f, "\\{c}") })
            }
            Expr::Neg(e) => write!(f, "-{}", part(e, 3)),
            Expr::Bin(op, a, b) => {
                let l = level(self);
                write!(f, "{} {op} {}", part(a, l), part(b, l + 1))
            }
        }
    }
}

fn is_name(c: char) -> bool {
    !c.is_whitespace() && !"+-*/()\\,\"".contains(c)
}

struct Parser {
    c: Vec<char>,
    i: usize,
}

impl Parser {
    fn error(&self, what: &str) -> Error {
        Error::Invalid(format!(
            "This calculation cannot be read: {what}. Use field names, numbers and + - * / ( ). \
             Put \\ before spaces and symbols inside a field name."
        ))
    }
    fn peek(&mut self) -> Option<char> {
        while self.c.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
        self.c.get(self.i).copied()
    }
    fn chain(&mut self, ops: &str, depth: u32, next: fn(&mut Self, u32) -> Result<Expr>) -> Result<Expr> {
        let mut left = next(self, depth)?;
        while let Some(op) = self.peek().filter(|c| ops.contains(*c)) {
            self.i += 1;
            left = Expr::Bin(op, Box::new(left), Box::new(next(self, depth)?));
        }
        Ok(left)
    }
    fn sum(&mut self, depth: u32) -> Result<Expr> {
        self.chain("+-", depth, |p, d| p.chain("*/", d, Self::atom))
    }
    fn atom(&mut self, depth: u32) -> Result<Expr> {
        if depth > MAX_DEPTH {
            return Err(self.error("it is nested too deeply"));
        }
        match self.peek() {
            None => Err(self.error("something is missing at the end")),
            Some('-') => {
                self.i += 1;
                Ok(Expr::Neg(Box::new(self.atom(depth + 1)?)))
            }
            Some('+') => {
                self.i += 1;
                self.atom(depth + 1)
            }
            Some('(') => {
                self.i += 1;
                let e = self.sum(depth + 1)?;
                if self.peek() != Some(')') {
                    return Err(self.error("a closing bracket is missing"));
                }
                self.i += 1;
                Ok(e)
            }
            Some(_) => {
                let (mut name, mut escaped) = (String::new(), false);
                while let Some(&c) = self.c.get(self.i) {
                    match self.c.get(self.i + 1) {
                        Some(&n) if c == '\\' => {
                            name.push(n);
                            escaped = true;
                            self.i += 2;
                        }
                        _ if is_name(c) => {
                            name.push(c);
                            self.i += 1;
                        }
                        _ => break,
                    }
                }
                if name.is_empty() {
                    return Err(self.error(&format!("“{}” was not expected here", self.c[self.i])));
                }
                let number = name.starts_with(|c: char| c.is_ascii_digit() || c == '.');
                Ok(match name.parse::<f64>() {
                    Ok(n) if number && !escaped => Expr::Num(n),
                    _ => Expr::Field(name),
                })
            }
        }
    }
}

/// Whether naming `wanted` in a calculation covers the field `name`.
pub fn covers(wanted: &str, name: &str) -> bool {
    name.strip_prefix(wanted).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

pub fn inputs(c: &Calculate) -> Vec<String> {
    match c {
        Calculate::Simple { fields, .. } => fields.clone(),
        Calculate::Expr { expr } => {
            Expr::parse(expr).map(|e| e.fields().into_iter().map(Into::into).collect()).unwrap_or_default()
        }
    }
}

/// The new value of a calculated field. Blank and non-numeric inputs count as 0, as in Acrobat;
/// a result that is not a number (division by zero) leaves the field blank.
pub fn evaluate(c: &Calculate, nodes: &[Node]) -> String {
    let result = match c {
        Calculate::Simple { op, fields } => {
            let values: Vec<f64> = fields
                .iter()
                .flat_map(|f| nodes.iter().filter(move |n| covers(f, &n.name)))
                .map(numeric)
                .collect();
            if values.is_empty() {
                0.0
            } else {
                match op {
                    Op::Sum => values.iter().sum(),
                    Op::Product => values.iter().product(),
                    Op::Average => values.iter().sum::<f64>() / values.len() as f64,
                    Op::Min => values.iter().copied().fold(f64::INFINITY, f64::min),
                    Op::Max => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                }
            }
        }
        Calculate::Expr { expr } => match Expr::parse(expr) {
            Ok(e) => e.eval(&|name| nodes.iter().find(|n| n.name == name).map_or(0.0, numeric)),
            Err(_) => return String::new(),
        },
    };
    if !result.is_finite() {
        return String::new();
    }
    let rounded = (result * 1e6).round() / 1e6;
    // Too large to round this way: keep the value itself.
    let v = if rounded.is_finite() { rounded } else { result };
    if v == 0.0 { "0".into() } else { v.to_string() }
}

fn numeric(n: &Node) -> f64 {
    let v = n.current();
    number_of(v.parts().first().copied().unwrap_or("")).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notation() {
        let v = |s: &str| if s == "unit price" { 2.5 } else if s == "a.b" { 4.0 } else { 0.0 };
        for (s, want) in [
            ("unit\\ price * a.b + 1", 11.0),
            ("1 - 2 - 3", -4.0),
            ("2 * (3 + a.b) / -7", -2.0),
            ("-a.b*2", -8.0),
            (".5 + 1", 1.5),
        ] {
            let e = Expr::parse(s).unwrap();
            assert_eq!(e.eval(&v), want, "{s}");
            assert_eq!(Expr::parse(&e.to_string()).unwrap(), e, "{e}");
        }
        for bad in ["", "1 +", "(a", "a b", "*2", "a,b"] {
            assert!(Expr::parse(bad).is_err(), "{bad}");
        }
        assert!(Expr::parse(&"(".repeat(100_000)).is_err());
        assert!(Expr::parse(&"-".repeat(100_000)).is_err());
    }
}
