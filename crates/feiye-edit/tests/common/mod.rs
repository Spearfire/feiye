#![allow(dead_code)]
use feiye_doc::{lopdf::Document, Tx, WorkingDoc};
use feiye_render::{Bitmap, Engine, RenderDoc, RenderOptions};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
pub fn fixture(name: &str) -> WorkingDoc {
    WorkingDoc::open(std::fs::read(root().join("tests/fixtures").join(name)).unwrap(), None).unwrap()
}
pub fn engine() -> Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| {
        let dir = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        Engine::load(&root().join("vendor/pdfium").join(dir).join(feiye_render::library_name())).unwrap()
    })
    .clone()
}
pub fn view(w: &WorkingDoc) -> RenderDoc {
    engine().open(w.bytes(), None).unwrap()
}
pub fn render(w: &WorkingDoc, page: usize) -> Bitmap {
    view(w).render(page, &RenderOptions { scale: 1.0, ..Default::default() }).unwrap()
}
pub fn text(w: &WorkingDoc, page: usize) -> String {
    view(w).text(page).unwrap().chars.iter().collect()
}
pub fn edit<T>(w: &mut WorkingDoc, f: impl FnOnce(&mut Tx) -> feiye_core::Result<T>) -> T {
    let r = w.edit("test", f).unwrap();
    // Always judge the bytes, not the objects in memory.
    *w = WorkingDoc::open(w.bytes().to_vec(), None).unwrap();
    assert!(w.doc().unwrap().xref_recovery.is_none());
    r
}
pub fn read<T>(w: &mut WorkingDoc, f: impl FnOnce(&Document) -> T) -> T {
    f(w.doc().unwrap())
}
/// Share of pixels that differ visibly.
pub fn difference(a: &Bitmap, b: &Bitmap) -> f64 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let n = a.data.chunks(4).zip(b.data.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 40)).count();
    n as f64 / (a.width * a.height) as f64
}
/// Average colour inside a box given in display points, origin top-left.
pub fn color_at(b: &Bitmap, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * b.width + x) * 4) as usize;
    [b.data[i], b.data[i + 1], b.data[i + 2]]
}
/// With FEIYE_KEEP set, leaves the result there for a look with other tools.
pub fn keep(w: &WorkingDoc, name: &str) {
    if let Ok(dir) = std::env::var("FEIYE_KEEP") {
        std::fs::write(PathBuf::from(dir).join(format!("{name}.pdf")), &*w.bytes()).unwrap();
    }
}
pub fn png(w: u32, h: u32, alpha: u8) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, _| {
        if x < w / 2 { image::Rgba([220, 30, 30, 255]) } else { image::Rgba([30, 30, 220, alpha]) }
    });
    let mut out = std::io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}
