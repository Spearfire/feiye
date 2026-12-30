use atlas_engine::lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use atlas_engine::structure as st;
use content_engine::lexer::Lexer;
use core_engine::{Error, Result};

const MAX_STREAM: usize = 256 << 20;

/// The document with no text at all on its pages, to see what the text changes.
pub fn without_text(doc: &Document) -> Result<Vec<u8>> {
    let mut doc = doc.clone();
    for page in st::pages(&doc) {
        let content = strip(&contents(&doc, page)?);
        let id = doc.add_object(Stream::new(Dictionary::new(), content));
        doc.get_dictionary_mut(page).map_err(Error::pdf)?.set("Contents", id);
    }
    let is_form = |o: &Object| matches!(o, Object::Stream(s) if s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Form"));
    for o in doc.objects.values_mut().filter(|o| is_form(o)) {
        let Object::Stream(s) = o else { continue };
        let Ok(content) = s.get_plain_content_with_limit(MAX_STREAM) else { continue };
        s.dict.remove(b"Filter");
        s.dict.remove(b"DecodeParms");
        s.set_content(strip(&content));
    }
    let mut out = vec![];
    doc.save_to(&mut out).map_err(Error::pdf)?;
    Ok(out)
}

fn contents(doc: &Document, page: ObjectId) -> Result<Vec<u8>> {
    let parts: Vec<&Object> = match st::get(doc, doc.get_dictionary(page).map_err(Error::pdf)?, "Contents") {
        Some(Object::Array(a)) => a.iter().map(|o| st::resolve(doc, o)).collect(),
        Some(o) => vec![o],
        None => vec![],
    };
    let mut out = vec![];
    for s in parts.into_iter().filter_map(|p| p.as_stream().ok()) {
        out.extend(s.get_plain_content_with_limit(MAX_STREAM).map_err(Error::pdf)?);
        out.push(b'\n');
    }
    Ok(out)
}

fn strip(content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len());
    for op in Lexer::new(content).filter(|op| !matches!(op.name.as_slice(), b"Tj" | b"TJ" | b"'" | b"\"")) {
        out.extend_from_slice(&content[op.span]);
        out.push(b'\n');
    }
    out
}
