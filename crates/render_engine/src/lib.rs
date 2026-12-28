//! This is the render engine: drawing pages, reading their text and searching.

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
