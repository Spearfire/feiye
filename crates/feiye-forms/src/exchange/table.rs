//! CSV and tab-delimited text: field names in the first row, values in the second.

use super::Entry;
use crate::model::FieldValue;
use feiye_core::{Error, Result};
use std::collections::HashSet;

pub fn write(entries: &[Entry], separator: char) -> Vec<u8> {
    let row = |cells: Vec<String>| cells.join(&separator.to_string()) + "\r\n";
    let names = entries.iter().map(|e| cell(&e.name, separator)).collect();
    let values = entries.iter().map(|e| cell(&e.value.parts().join("\n"), separator)).collect();
    // The mark makes Excel read UTF-8.
    format!("\u{FEFF}{}{}", row(names), row(values)).into_bytes()
}

fn cell(s: &str, separator: char) -> String {
    // A spreadsheet would run these as formulas. Plain numbers such as -5 are safe.
    let risky = s.starts_with(['=', '+', '-', '@', '\t', '\r']) && s.parse::<f64>().is_err();
    let s = if risky { format!("'{s}") } else { s.to_string() };
    if s.contains([separator, '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn plain(s: &str) -> &str {
    match s.strip_prefix('\'') {
        Some(rest) if rest.starts_with(['=', '+', '-', '@', '\t', '\r']) => rest,
        _ => s,
    }
}

fn parse(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        let row = rows.last_mut().expect("never empty");
        let cell = row.last_mut().expect("never empty");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if quoted => cell.push(c),
            c if c == separator => row.push(String::new()),
            '\r' => {}
            '\n' => rows.push(vec![String::new()]),
            c => cell.push(c),
        }
    }
    rows.retain(|r| r.len() > 1 || !r[0].is_empty());
    rows
}

pub fn read(text: &str, names: &[&str]) -> Result<Vec<(String, FieldValue)>> {
    let names: HashSet<&str> = names.iter().copied().collect();
    let known = |s: &String| names.contains(plain(s).trim());
    // Excel writes semicolons where the comma is the decimal mark. The right separator finds the most names.
    let tables = ['\t', ',', ';'].map(|s| parse(text, s));
    let across = |t: &Vec<Vec<String>>| t.first().map_or(0, |r| r.iter().filter(|c| known(c)).count());
    let down = |t: &Vec<Vec<String>>| t.iter().filter(|r| r.len() > 1 && known(&r[0])).count();
    let best = tables.iter().max_by_key(|t| across(t).max(down(t))).filter(|t| across(t).max(down(t)) > 0);
    let Some(t) = best else {
        return Err(Error::Invalid(
            "This file cannot be read as form data. The first row should hold field names and the second their values.".into(),
        ));
    };
    let value = |s: &str| FieldValue::One(plain(s).to_string());
    // One field per row is what people write by hand.
    if down(t) > across(t) || t.len() == 1 && down(t) == 1 {
        return Ok(t.iter().filter(|r| r.len() > 1).map(|r| (plain(&r[0]).trim().to_string(), value(&r[1]))).collect());
    }
    let Some(row) = t.get(1) else {
        return Err(Error::Invalid("This file has field names but no row of values.".into()));
    };
    Ok(t[0].iter().zip(row).map(|(n, v)| (plain(n).trim().to_string(), value(v))).collect())
}
