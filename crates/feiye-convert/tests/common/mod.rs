#![allow(dead_code)]
use feiye_core::Result;
use feiye_render::{Engine, RenderDoc};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn engine() -> Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| {
        let dir = if cfg!(windows) { "win-x64/bin" } else { "linux-x64/lib" };
        Engine::load(&root().join("vendor/pdfium").join(dir).join(feiye_render::library_name())).unwrap()
    })
    .clone()
}

pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(root().join("tests/fixtures").join(name)).unwrap()
}

pub fn view(bytes: &[u8]) -> Arc<RenderDoc> {
    Arc::new(engine().open(Arc::new(bytes.to_vec()), None).unwrap())
}

pub fn quiet(_: usize, _: usize) -> Result<()> {
    Ok(())
}

/// A folder that disappears with the test.
pub struct Dir(PathBuf);

impl Dir {
    pub fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("feiye-convert-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl std::ops::Deref for Dir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A smooth colour picture that compresses like a photograph.
pub fn photo(path: &Path, w: u32, h: u32) {
    image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, ((x ^ y) & 127) as u8])
    })
    .save(path)
    .unwrap();
}
