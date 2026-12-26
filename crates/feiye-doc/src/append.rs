//! Writes incremental update sections (ISO 32000 §7.5.6).

use lopdf::{Dictionary, Object, ObjectId, Writer};
use feiye_core::{Error, Result};
use std::io::Write;

/// Offset stored after the last `startxref`.
pub fn last_startxref(bytes: &[u8]) -> Option<usize> {
    let key = b"startxref";
    let pos = bytes.windows(key.len()).rposition(|w| w == key)?;
    let digits: String = bytes[pos + key.len()..]
        .iter()
        .skip_while(|b| b.is_ascii_whitespace())
        .take_while(|b| b.is_ascii_digit())
        .map(|&b| b as char)
        .collect();
    digits.parse().ok()
}

/// Serialises `changed` (None = deleted) after `base`. Returns only the new tail.
///
/// `encrypt` is the `/Encrypt` entry of a protected `base`; the caller then passes objects
/// that are already encrypted. Without it the entry is dropped, because working bytes are plain.
pub fn build_section(
    base: &[u8],
    trailer: &Dictionary,
    changed: &[(ObjectId, Option<&Object>)],
    max_id: u32,
    encrypt: Option<Object>,
) -> Result<Vec<u8>> {
    let prev = last_startxref(base).ok_or_else(|| Error::Pdf("missing startxref".into()))?;
    let use_table = base.get(prev..).is_some_and(|b| b.trim_ascii_start().starts_with(b"xref"));

    let mut out: Vec<u8> = Vec::new();
    if !matches!(base.last(), Some(b'\n' | b'\r')) {
        out.push(b'\n');
    }
    // (id, generation, Some(offset) | None = free)
    let mut entries: Vec<(u32, u16, Option<usize>)> = Vec::with_capacity(changed.len() + 1);
    for &(id, obj) in changed {
        match obj {
            Some(o) => {
                entries.push((id.0, id.1, Some(base.len() + out.len())));
                write!(out, "{} {} obj\n", id.0, id.1)?;
                Writer::write_object(&mut out, o)?;
                out.extend_from_slice(b"\nendobj\n");
            }
            None => entries.push((id.0, id.1.saturating_add(1), None)),
        }
    }

    let mut t = trailer.clone();
    for k in ["Prev", "XRefStm", "Type", "W", "Index", "Filter", "DecodeParms", "Length", "Encrypt"] {
        t.remove(k.as_bytes());
    }
    t.set("Prev", prev as i64);
    if let Some(e) = encrypt {
        t.set("Encrypt", e);
    }
    let xref_at = base.len() + out.len();

    if use_table {
        t.set("Size", max_id as i64 + 1);
        entries.sort_unstable();
        out.extend_from_slice(b"xref\n");
        for run in runs(&entries) {
            write!(out, "{} {}\n", run[0].0, run.len())?;
            for &(_, gen, off) in run {
                match off {
                    Some(o) => write!(out, "{o:010} {gen:05} n \n")?,
                    None => write!(out, "{:010} {gen:05} f \n", 0)?,
                }
            }
        }
        out.extend_from_slice(b"trailer\n");
        Writer::write_object(&mut out, &Object::Dictionary(t))?;
        out.push(b'\n');
    } else {
        // The xref stream lists itself; its number is only ever used in this section.
        let self_id = max_id + 1;
        entries.push((self_id, 0, Some(xref_at)));
        entries.sort_unstable();
        let mut index = Vec::new();
        let mut data = Vec::with_capacity(entries.len() * 8);
        for run in runs(&entries) {
            index.push(Object::Integer(run[0].0 as i64));
            index.push(Object::Integer(run.len() as i64));
            for &(_, gen, off) in run {
                data.push(off.is_some() as u8);
                data.extend_from_slice(&(off.unwrap_or(0) as u64).to_be_bytes()[3..]);
                data.extend_from_slice(&gen.to_be_bytes());
            }
        }
        t.set("Size", self_id as i64 + 1);
        t.set("Type", Object::Name(b"XRef".to_vec()));
        t.set("W", vec![Object::Integer(1), Object::Integer(5), Object::Integer(2)]);
        t.set("Index", index);
        write!(out, "{self_id} 0 obj\n")?;
        Writer::write_object(&mut out, &Object::Stream(lopdf::Stream::new(t, data).with_compression(false)))?;
        out.extend_from_slice(b"\nendobj\n");
    }
    write!(out, "startxref\n{xref_at}\n%%EOF\n")?;
    Ok(out)
}

/// Splits sorted entries into runs of consecutive object numbers.
fn runs(entries: &[(u32, u16, Option<usize>)]) -> impl Iterator<Item = &[(u32, u16, Option<usize>)]> {
    entries.chunk_by(|a, b| b.0 == a.0 + 1)
}
