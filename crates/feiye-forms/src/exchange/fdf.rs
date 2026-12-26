//! FDF (ISO 32000 §12.7.8). The syntax is PDF's, but files rarely have a cross-reference
//! table, so objects are found by scanning.

use super::{nest, Entry, Tree};
use crate::model::FieldValue;
use feiye_core::{Error, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Object, ObjectId, StringFormat, Writer};
use feiye_doc::text;
use std::collections::BTreeMap;

pub fn write(entries: &[Entry], source: &str) -> Vec<u8> {
    fn go(level: &[(&str, Tree)]) -> Vec<Object> {
        let one = |(name, t): &(&str, Tree)| {
            let mut d = dictionary! { "T" => text::string(name) };
            match t {
                Tree::Group(g) => d.set("Kids", go(g)),
                Tree::Leaf(e) => {
                    let v = match &e.value {
                        v if e.button => {
                            // A name when it can be one; export values may be any text.
                            let s = v.parts().first().copied().unwrap_or("Off").to_string();
                            if s.is_ascii() { Object::Name(s.into_bytes()) } else { text::string(&s) }
                        }
                        FieldValue::Many(v) => Object::Array(v.iter().map(|s| text::string(s)).collect()),
                        v => text::string(v.parts().first().copied().unwrap_or("")),
                    };
                    d.set("V", v);
                }
            }
            Object::Dictionary(d)
        };
        level.iter().map(one).collect()
    }
    let mut fdf = dictionary! { "Fields" => go(&nest(entries)) };
    if !source.is_empty() {
        fdf.set("F", text::string(source));
    }
    let root = Object::Dictionary(dictionary! { "FDF" => fdf });
    let mut out = b"%FDF-1.2\n%\xE2\xE3\xCF\xD3\n1 0 obj\n".to_vec();
    // Writing to memory cannot fail.
    let _ = Writer::write_object(&mut out, &root);
    out.extend_from_slice(b"\nendobj\ntrailer\n<</Root 1 0 R>>\n%%EOF\n");
    out
}

pub fn read(data: &[u8]) -> Result<Vec<(String, FieldValue)>> {
    let objects = scan(data);
    let deref = |o: &Object| -> Object {
        let mut o = o.clone();
        for _ in 0..8 {
            match o {
                Object::Reference(id) => o = objects.get(&id).cloned().unwrap_or(Object::Null),
                _ => break,
            }
        }
        o
    };
    let fdf = objects
        .values()
        .rev()
        .filter_map(|o| o.as_dict().ok())
        .find_map(|d| deref(d.get(b"FDF").ok()?).as_dict().ok().cloned())
        .ok_or_else(|| Error::Invalid("This FDF file is damaged and cannot be read.".into()))?;

    let mut out = vec![];
    let mut stack = vec![(fdf, "Fields", String::new())];
    let mut budget = 1_000_000;
    while let Some((d, key, prefix)) = stack.pop() {
        let Ok(list) = d.get(key.as_bytes()).map(&deref) else { continue };
        for f in list.as_array().into_iter().flatten() {
            budget -= 1;
            // Kids that loop back on themselves would never end.
            if budget == 0 || prefix.len() > 4096 {
                return Err(Error::Invalid("This FDF file is damaged and cannot be read.".into()));
            }
            let Object::Dictionary(f) = deref(f) else { continue };
            let part = f.get(b"T").ok().map(&deref).and_then(|o| text::of(&o)).unwrap_or_default();
            let name = match (prefix.is_empty(), part.is_empty()) {
                (true, _) => part,
                (_, true) => prefix.clone(),
                _ => format!("{prefix}.{part}"),
            };
            match f.get(b"V").ok().map(&deref) {
                Some(Object::Array(a)) => {
                    out.push((name.clone(), FieldValue::Many(a.iter().filter_map(|o| text::of(&deref(o))).collect())))
                }
                Some(o) => out.extend(text::of(&o).map(|s| (name.clone(), FieldValue::One(s)))),
                None => {}
            }
            if f.has(b"Kids") {
                stack.push((f, "Kids", name));
            }
        }
    }
    Ok(out)
}

/// All `n g obj` objects in the file.
fn scan(data: &[u8]) -> BTreeMap<ObjectId, Object> {
    let mut out = BTreeMap::new();
    let mut p = Parser { d: data, i: 0 };
    while p.i < data.len() {
        let start = p.i;
        if data[p.i].is_ascii_digit() && (p.i == 0 || !data[p.i - 1].is_ascii_alphanumeric()) {
            if let (Some(n), Some(g), true) = (p.integer(), p.integer(), p.keyword(b"obj")) {
                if let (Ok(n), Ok(g), Some(o)) = (n.try_into(), g.try_into(), p.object(0)) {
                    out.insert((n, g), o);
                    continue;
                }
            }
        }
        p.i = start + 1;
    }
    out
}

struct Parser<'a> {
    d: &'a [u8],
    i: usize,
}

fn regular(b: u8) -> bool {
    !b.is_ascii_whitespace() && b != 0 && !b"()<>[]{}/%".contains(&b)
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.d.get(self.i).copied()
    }
    fn skip(&mut self) {
        while let Some(b) = self.peek() {
            if b == b'%' {
                while self.peek().is_some_and(|b| b != b'\n' && b != b'\r') {
                    self.i += 1;
                }
            } else if b.is_ascii_whitespace() || b == 0 {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn keyword(&mut self, k: &[u8]) -> bool {
        self.skip();
        let hit = self.d[self.i..].starts_with(k);
        self.i += if hit { k.len() } else { 0 };
        hit
    }
    fn word(&mut self) -> &str {
        self.skip();
        let from = self.i;
        while self.peek().is_some_and(regular) {
            self.i += 1;
        }
        std::str::from_utf8(&self.d[from..self.i]).unwrap_or("")
    }
    fn integer(&mut self) -> Option<i64> {
        self.word().parse().ok()
    }

    fn object(&mut self, depth: u32) -> Option<Object> {
        if depth > 64 {
            return None;
        }
        self.skip();
        match self.peek()? {
            b'<' if self.d.get(self.i + 1) == Some(&b'<') => {
                self.i += 2;
                let mut out = Dictionary::new();
                while !self.keyword(b">>") {
                    let Object::Name(k) = self.object(depth + 1)? else { return None };
                    out.set(k, self.object(depth + 1)?);
                }
                Some(out.into())
            }
            b'<' => {
                self.i += 1;
                let mut digits = vec![];
                loop {
                    let b = self.peek()?;
                    self.i += 1;
                    match (b as char).to_digit(16) {
                        Some(d) => digits.push(d as u8),
                        None if b == b'>' => break,
                        None => {}
                    }
                }
                let bytes = digits.chunks(2).map(|c| c[0] << 4 | c.get(1).unwrap_or(&0)).collect();
                Some(Object::String(bytes, StringFormat::Hexadecimal))
            }
            b'(' => {
                self.i += 1;
                self.literal().map(|b| Object::String(b, StringFormat::Literal))
            }
            b'[' => {
                self.i += 1;
                let mut out = vec![];
                while !self.keyword(b"]") {
                    out.push(self.object(depth + 1)?);
                }
                Some(Object::Array(out))
            }
            b'/' => {
                self.i += 1;
                let mut out = vec![];
                while let Some(b) = self.peek().filter(|b| regular(*b)) {
                    self.i += 1;
                    let hex = (b == b'#').then(|| self.d.get(self.i..self.i + 2)).flatten();
                    match hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
                        Some(v) => {
                            out.push(v);
                            self.i += 2;
                        }
                        None => out.push(b),
                    }
                }
                Some(Object::Name(out))
            }
            _ => {
                let w = self.word().to_string();
                match w.as_str() {
                    "true" => return Some(true.into()),
                    "false" => return Some(false.into()),
                    "null" => return Some(Object::Null),
                    _ => {}
                }
                let Ok(n) = w.parse::<i64>() else { return w.parse().ok().map(Object::Real) };
                // "12 0 R"
                let back = self.i;
                if let (Ok(id), Some(Ok(gen)), true) = (n.try_into(), self.integer().map(u16::try_from), self.keyword(b"R")) {
                    return Some(Object::Reference((id, gen)));
                }
                self.i = back;
                Some(Object::Integer(n))
            }
        }
    }

    fn literal(&mut self) -> Option<Vec<u8>> {
        let mut out = vec![];
        let mut open = 1;
        loop {
            let b = self.peek()?;
            self.i += 1;
            match b {
                b'(' => open += 1,
                b')' => {
                    open -= 1;
                    if open == 0 {
                        return Some(out);
                    }
                }
                b'\\' => {
                    let e = self.peek()?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => self.i += (self.peek() == Some(b'\n')) as usize,
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                let Some(d) = self.peek().filter(|d| (b'0'..=b'7').contains(d)) else { break };
                                v = v * 8 + (d - b'0') as u32;
                                self.i += 1;
                            }
                            out.push(v as u8);
                        }
                        e => out.push(e),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(b);
        }
    }
}
