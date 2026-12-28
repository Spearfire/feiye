use crate::canvas::{x_name, Canvas};
use crate::lexer;
use core_engine::{Matrix, Result};
use document_engine::lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use document_engine::{structure as st, Tx};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Over,
    Under,
}

pub fn content_streams(doc: &Document, page: ObjectId) -> Vec<ObjectId> {
    let refs = |a: &[Object]| a.iter().filter_map(|o| o.as_reference().ok()).collect();
    match doc.get_dictionary(page).ok().and_then(|p| p.get(b"Contents").ok()) {
        Some(Object::Array(a)) => refs(a),
        Some(Object::Reference(id)) => match doc.get_object(*id) {
            Ok(Object::Array(a)) => refs(a),
            Ok(Object::Stream(_)) => vec![*id],
            _ => vec![],
        },
        _ => vec![],
    }
}

pub fn stream_data(doc: &Document, id: ObjectId) -> Vec<u8> {
    const MAX: usize = 512 << 20;
    match doc.get_object(id) {
        Ok(Object::Stream(s)) => s.get_plain_content_with_limit(MAX).unwrap_or_default(),
        _ => vec![],
    }
}

pub fn enclosed(tx: &mut Tx, page: ObjectId, setup: &str) -> Vec<ObjectId> {
    let old = content_streams(tx, page);
    let all: Vec<u8> = old.iter().flat_map(|id| [stream_data(tx, *id), vec![b'\n']].concat()).collect();
    let (missing, open) = lexer::balance(&all);
    let mut add = |s: String| tx.add(Stream::new(Dictionary::new(), s.into_bytes()));
    let mut out = vec![add(format!("q\n{setup}{}", "q\n".repeat(missing)))];
    out.extend(old);
    out.push(add("\nQ".repeat(1 + open) + "\n"));
    out
}

pub fn append_to_page(tx: &mut Tx, page: ObjectId, canvas: Canvas, layer: Layer) -> Result<ObjectId> {
    let geometry = st::geometry(tx, page);
    let form = canvas.into_form(tx, &geometry.crop, &Matrix::IDENTITY);
    let name = x_name(form);

    let mut res = st::inherited(tx, page, "Resources").and_then(st::as_dict).cloned().unwrap_or_default();
    let mut xobjects = st::dict(tx, &res, "XObject").cloned().unwrap_or_default();
    xobjects.set(name.as_str(), form);
    res.set("XObject", xobjects);

    let mut contents = match layer {
        Layer::Under => content_streams(tx, page),
        Layer::Over => enclosed(tx, page, ""),
    };
    let draw = tx.add(Stream::new(Dictionary::new(), format!("q /{name} Do Q\n").into_bytes()));
    contents.insert(if layer == Layer::Under { 0 } else { contents.len() }, draw);
    let d = tx.dict_mut(page)?;
    d.set("Resources", res);
    d.set("Contents", contents.into_iter().map(Object::Reference).collect::<Vec<_>>());
    Ok(form)
}