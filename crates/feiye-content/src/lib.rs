//! Drawing into PDFs: a small content-stream canvas plus fonts.
//!
//! Every feature that adds visible content (annotation appearances, form values,
//! watermarks, redaction labels, signatures) draws through [`Canvas`], so text shaping,
//! resources and Unicode fallback behave the same everywhere.

mod canvas;
mod font;
#[rustfmt::skip]
mod metrics;

pub use canvas::{append_to_page, Blend, Canvas, Layer, Paint};
pub use font::{set_font_dirs, Align, Family, Font};
