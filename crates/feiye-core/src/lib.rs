//! Shared value types. Everything in the workspace speaks these and nothing here
//! knows about PDFium, lopdf, Tauri or the operating system.
//!
//! Coordinates are always raw PDF user space: points, origin bottom-left, before
//! the page's `/Rotate` is applied. Only the UI converts to screen pixels.

mod color;
mod error;
mod geometry;
pub mod net;

pub use color::Color;
pub use error::{Error, Result};
pub use geometry::{Matrix, PageGeometry, Point, Quad, Rect};
