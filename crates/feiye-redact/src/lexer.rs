//! A forgiving reader for content streams.
//!
//! Every byte of the stream ends up either in an operator's span or is dropped, so nothing a
//! stricter parser would skip can slip through unexamined.

use feiye_doc::lopdf::{Dictionary, Object, StringFormat};
use std::ops::Range;

pub struct Op {
    pub name: Vec<u8>,
    pub args: Vec<Object>,
    /// Operands and operator in the source.
    pub span: Range<usize>,
    /// Parameters and data of an inline image.
    pub inline: Option<(Dictionary, Range<usize>)>,
}

const MAX_DEPTH: usize = 32;
/// More operands than any operator takes; older ones are dropped.
const MAX_ARGS: usize = 1024;

pub struct Lexer<'a> {
    src: &'a [u8],
    at: usize,
}

enum Token {
    Value(Object),
    Word(Vec<u8>),
    Close(u8),
}

fn space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}
fn regular(b: u8) -> bool {
    !space(b) && !b"()<>[]{}/%".contains(&b)
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a [u8]) -> Self {
        Lexer { src, at: 0 }
    }
    fn peek(&self) -> Option<u8> {
        self.src.get(self.at).copied()
    }
    fn skip(&mut self) {
        while let Some(b) = self.peek() {
            if b == b'%' {
                while self.peek().is_some_and(|b| b != 10 && b != 13) {
                    self.at += 1;
                }
            } else if space(b) {
                self.at += 1;
            } else {
                break;
            }
        }
    }
    fn word(&mut self) -> &'a [u8] {
        let from = self.at;
        while self.peek().is_some_and(regular) {
            self.at += 1;
        }
        &self.src[from..self.at]
    }

    fn token(&mut self, depth: usize) -> Option<Token> {
        self.skip();
        let b = self.peek()?;
        Some(match b {
            b'/' => {
                self.at += 1;
                Token::Value(Object::Name(unescape(self.word())))
            }
            b'(' => Token::Value(Object::String(self.literal(), StringFormat::Literal)),
            b'<' if self.src.get(self.at + 1) == Some(&b'<') => {
                self.at += 2;
                Token::Value(Object::Dictionary(self.dictionary(depth)))
            }
            b'<' => Token::Value(Object::String(self.hex(), StringFormat::Hexadecimal)),
            b'>' if self.src.get(self.at + 1) == Some(&b'>') => {
                self.at += 2;
                Token::Close(b'>')
            }
            b'[' => {
                self.at += 1;
                let mut items = vec![];
                loop {
                    match self.nested(depth) {
                        Some(Token::Value(v)) => items.push(v),
                        // An operator inside an array: the bracket was never closed.
                        Some(Token::Word(w)) => {
                            self.at -= w.len();
                            break;
                        }
                        Some(Token::Close(b']')) | None => break,
                        Some(Token::Close(_)) => {}
                    }
                }
                Token::Value(Object::Array(items))
            }
            b'>' | b']' | b'{' | b'}' | b')' => {
                self.at += 1;
                Token::Close(b)
            }
            _ => {
                let w = self.word();
                match number(w) {
                    Some(n) => Token::Value(n),
                    None => match w {
                        b"true" => Token::Value(true.into()),
                        b"false" => Token::Value(false.into()),
                        b"null" => Token::Value(Object::Null),
                        _ => Token::Word(w.to_vec()),
                    },
                }
            }
        })
    }

    fn nested(&mut self, depth: usize) -> Option<Token> {
        if depth >= MAX_DEPTH {
            self.at = self.src.len();
            return None;
        }
        self.token(depth + 1)
    }

    fn dictionary(&mut self, depth: usize) -> Dictionary {
        let mut d = Dictionary::new();
        let mut key: Option<Vec<u8>> = None;
        while let Some(t) = self.nested(depth) {
            match (t, key.take()) {
                (Token::Close(b'>'), _) => break,
                (Token::Value(v), Some(k)) => d.set(k, v),
                (Token::Value(Object::Name(n)), None) => key = Some(n),
                _ => {}
            }
        }
        d
    }

    fn literal(&mut self) -> Vec<u8> {
        self.at += 1;
        let (mut out, mut depth) = (vec![], 1);
        while let Some(b) = self.peek() {
            self.at += 1;
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'\\' => {
                    let Some(e) = self.peek() else { break };
                    self.at += 1;
                    match e {
                        b'n' => out.push(10),
                        b'r' => out.push(13),
                        b't' => out.push(9),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => v = v * 8 + (d - b'0') as u32,
                                    _ => break,
                                }
                                self.at += 1;
                            }
                            out.push(v as u8);
                        }
                        13 => {
                            if self.peek() == Some(10) {
                                self.at += 1;
                            }
                        }
                        10 => {}
                        e => out.push(e),
                    }
                    continue;
                }
                13 => {
                    if self.peek() == Some(10) {
                        self.at += 1;
                    }
                    out.push(10);
                    continue;
                }
                _ => {}
            }
            out.push(b);
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        self.at += 1;
        let mut digits = vec![];
        while let Some(b) = self.peek() {
            self.at += 1;
            if b == b'>' {
                break;
            }
            digits.extend((b as char).to_digit(16));
        }
        digits.chunks(2).map(|c| (c[0] * 16 + c.get(1).unwrap_or(&0)) as u8).collect()
    }

    fn inline_image(&mut self) -> (Dictionary, Range<usize>) {
        let mut d = Dictionary::new();
        let mut key: Option<Vec<u8>> = None;
        while let Some(t) = self.token(0) {
            match (t, key.take()) {
                (Token::Word(w), _) if w == b"ID" => break,
                (Token::Value(v), Some(k)) => d.set(k, v),
                (Token::Value(Object::Name(n)), None) => key = Some(n),
                _ => {}
            }
        }
        // One white-space byte separates ID from the data.
        self.at = (self.at + 1).min(self.src.len());
        let from = self.at;
        let ends = |i: usize| {
            let rest = &self.src[i..];
            rest.starts_with(b"EI")
                && (i == from || space(self.src[i - 1]))
                && rest.get(2).is_none_or(|b| space(*b))
                // Image data can contain "EI" by chance, but is rarely followed by plain text.
                && rest[2..].iter().take(12).all(|b| space(*b) || (32..127).contains(b))
        };
        let end = (from..self.src.len()).find(|&i| ends(i)).unwrap_or(self.src.len());
        self.at = (end + 2).min(self.src.len());
        (d, from..end)
    }
}

impl Iterator for Lexer<'_> {
    type Item = Op;
    fn next(&mut self) -> Option<Op> {
        self.skip();
        let start = self.at;
        let mut args: Vec<Object> = vec![];
        loop {
            match self.token(0)? {
                Token::Value(v) => {
                    if args.len() == MAX_ARGS {
                        args.remove(0);
                    }
                    args.push(v);
                }
                Token::Close(_) => {}
                Token::Word(name) => {
                    let inline = (name == b"BI").then(|| self.inline_image());
                    return Some(Op { name, args, span: start..self.at, inline });
                }
            }
        }
    }
}

fn unescape(w: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(w.len());
    let mut i = 0;
    while i < w.len() {
        let digit = |j: usize| w.get(j).and_then(|b| (*b as char).to_digit(16));
        if let (b'#', Some(a), Some(b)) = (w[i], digit(i + 1), digit(i + 2)) {
            out.push((a * 16 + b) as u8);
            i += 3;
        } else {
            out.push(w[i]);
            i += 1;
        }
    }
    out
}

fn number(w: &[u8]) -> Option<Object> {
    if !matches!(w.first()?, b'0'..=b'9' | b'+' | b'-' | b'.') {
        return None;
    }
    let s = std::str::from_utf8(w).ok()?;
    if let Ok(i) = s.parse::<i64>() {
        return Some(i.into());
    }
    // Seen in the wild: "--5", "1.2-3".
    let sign = if s.starts_with('-') { -1.0 } else { 1.0 };
    let t = s.trim_start_matches(['-', '+']);
    let t = t.split('-').next().unwrap_or_default();
    if !t.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    Some(Object::Real(sign * t.parse::<f64>().unwrap_or(0.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_garbage_and_finds_every_operator() {
        let src = b"q 1 0 0 1 --5 .5 cm ] ) (a\\(b\\051(c)\\101) Tj [ (x) -20 <4 1> ( Tj\nBI /W 2 /H 1 /BPC 8 /CS /G ID \xffEI\nEI Q";
        let ops: Vec<Op> = Lexer::new(src).collect();
        let names: Vec<_> = ops.iter().map(|o| String::from_utf8_lossy(&o.name).to_string()).collect();
        assert_eq!(names[..3], ["q", "cm", "Tj"]);
        assert_eq!(ops[2].args[0].as_str().unwrap(), b"a(b)(c)A");
        let ops: Vec<Op> = Lexer::new(b"BI /W 2 /H 1 /BPC 8 /CS /G ID \xffE\nEI Q").collect();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].inline.as_ref().unwrap().1.len(), 3);
    }
}
