//! This is the Mercury engine: exporting, creating, shrinking and comparing documents.

mod colorspace;
pub mod compare;
pub mod create;
mod doc_model;
mod drawings;
pub mod export;
mod extract;
mod files;
pub mod headings;
pub mod inks;
pub use files::file_name;
mod interpret;
mod layout;
pub mod optimize;
mod outline;
pub mod parallel;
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

pub type Progress<'a> = &'a dyn Fn(usize, usize) -> core_engine::Result<()>;

pub(crate) const MAX_INFLATE: usize = 512 << 20;
