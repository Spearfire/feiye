#![allow(dead_code)]
use feiye_core::Rect;
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, Stream};
use feiye_doc::{structure as st, WorkingDoc};
use feiye_render::{Engine, RenderDoc, SearchQuery};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn engine() -> &'static Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| {
        let dir = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        Engine::load(&root().join("vendor/pdfium").join(dir).join(feiye_render::library_name())).unwrap()
    })
}

pub fn open(name: &str) -> WorkingDoc {
    WorkingDoc::open(std::fs::read(root().join("tests/fixtures").join(name)).unwrap(), None).unwrap()
}

pub fn view(w: &WorkingDoc) -> RenderDoc {
    engine().open(w.bytes(), None).unwrap()
}

pub fn text(w: &WorkingDoc, page: usize) -> String {
    view(w).text(page).unwrap().string()
}

pub fn where_is(w: &WorkingDoc, page: usize, what: &str) -> Rect {
    let q = SearchQuery { text: what.into(), match_case: true, ..Default::default() };
    let hits = view(w).search(&q, page..page + 1, 1).unwrap();
    hits.first().unwrap_or_else(|| panic!("{what} is not on the page")).rects[0]
}

/// Adds redaction marks.
pub fn mark(w: &mut WorkingDoc, page: usize, rects: &[Rect], extra: Dictionary) {
    w.edit("Mark", |tx| {
        let p = st::page(tx, page)?;
        let mut list = st::array(tx, tx.get_dictionary(p).unwrap(), "Annots").cloned().unwrap_or_default();
        for r in rects {
            let mut d = extra.clone();
            d.set("Type", "Annot");
            d.set("Subtype", "Redact");
            d.set("Rect", st::rect_object(r));
            list.push(tx.add(d).into());
        }
        tx.dict_mut(p)?.set("Annots", list);
        Ok(())
    })
    .unwrap();
}

/// Everything in the file, unpacked, for searching.
pub fn raw(w: &mut WorkingDoc) -> Vec<u8> {
    let bytes = w.bytes().as_ref().clone();
    let mut out = bytes.clone();
    let doc = Document::load_mem(&bytes).unwrap();
    for o in doc.objects.values() {
        out.push(b'\n');
        feiye_doc::lopdf::Writer::write_object(&mut out, o).unwrap();
        if let Object::Stream(s) = o {
            out.extend(s.get_plain_content().unwrap_or_default());
        }
        strings(o, &mut out);
    }
    out
}
fn strings(o: &Object, out: &mut Vec<u8>) {
    match o {
        Object::String(s, _) => {
            out.extend(feiye_doc::text::decode(s).bytes());
            out.push(b'\n');
        }
        Object::Array(a) => a.iter().for_each(|o| strings(o, out)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| strings(o, out)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| strings(o, out)),
        _ => {}
    }
}

pub fn contains(hay: &[u8], needle: &str) -> bool {
    let hex: String = needle.bytes().map(|b| format!("{b:02X}")).collect();
    [needle.as_bytes(), hex.as_bytes(), hex.to_lowercase().as_bytes()].iter().any(|n| hay.windows(n.len()).any(|w| w == *n))
}

/// Writes a file for checking with other tools when `FEIYE_TEST_OUT` is set.
pub fn dump(name: &str, w: &WorkingDoc) {
    if let Ok(dir) = std::env::var("FEIYE_TEST_OUT") {
        std::fs::write(Path::new(&dir).join(name), w.bytes().as_ref()).unwrap();
    }
}

/// One 300 x 300 page. `more` may add objects and returns resources besides the font /F.
pub fn page(content: &str, more: impl FnOnce(&mut Document) -> Dictionary) -> WorkingDoc {
    let mut d = Document::with_version("1.7");
    let mut res = more(&mut d);
    let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    res.set("Font", dictionary! { "F" => font });
    let c = d.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    let pages = d.new_object_id();
    let p = d.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => c, "Resources" => res,
        "MediaBox" => vec![0.into(), 0.into(), 300.into(), 300.into()] });
    d.objects.insert(pages, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![p.into()] }.into());
    let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    d.trailer.set("Root", root);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    WorkingDoc::open(out, None).unwrap()
}

pub fn pixel(w: &WorkingDoc, x: f64, y: f64) -> [u8; 3] {
    let b = view(w).render(0, &Default::default()).unwrap();
    let i = ((b.height as f64 - y) as usize * b.width as usize + x as usize) * 4;
    [b.data[i], b.data[i + 1], b.data[i + 2]]
}
