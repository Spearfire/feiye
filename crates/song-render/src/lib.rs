//! Rendering, text extraction and search on top of PDFium.
//!
//! PDFium is not thread-safe, so every call takes the one engine lock. Callers may use
//! [`RenderDoc`] from any thread; keep individual requests small (one page, one tile).

mod engine;
mod ffi;
mod search;
mod text;

pub use engine::{Bitmap, Engine, RenderDoc, RenderOptions, Tile, MAX_PIXELS};
pub use ffi::library_name;
pub use search::{SearchHit, SearchQuery};
pub use text::{PageText, TextRun, WebLink};
