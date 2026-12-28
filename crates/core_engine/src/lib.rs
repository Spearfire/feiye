//! This is the core engine: shared types, geometry and errors.

mod color;
mod error;
mod geometry;
pub mod net;

pub use color::Color;
pub use error::{Error, Result};
pub use geometry::{Matrix, PageGeometry, Point, Quad, Rect};
