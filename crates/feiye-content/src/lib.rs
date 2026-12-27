//! Drawing into PDFs: a small content-stream canvas plus fonts.
//!
//! Every feature that adds visible content (annotation appearances, form values,
//! watermarks, redaction labels, signatures) draws through [`Canvas`], so text shaping,
//! resources and Unicode fallback behave the same everywhere.

mod canvas;
mod font;
pub mod lexer;
#[rustfmt::skip]
mod metrics;
pub mod page;

pub use canvas::{Blend, Canvas, Paint};
pub use font::{set_font_dirs, Align, Family, Font};
pub use page::{append_to_page, Layer};
