#![allow(dead_code)]
use feiye_doc::WorkingDoc;
use feiye_forms::*;

pub fn fixture(name: &str) -> WorkingDoc {
    let p = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    WorkingDoc::open(std::fs::read(p).unwrap(), None).unwrap()
}

/// A PDF from object bodies; object 1 is the catalog. Page objects are the caller's.
pub fn pdf(objects: &[&str]) -> WorkingDoc {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut at = vec![];
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n", at.len() + 1).bytes());
    WorkingDoc::open(out, None).unwrap()
}

/// Reopens the bytes, so nothing is judged by in-memory state.
pub fn reload(w: &WorkingDoc) -> WorkingDoc {
    WorkingDoc::open(w.bytes().to_vec(), None).unwrap()
}
pub fn fields(w: &WorkingDoc) -> Vec<Field> {
    list(reload(w).doc().unwrap()).unwrap()
}
pub fn field(w: &WorkingDoc, name: &str) -> Field {
    fields(w).into_iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no field {name}"))
}
pub fn value(w: &WorkingDoc, name: &str) -> String {
    match field(w, name).value {
        FieldValue::Null => "<null>".into(),
        FieldValue::One(s) => s,
        FieldValue::Many(v) => format!("{v:?}"),
    }
}
pub fn put(w: &mut WorkingDoc, name: &str, v: &str) -> feiye_core::Result<Vec<Field>> {
    w.edit("set", |tx| set(tx, name, &v.into()))
}
pub fn make(w: &mut WorkingDoc, json: serde_json::Value) -> feiye_core::Result<Vec<Field>> {
    let p: Vec<Patch> = serde_json::from_value(json).unwrap();
    w.edit("create", |tx| create(tx, &p))
}
pub fn change(w: &mut WorkingDoc, id: &str, json: serde_json::Value) -> feiye_core::Result<Field> {
    let p: Patch = serde_json::from_value(json).unwrap();
    w.edit("update", |tx| update(tx, id, &p))
}
/// Text operands of a widget's normal appearance.
pub fn shown(w: &WorkingDoc, name: &str) -> String {
    use feiye_doc::{lopdf::Object, structure as st};
    let mut w = reload(w);
    let d = w.doc().unwrap();
    let f = list(d).unwrap().into_iter().find(|f| f.name == name).unwrap();
    let id: Vec<u32> = f.id.split(' ').map(|n| n.parse().unwrap()).collect();
    let dict = d.get_dictionary((id[0], id[1] as u16)).unwrap();
    let Some(Object::Stream(s)) = st::get(d, st::dict(d, dict, "AP").unwrap(), "N") else { panic!("no stream") };
    let data = String::from_utf8(s.decompressed_content().unwrap_or(s.content.clone())).unwrap();
    let mut out = vec![];
    for l in data.lines().filter(|l| l.ends_with("Tj ET")) {
        let hex = &l[l.find('<').unwrap() + 1..l.find('>').unwrap()];
        out.push((0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap() as char).collect::<String>());
    }
    out.join("|")
}
pub fn keep(w: &WorkingDoc, name: &str) {
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        std::fs::write(format!("{dir}/{name}"), &*w.bytes()).unwrap();
    }
}
pub fn blank() -> WorkingDoc {
    pdf(&[
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Rotate 90>>",
    ])
}
