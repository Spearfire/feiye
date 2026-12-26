//! Turns drawing colours gray. Gradients and inline images keep their colours.

use crate::color::Space;
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use feiye_core::{Error, Result};
use feiye_doc::structure as st;

pub fn drawing(doc: &mut Document) -> Result<()> {
    let empty = Dictionary::new();
    let mut changed: Vec<(ObjectId, Stream)> = vec![];
    // Forms, tiling patterns and comment appearances.
    for (id, o) in &doc.objects {
        let Object::Stream(s) = o else { continue };
        let drawn = st::name(doc, &s.dict, "Subtype").as_deref() == Some("Form")
            || st::int(doc, &s.dict, "PatternType") == Some(1);
        if !drawn {
            continue;
        }
        let res = st::dict(doc, &s.dict, "Resources").unwrap_or(&empty);
        let data = s.get_plain_content_with_limit(crate::MAX_INFLATE);
        if let Some(new) = data.ok().and_then(|d| convert(doc, res, &d)) {
            let mut s = s.clone();
            s.set_plain_content(new);
            changed.push((*id, s));
        }
    }
    let mut pages: Vec<(ObjectId, Vec<u8>)> = vec![];
    for page in st::pages(doc) {
        let res = st::inherited(doc, page, "Resources").and_then(st::as_dict).unwrap_or(&empty);
        let data = doc.get_page_content_with_limit(page, crate::MAX_INFLATE).map_err(Error::pdf)?;
        pages.extend(convert(doc, res, &data).map(|d| (page, d)));
    }
    for (id, s) in changed {
        doc.objects.insert(id, s.into());
    }
    for (page, data) in pages {
        let id = doc.add_object(Stream::new(Dictionary::new(), data));
        if let Ok(d) = doc.get_dictionary_mut(page) {
            d.set("Contents", id);
        }
    }
    Ok(())
}

/// None when nothing had to change.
fn convert(doc: &Document, res: &Dictionary, data: &[u8]) -> Option<Vec<u8>> {
    let mut content = Content::decode(data).ok()?;
    // Current fill and stroke spaces, saved and restored with the graphics state.
    let mut now = [Space::Gray, Space::Gray];
    let mut stack = vec![];
    let mut changed = false;
    for op in content.operations.iter_mut() {
        let stroke = op.operator.starts_with(|c: char| c.is_ascii_uppercase()) as usize;
        let color = match op.operator.as_str() {
            "q" => {
                stack.push(now.clone());
                None
            }
            "Q" => {
                now = stack.pop().unwrap_or(now);
                None
            }
            "g" | "G" => {
                now[stroke] = Space::Gray;
                None
            }
            "rg" | "RG" | "k" | "K" => {
                now[stroke] = if op.operator.len() == 2 { Space::Rgb } else { Space::Cmyk };
                now[stroke].rgb(&values(op))
            }
            "cs" | "CS" => {
                now[stroke] = op.operands.first().map_or(Space::Unknown, |o| Space::parse(doc, res, o, 0));
                if matches!(now[stroke], Space::Gray) {
                    None
                } else {
                    now[stroke].initial()
                }
            }
            "sc" | "scn" | "SC" | "SCN" if !matches!(now[stroke], Space::Gray) => now[stroke].rgb(&values(op)),
            _ => None,
        };
        if let Some(c) = color {
            let level = crate::write::luma(c.r, c.g, c.b) as f64 / 255.0;
            *op = Operation::new(if stroke == 1 { "G" } else { "g" }, vec![st::real(level)]);
            changed = true;
        }
    }
    changed.then(|| content.encode().ok()).flatten()
}

fn values(op: &Operation) -> Vec<f64> {
    op.operands.iter().filter_map(st::number).collect()
}
