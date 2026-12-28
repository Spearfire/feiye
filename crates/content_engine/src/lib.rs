//! This is the content engine: writing text, shapes and images into a page.

mod canvas;
mod font;
pub mod lexer;
#[rustfmt::skip]
mod metrics;
pub mod page;

pub use canvas::{Blend, Canvas, Paint};
pub use font::{set_font_dirs, Align, Family, Font};
pub use page::{append_to_page, Layer};
