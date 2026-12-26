//! Rendering, text extraction and search on top of PDFium.
//!
//! One copy of PDFium is not thread-safe, so there are several, and every call borrows one that
//! is idle. Callers may use [`RenderDoc`] from any thread; keep individual requests small (one
//! page, one tile). What was drawn or read once is kept, packed without loss, and what will
//! probably be asked for next is prepared while nobody is waiting.

mod ahead;
mod engine;
mod ffi;
mod index;
mod pool;
mod search;
mod shelf;
mod text;

pub use engine::{Bitmap, Engine, RenderDoc, RenderOptions, Tile, MAX_PIXELS};
pub use ffi::library_name;
pub use search::{SearchHit, SearchQuery};
pub use text::{PageText, TextRun, WebLink};
