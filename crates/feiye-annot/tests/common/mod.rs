#![allow(dead_code)]
use feiye_annot::*;
use feiye_doc::WorkingDoc;
use feiye_render::{Bitmap, Engine, RenderOptions};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
pub fn fixture(name: &str) -> WorkingDoc {
    feiye_content::set_font_dirs(vec!["/usr/share/fonts".into(), "C:/Windows/Fonts".into()]);
    WorkingDoc::open(std::fs::read(root().join("tests/fixtures").join(name)).unwrap(), None).unwrap()
}
pub fn props(json: serde_json::Value) -> Props {
    serde_json::from_value(json).unwrap()
}
pub fn add_one(w: &mut WorkingDoc, json: serde_json::Value) -> Annot {
    w.edit("Add", |tx| add(tx, vec![props(json)])).unwrap().pop().unwrap()
}
pub fn change(w: &mut WorkingDoc, id: &str, json: serde_json::Value) -> Annot {
    w.edit("Change", |tx| update(tx, &[id.to_string()], &props(json))).unwrap().pop().unwrap()
}
/// Reads the comments from the bytes alone, as another program would.
pub fn reread(w: &WorkingDoc) -> Vec<Annot> {
    let mut again = WorkingDoc::open(w.bytes().to_vec(), None).unwrap();
    let d = again.doc().unwrap();
    assert!(d.xref_recovery.is_none(), "the file must not need repair");
    list(d, None).unwrap()
}
/// Raw length of the page's /Annots array.
pub fn annots_on(w: &mut WorkingDoc, page: usize) -> usize {
    let d = w.doc().unwrap();
    feiye_doc::structure::array(d, d.get_dictionary(feiye_doc::structure::page(d, page).unwrap()).unwrap(), "Annots").map_or(0, Vec::len)
}
pub fn engine() -> Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| {
        let dir = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        Engine::load(&root().join("vendor/pdfium").join(dir).join(feiye_render::library_name())).unwrap()
    })
    .clone()
}
pub fn render(bytes: &[u8], page: usize, annotations: bool) -> Bitmap {
    let d = engine().open(Arc::new(bytes.to_vec()), None).unwrap();
    d.render(page, &RenderOptions { scale: 1.0, annotations, ..Default::default() }).unwrap()
}
/// Largest colour difference and share of pixels that differ clearly.
pub fn difference(a: &Bitmap, b: &Bitmap) -> f64 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let far = a.data.chunks_exact(4).zip(b.data.chunks_exact(4));
    let n = far.filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 40)).count();
    n as f64 / (a.width * a.height) as f64
}
/// Set FEIYE_KEEP to a folder to look at what the tests produce.
pub fn keep(name: &str, bytes: &[u8]) {
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        std::fs::write(PathBuf::from(dir).join(name), bytes).unwrap();
    }
}
/// The same page as PDFium draws it.
pub fn keep_picture(name: &str, b: &Bitmap) {
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        image::save_buffer(PathBuf::from(dir).join(name), &b.data, b.width, b.height, image::ColorType::Rgba8).unwrap();
    }
}
