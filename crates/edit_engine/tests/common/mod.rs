#![allow(dead_code)]
use document_engine::{lopdf::Document, Tx, WorkingDoc};
use render_engine::{Bitmap, Engine, RenderDoc, RenderOptions};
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
        Engine::load(&root().join("vendor/pdfium").join(dir).join(render_engine::library_name()), &std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("engine")).unwrap()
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
pub fn edit<T>(w: &mut WorkingDoc, f: impl FnOnce(&mut Tx) -> core_engine::Result<T>) -> T {
    let r = w.edit("test", f).unwrap();
    *w = WorkingDoc::open(w.bytes().to_vec(), None).unwrap();
    assert!(w.doc().unwrap().xref_recovery.is_none());
    r
}
pub fn read<T>(w: &mut WorkingDoc, f: impl FnOnce(&Document) -> T) -> T {
    f(w.doc().unwrap())
}
pub fn difference(a: &Bitmap, b: &Bitmap) -> f64 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let n = a.data.chunks(4).zip(b.data.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 40)).count();
    n as f64 / (a.width * a.height) as f64
}
pub fn color_at(b: &Bitmap, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * b.width + x) * 4) as usize;
    [b.data[i], b.data[i + 1], b.data[i + 2]]
}
pub fn keep(w: &WorkingDoc, name: &str) {
    if let Ok(dir) = std::env::var("KEEP_OUTPUT") {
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
