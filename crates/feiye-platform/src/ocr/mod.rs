//! Text recognition.

pub mod tesseract;
#[cfg(windows)]
pub mod windows;

use serde::Serialize;
use feiye_core::Result;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Language {
    pub id: String,
    pub name: String,
}

/// 8-bit gray, top row first, no padding.
pub struct OcrImage<'a> {
    pub width: u32,
    pub height: u32,
    pub gray: &'a [u8],
    pub dpi: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrWord {
    pub text: String,
    /// `[left, top, width, height]` in pixels.
    pub rect: [f64; 4],
    /// Words with the same number share a line.
    pub line: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OcrPage {
    pub words: Vec<OcrWord>,
    /// Clockwise degrees to turn the word boxes about the image centre to lie on the image.
    pub angle: f64,
}

pub trait Ocr: Send + Sync {
    /// Installed languages, the preferred one first.
    fn languages(&self) -> Result<Vec<Language>>;
    /// Largest accepted image side in pixels.
    fn max_side(&self) -> u32;
    fn recognize(&self, image: &OcrImage, language: Option<&str>) -> Result<OcrPage>;
}
