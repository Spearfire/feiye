//! Splits a content stream into operators that remember where they came from.
//!
//! Edits replace byte ranges and leave everything else exactly as it was. Decoding and
//! re-encoding a whole stream would lose whatever a parser stumbles over, and real files
//! contain plenty of that.

use lopdf::{Dictionary, Object, StringFormat};

#[derive(Debug, Clone)]
pub struct Op {
    /// Operator name; `BI` stands for a complete inline image with its dictionary as operand.
    pub name: Vec<u8>,
    pub args: Vec<Object>,
    pub start: usize,
    pub end: usize,
}

impl Op {
    pub fn num(&self, i: usize) -> f64 {
        self.args.get(i).and_then(feiye_doc::structure::number).unwrap_or(0.0)
    }
    pub fn nums(&self) -> Vec<f64> {
        self.args.iter().filter_map(feiye_doc::structure::number).collect()
    }
    pub fn name_arg(&self, i: usize) -> Option<&[u8]> {
        self.args.get(i)?.as_name().ok()
    }
}

const MAX_NESTING: u32 = 32;
/// More operands than any operator takes means garbage; keep memory bounded.
const MAX_ARGS: usize = 64;

struct Lexer<'a> {
    b: &'a [u8],
    at: usize,
}

enum Token {
    Value(Object),
    Word(Vec<u8>),
    /// `]`, `>>` or a stray delimiter.
    Close,
    End,
}

fn is_space(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn is_delimiter(c: u8) -> bool {
    b"()<>[]{}/%".contains(&c)
}

pub fn parse(b: &[u8]) -> Vec<Op> {
    let mut x = Lexer { b, at: 0 };
    let mut ops = vec![];
    let mut args = vec![];
    let mut start = None;
    loop {
        x.skip();
        let from = x.at;
        match x.token(0) {
            Token::End => return ops,
            Token::Close => {}
            Token::Value(v) => {
                start.get_or_insert(from);
                if args.len() < MAX_ARGS {
                    args.push(v);
                }
            }
            Token::Word(name) => {
                let start = start.take().unwrap_or(from);
                let mut args = std::mem::take(&mut args);
                if name == b"BI" {
                    args = vec![Object::Dictionary(x.inline_image())];
                }
                ops.push(Op { name, args, start, end: x.at });
            }
        }
    }
}

/// How many `q` are missing in front, and how many are still open at the end.
pub fn balance(b: &[u8]) -> (usize, usize) {
    let (mut missing, mut open) = (0, 0);
    for op in parse(b) {
        match op.name.as_slice() {
            b"q" => open += 1,
            b"Q" if open == 0 => missing += 1,
            b"Q" => open -= 1,
            _ => {}
        }
    }
    (missing, open)
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.b.get(self.at + ahead).copied()
    }
    fn skip(&mut self) {
        while let Some(c) = self.peek(0) {
            if c == b'%' {
                while self.peek(0).is_some_and(|c| c != b'\n' && c != b'\r') {
                    self.at += 1;
                }
            } else if is_space(c) {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn token(&mut self, depth: u32) -> Token {
        self.skip();
        let Some(c) = self.peek(0) else { return Token::End };
        match c {
            b'/' => Token::Value(self.name()),
            b'(' => Token::Value(self.literal()),
            b'<' if self.peek(1) == Some(b'<') => {
                self.at += 2;
                Token::Value(Object::Dictionary(self.dictionary(depth)))
            }
            b'<' => Token::Value(self.hex()),
            b'[' => {
                self.at += 1;
                let mut a = vec![];
                loop {
                    match self.nested(depth) {
                        Token::Value(v) => a.push(v),
                        // Operators inside an array: the closing bracket is missing.
                        Token::Word(_) => {}
                        Token::Close | Token::End => return Token::Value(Object::Array(a)),
                    }
                }
            }
            b'>' if self.peek(1) == Some(b'>') => {
                self.at += 2;
                Token::Close
            }
            b']' | b'>' | b')' | b'{' | b'}' => {
                self.at += 1;
                Token::Close
            }
            b'0'..=b'9' | b'+' | b'-' | b'.' => Token::Value(self.number()),
            _ => {
                let from = self.at;
                while self.peek(0).is_some_and(|c| !is_space(c) && !is_delimiter(c)) {
                    self.at += 1;
                }
                match &self.b[from..self.at] {
                    b"true" => Token::Value(Object::Boolean(true)),
                    b"false" => Token::Value(Object::Boolean(false)),
                    b"null" => Token::Value(Object::Null),
                    w => Token::Word(w.to_vec()),
                }
            }
        }
    }
    fn nested(&mut self, depth: u32) -> Token {
        if depth >= MAX_NESTING {
            self.at += 1;
            return if self.at >= self.b.len() { Token::End } else { Token::Close };
        }
        self.token(depth + 1)
    }

    fn name(&mut self) -> Object {
        self.at += 1;
        let mut out = vec![];
        while let Some(c) = self.peek(0).filter(|c| !is_space(*c) && !is_delimiter(*c)) {
            self.at += 1;
            let hex = |c: Option<u8>| c.and_then(|c| (c as char).to_digit(16));
            match (c, hex(self.peek(0)), hex(self.peek(1))) {
                (b'#', Some(a), Some(b)) => {
                    out.push((a * 16 + b) as u8);
                    self.at += 2;
                }
                _ => out.push(c),
            }
        }
        Object::Name(out)
    }

    fn number(&mut self) -> Object {
        let from = self.at;
        self.at += 1;
        // A sign inside a number ("0.0-5") ends up ignored, as other readers do.
        while self.peek(0).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-')) {
            self.at += 1;
        }
        let raw = std::str::from_utf8(&self.b[from..self.at]).unwrap_or_default();
        if let Ok(i) = raw.parse::<i64>() {
            return Object::Integer(i);
        }
        let negative = raw.starts_with('-');
        let body = raw.trim_start_matches(['-', '+']);
        let body = body.split('-').next().unwrap_or_default();
        let mut parts = body.splitn(3, '.');
        let text = format!("{}.{}", parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        let v: f64 = format!("0{text}0").parse().unwrap_or(0.0);
        Object::Real(if negative { -v } else { v })
    }

    fn literal(&mut self) -> Object {
        self.at += 1;
        let mut out = vec![];
        let mut depth = 1;
        while let Some(c) = self.peek(0) {
            self.at += 1;
            match c {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'\r' => {
                    if self.peek(0) == Some(b'\n') {
                        self.at += 1;
                    }
                    out.push(b'\n');
                    continue;
                }
                b'\\' => {
                    let Some(e) = self.peek(0) else { break };
                    self.at += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\n' => {}
                        b'\r' => {
                            if self.peek(0) == Some(b'\n') {
                                self.at += 1;
                            }
                        }
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                let Some(d @ b'0'..=b'7') = self.peek(0) else { break };
                                v = v * 8 + (d - b'0') as u32;
                                self.at += 1;
                            }
                            out.push(v as u8);
                        }
                        e => out.push(e),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(c);
        }
        Object::String(out, StringFormat::Literal)
    }

    fn hex(&mut self) -> Object {
        self.at += 1;
        let mut digits = vec![];
        while let Some(c) = self.peek(0) {
            self.at += 1;
            if c == b'>' {
                break;
            }
            digits.extend((c as char).to_digit(16));
        }
        if digits.len() % 2 == 1 {
            digits.push(0);
        }
        Object::String(digits.chunks(2).map(|d| (d[0] * 16 + d[1]) as u8).collect(), StringFormat::Hexadecimal)
    }

    fn dictionary(&mut self, depth: u32) -> Dictionary {
        let mut d = Dictionary::new();
        let mut key: Option<Vec<u8>> = None;
        loop {
            match self.nested(depth) {
                Token::Close | Token::End => return d,
                Token::Word(_) => {}
                Token::Value(v) => match (key.take(), v) {
                    (None, Object::Name(n)) => key = Some(n),
                    (None, _) => {}
                    (Some(k), v) => d.set(k, v),
                },
            }
        }
    }

    /// After `BI`: the dictionary, then data up to and including `EI`.
    fn inline_image(&mut self) -> Dictionary {
        let mut d = Dictionary::new();
        let mut key: Option<Vec<u8>> = None;
        loop {
            match self.token(1) {
                Token::Value(v) => match (key.take(), v) {
                    (None, Object::Name(n)) => key = Some(n),
                    (None, _) => {}
                    (Some(k), v) => d.set(k, v),
                },
                Token::Word(w) if w == b"ID" => break,
                Token::Word(_) | Token::Close => {}
                Token::End => return d,
            }
        }
        // One white-space byte separates ID from the data.
        self.at += 1;
        let data = self.at.min(self.b.len());
        self.at = data + raw_length(&d).filter(|n| data + n <= self.b.len()).unwrap_or(0);
        while self.at < self.b.len() {
            let rest = &self.b[self.at..];
            let after = |n: usize| rest.get(n).is_none_or(|c| is_space(*c));
            let boundary = self.at == data || is_space(self.b[self.at - 1]) || raw_length(&d).is_some();
            if boundary && rest.starts_with(b"EI") && after(2) && plausible(&rest[2..]) {
                self.at += 2;
                return d;
            }
            self.at += 1;
        }
        d
    }
}

/// `EI` can occur inside binary data; real content after it is printable.
fn plausible(rest: &[u8]) -> bool {
    rest.iter().take(12).all(|c| is_space(*c) && *c != 0 || (0x20..0x7F).contains(c))
}

/// Exact data size of an unfiltered inline image.
fn raw_length(d: &Dictionary) -> Option<usize> {
    let get = |a: &str, b: &str| d.get(a.as_bytes()).or_else(|_| d.get(b.as_bytes())).ok();
    if get("F", "Filter").is_some() {
        return None;
    }
    let n = |a, b| get(a, b).and_then(feiye_doc::structure::number).map(|v| v.max(0.0) as usize);
    let mask = matches!(get("IM", "ImageMask"), Some(Object::Boolean(true)));
    let bits = if mask { 1 } else { n("BPC", "BitsPerComponent")? };
    let components = match get("CS", "ColorSpace") {
        _ if mask => 1,
        Some(Object::Name(n)) => match n.as_slice() {
            b"G" | b"DeviceGray" | b"CalGray" => 1,
            b"RGB" | b"DeviceRGB" | b"CalRGB" => 3,
            b"CMYK" | b"DeviceCMYK" => 4,
            _ => return None,
        },
        Some(Object::Array(_)) => 1,
        _ => return None,
    };
    let row = n("W", "Width")?.checked_mul(bits)?.checked_mul(components)?.div_ceil(8);
    row.checked_mul(n("H", "Height")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(b: &[u8]) -> Vec<String> {
        parse(b).iter().map(|o| String::from_utf8_lossy(&o.name).into_owned()).collect()
    }

    #[test]
    fn spans_cover_operands_and_odd_syntax_survives() {
        let b = b"q % note (\n1 0 0 1 -.5 +7. cm /A#20b Do [(a\\)\\051) -12 <4 1>]TJ\n) garbage Q";
        let ops = parse(b);
        assert_eq!(names(b), ["q", "cm", "Do", "TJ", "garbage", "Q"]);
        assert_eq!(&b[ops[2].start..ops[2].end], b"/A#20b Do");
        assert_eq!(ops[1].nums(), [1.0, 0.0, 0.0, 1.0, -0.5, 7.0]);
        assert_eq!(ops[2].name_arg(0), Some(&b"A b"[..]));
        let Object::Array(a) = &ops[3].args[0] else { panic!() };
        assert_eq!(a[0].as_str().unwrap(), b"a))");
        assert_eq!(a[2].as_str().unwrap(), b"A");
    }

    #[test]
    fn inline_images_may_contain_ei() {
        let b = b"q BI /W 4 /H 2 /BPC 8 /CS /G ID a EI b c EI Q BI /F /Fl ID \x01 EI \x80\x81 EI\nS";
        assert_eq!(names(b), ["q", "BI", "Q", "BI", "S"]);
    }

    #[test]
    fn hostile_nesting_and_truncation_end() {
        parse(&b"[".repeat(100_000));
        parse(&b"<<".repeat(100_000));
        parse(b"BI /W 1");
        parse(b"(abc");
        parse(b"BT /F1 12 Tf (x");
        assert_eq!(balance(b"Q Q q q Q q"), (2, 2));
    }
}
