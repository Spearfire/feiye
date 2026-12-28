//! Export, creation, optimisation and comparison.
//!
//! Everything here reads a document and produces something new, so nothing takes a
//! transaction: the caller decides whether a result becomes a file, a new session or an
//! undoable step. Long jobs report through [`Progress`], which may also cancel them.

mod colorspace;
pub mod compare;
pub mod create;
mod doc_model;
mod drawings;
pub mod export;
mod extract;
mod files;
pub use files::file_name;
mod interpret;
mod layout;
pub mod optimize;
mod outline;
mod parallel;
mod pdfa;
mod pdf_out;
mod picture;
mod raster;
pub mod recolor;
pub mod tagging;
mod encode;

pub use extract::extract_images;
pub use outline::outline;
pub use pdf_out::write_version;
pub use raster::{export_images, ImageColor, ImageExport, ImageFormat};

/// Called with `(done, total)`. Returning an error (usually `Cancelled`) stops the job.
pub type Progress<'a> = &'a dyn Fn(usize, usize) -> feiye_core::Result<()>;

/// Largest amount a single compressed stream may expand to.
pub(crate) const MAX_INFLATE: usize = 512 << 20;
