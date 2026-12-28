pub mod tesseract;
#[cfg(windows)]
pub mod windows;

use serde::Serialize;
use core_engine::Result;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Language {
    pub id: String,
    pub name: String,
}

pub struct OcrImage<'a> {
    pub width: u32,
    pub height: u32,
    pub gray: &'a [u8],
    pub dpi: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrWord {
    pub text: String,
    pub rect: [f64; 4],
    pub line: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OcrPage {
    pub words: Vec<OcrWord>,
    pub angle: f64,
}

pub trait Ocr: Send + Sync {
    fn languages(&self) -> Result<Vec<Language>>;
    fn max_side(&self) -> u32;
    fn recognize(&self, image: &OcrImage, language: Option<&str>) -> Result<OcrPage>;
}
