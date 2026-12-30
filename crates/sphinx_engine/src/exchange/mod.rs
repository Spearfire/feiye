mod fdf;
mod json;
mod table;
mod xfdf;

use crate::fill::{validate, Filler};
use crate::model::{FieldValue, Kind};
use crate::tree::{flag, Form};
use serde::Deserialize;
use core_engine::{Error, Result};
use atlas_engine::lopdf::Document;
use atlas_engine::Tx;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataFormat {
    Fdf,
    Xfdf,
    Csv,
    Json,
    Txt,
}

pub(crate) struct Entry {
    pub name: String,
    pub value: FieldValue,
    pub button: bool,
}

fn entries(doc: &Document) -> Vec<Entry> {
    Form::read(doc)
        .nodes
        .iter()
        .filter(|n| !matches!(n.kind, Kind::Button | Kind::Signature) && !n.has(flag::NO_EXPORT) && !n.is_password())
        .map(|n| Entry { name: n.name.clone(), value: n.exported(), button: n.kind.is_mark() })
        .collect()
}

/// The name of every field with what is filled in, without passwords.
pub fn answers(doc: &Document) -> Vec<(String, String)> {
    entries(doc).into_iter().map(|e| (e.name, e.value.parts().join("\n"))).collect()
}

pub fn table(rows: &[Vec<String>]) -> Vec<u8> {
    table::rows(rows, ',')
}

pub fn export(doc: &Document, format: DataFormat, source: &str) -> Result<Vec<u8>> {
    let entries = entries(doc);
    if entries.is_empty() {
        return Err(Error::NotFound("This document has no form data to export.".into()));
    }
    Ok(match format {
        DataFormat::Fdf => fdf::write(&entries, source),
        DataFormat::Xfdf => xfdf::write(&entries, source).into_bytes(),
        DataFormat::Csv => table::write(&entries, ','),
        DataFormat::Txt => table::write(&entries, '\t'),
        DataFormat::Json => json::write(&entries)?,
    })
}

pub fn import(tx: &mut Tx, data: &[u8]) -> Result<usize> {
    let form = Form::read(tx);
    let entries = read(data, &form.nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>())?;
    if !entries.iter().any(|(name, _)| form.find(name).is_some()) {
        return Err(Error::Invalid("None of the fields in this file exist in this form.".into()));
    }
    fill(tx, &entries)
}

/// Fills in what fits and leaves the rest alone. Says how many fields that were.
pub fn fill(tx: &mut Tx, entries: &[(String, FieldValue)]) -> Result<usize> {
    let mut f = Filler::new(tx)?;
    let mut count = 0;
    for (name, value) in entries {
        let Some(i) = f.form.find(name) else { continue };
        if f.writable(i).is_err() {
            continue;
        }
        let node = &f.form.nodes[i];
        let lines = match value {
            FieldValue::One(s) if node.kind == Kind::List && !node.options.iter().any(|o| o.value == *s) => {
                Some(FieldValue::Many(s.lines().map(Into::into).collect()))
            }
            _ => None,
        };
        if let Ok(v) = validate(node, lines.as_ref().unwrap_or(value), false) {
            f.assign(i, &v)?;
            count += 1;
        }
    }
    f.finish()?;
    Ok(count)
}

fn read(data: &[u8], names: &[&str]) -> Result<Vec<(String, FieldValue)>> {
    let head = &data[..data.len().min(1024)];
    if head.windows(5).any(|w| w == b"%FDF-") {
        return fdf::read(data);
    }
    let text = match data {
        [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..] => atlas_engine::text::decode(data),
        _ => String::from_utf8(data.to_vec()).unwrap_or_else(|_| atlas_engine::text::decode(data)),
    };
    let text = text.trim_start_matches('\u{FEFF}');
    match text.trim_start().chars().next() {
        Some('<') => xfdf::read(text),
        Some('{') => json::read(text),
        Some(_) => table::read(text, names),
        None => Err(Error::Invalid("This file is empty.".into())),
    }
}

pub(crate) enum Tree<'a> {
    Group(Vec<(&'a str, Tree<'a>)>),
    Leaf(&'a Entry),
}

pub(crate) fn nest(entries: &[Entry]) -> Vec<(&str, Tree<'_>)> {
    let mut root = vec![];
    for e in entries {
        let mut level = &mut root;
        let mut parts = e.name.split('.').peekable();
        while let Some(p) = parts.next() {
            if parts.peek().is_none() {
                level.push((p, Tree::Leaf(e)));
                break;
            }
            let at = match level.iter().position(|(n, t)| *n == p && matches!(t, Tree::Group(_))) {
                Some(i) => i,
                None => {
                    level.push((p, Tree::Group(vec![])));
                    level.len() - 1
                }
            };
            let Tree::Group(next) = &mut level[at].1 else { break };
            level = next;
        }
    }
    root
}
