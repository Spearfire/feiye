//! This is the content engine: writing text, shapes and images into a page.

mod canvas;
mod catalogue;
mod font;
pub mod lexer;
#[rustfmt::skip]
mod metrics;
pub mod page;

pub use canvas::{Blend, Canvas, Paint, Shared};
pub use catalogue::{set_bundled_fonts, set_font_dirs, typefaces, Typeface};
pub use font::{Align, Family, Font};
pub use page::{append_to_page, Layer};
