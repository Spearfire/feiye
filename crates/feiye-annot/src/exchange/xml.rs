//! A minimal XML tree, and PDF objects written as XML the way XFDF stamps need them.

use quick_xml::events::{BytesRef, Event};
use feiye_core::{Error, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, Stream, StringFormat};
use feiye_doc::Tx;
use std::fmt::Write;

#[derive(Debug, Default)]
pub struct Node {
    /// Without namespace prefix.
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0.eq_ignore_ascii_case(name)).map(|a| a.1.as_str())
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name.eq_ignore_ascii_case(name))
    }
    pub fn all_text(&self) -> String {
        self.children.iter().fold(self.text.clone(), |t, c| t + &c.all_text())
    }
}

/// The character an entity stands for.
pub fn entity(r: &BytesRef) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    match r.decode().unwrap_or_default().as_ref() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{A0}",
        _ => "",
    }
    .to_string()
}

pub fn parse(xml: &str) -> Result<Node> {
    let bad = || Error::Invalid("This XFDF file is damaged.".into());
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut stack = vec![Node::default()];
    loop {
        match reader.read_event().map_err(|_| bad())? {
            Event::Start(e) => {
                if stack.len() > 200 {
                    return Err(bad());
                }
                stack.push(node(&e));
            }
            Event::Empty(e) => {
                let n = node(&e);
                stack.last_mut().ok_or_else(bad)?.children.push(n);
            }
            Event::End(_) => {
                let n = stack.pop().ok_or_else(bad)?;
                stack.last_mut().ok_or_else(bad)?.children.push(n);
            }
            Event::Text(t) => stack.last_mut().ok_or_else(bad)?.text += &t.decode().map_err(|_| bad())?,
            Event::CData(t) => stack.last_mut().ok_or_else(bad)?.text += &t.decode().map_err(|_| bad())?,
            Event::GeneralRef(r) => stack.last_mut().ok_or_else(bad)?.text += &entity(&r),
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err(bad());
    }
    stack.pop().and_then(|mut top| top.children.pop()).ok_or_else(bad)
}

fn node(e: &quick_xml::events::BytesStart) -> Node {
    Node {
        name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
        attrs: e
            .attributes()
            .flatten()
            .map(|a| {
                let raw = String::from_utf8_lossy(&a.value).into_owned();
                let value = quick_xml::escape::unescape(&raw).map(|v| v.into_owned()).unwrap_or(raw);
                (String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned(), value)
            })
            .collect(),
        ..Default::default()
    }
}

/// Text safe inside elements and attributes. Characters XML cannot hold are dropped.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            '\n' | '\t' => {
                let _ = write!(out, "&#x{:X};", c as u32);
            }
            c if (c as u32) < 0x20 || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

pub fn hex(b: &[u8]) -> String {
    b.iter().fold(String::with_capacity(b.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02X}");
        s
    })
}
pub fn unhex(s: &str) -> Vec<u8> {
    let d: Vec<u8> = s.chars().filter_map(|c| c.to_digit(16)).map(|d| d as u8).collect();
    d.chunks_exact(2).map(|p| p[0] << 4 | p[1]).collect()
}

/// Writes an object with everything it refers to inlined. Fails on cycles and runaway size.
pub fn object_xml(doc: &Document, o: &Object, key: Option<&str>, out: &mut String, depth: usize) -> Option<()> {
    if depth > 24 || out.len() > 64 << 20 {
        return None;
    }
    let k = key.map(|k| format!(" KEY=\"{}\"", escape(k))).unwrap_or_default();
    let o = feiye_doc::structure::resolve(doc, o);
    let entries = |d: &Dictionary, out: &mut String| {
        for (name, v) in d.iter().filter(|e| e.0 != b"Length") {
            object_xml(doc, v, Some(&String::from_utf8_lossy(name)), out, depth + 1)?;
        }
        Some(())
    };
    match o {
        Object::Null => {
            let _ = write!(out, "<NULL{k}/>");
        }
        Object::Boolean(b) => {
            let _ = write!(out, "<BOOL{k} VAL=\"{b}\"/>");
        }
        Object::Integer(i) => {
            let _ = write!(out, "<INT{k} VAL=\"{i}\"/>");
        }
        Object::Real(r) => {
            let _ = write!(out, "<FIXED{k} VAL=\"{r}\"/>");
        }
        Object::Name(n) => {
            let _ = write!(out, "<NAME{k} VAL=\"{}\"/>", escape(&String::from_utf8_lossy(n)));
        }
        Object::String(s, _) => {
            let _ = write!(out, "<STRING{k} ENCODING=\"HEX\">{}</STRING>", hex(s));
        }
        Object::Array(a) => {
            let _ = write!(out, "<ARRAY{k}>");
            for v in a {
                object_xml(doc, v, None, out, depth + 1)?;
            }
            out.push_str("</ARRAY>");
        }
        Object::Dictionary(d) => {
            let _ = write!(out, "<DICT{k}>");
            entries(d, out)?;
            out.push_str("</DICT>");
        }
        Object::Stream(s) => {
            let _ = write!(out, "<STREAM{k} DEFINE=\"\">");
            entries(&s.dict, out)?;
            let _ = write!(out, "<DATA MODE=\"RAW\" ENCODING=\"HEX\">{}</DATA></STREAM>", hex(&s.content));
        }
        Object::Reference(_) => return None,
    }
    Some(())
}

/// Reads such an object back. Streams become objects of their own.
pub fn object_from_xml(tx: &mut Tx, n: &Node) -> Object {
    let val = n.attr("VAL").unwrap_or_default();
    match n.name.to_ascii_uppercase().as_str() {
        "BOOL" => Object::Boolean(val.eq_ignore_ascii_case("true") || val == "1"),
        "INT" => Object::Integer(val.parse().unwrap_or(0)),
        "FIXED" | "REAL" => Object::Real(val.parse().unwrap_or(0.0)),
        "NAME" => Object::Name(val.as_bytes().to_vec()),
        "STRING" => {
            let hexed = n.attr("ENCODING").is_some_and(|e| e.eq_ignore_ascii_case("HEX"));
            let text = if val.is_empty() { &n.text } else { val };
            Object::String(if hexed { unhex(text) } else { feiye_doc::text::encode(text) }, StringFormat::Hexadecimal)
        }
        "ARRAY" => Object::Array(n.children.iter().map(|c| object_from_xml(tx, c)).collect()),
        "DICT" => Object::Dictionary(dict_from_xml(tx, n)),
        "STREAM" => {
            let mut d = dict_from_xml(tx, n);
            let data = n.child("DATA");
            let ascii = data.and_then(|d| d.attr("ENCODING")).is_some_and(|e| e.eq_ignore_ascii_case("ASCII"));
            if data.and_then(|d| d.attr("MODE")).is_some_and(|m| m.eq_ignore_ascii_case("FILTERED")) {
                // The data has already been through its filters.
                d.remove(b"Filter");
                d.remove(b"DecodeParms");
            }
            d.remove(b"Length");
            let text = data.map(|d| d.text.as_str()).unwrap_or_default();
            let bytes = if ascii { text.as_bytes().to_vec() } else { unhex(text) };
            Object::Reference(tx.add(Stream::new(d, bytes).with_compression(false)))
        }
        _ => Object::Null,
    }
}
pub fn dict_from_xml(tx: &mut Tx, n: &Node) -> Dictionary {
    let mut d = Dictionary::new();
    for c in &n.children {
        if let Some(k) = c.attr("KEY") {
            let v = object_from_xml(tx, c);
            if !matches!(v, Object::Null) {
                d.set(k, v);
            }
        }
    }
    d
}
