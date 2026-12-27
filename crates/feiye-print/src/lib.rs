//! Print layout, ink saving and the print job, independent of the OS.
//!
//! ```text
//! PrintSettings + page sizes --layout--> Plan (sheet sides with placed pages)
//! Plan + document --Job--> bands of pixels (printer, preview) or an imposed PDF
//! ```
//! Preview and paper come out of the same code, so what you see is what you print.

mod annotation_filter;
mod impose;
mod ink;
mod job;
mod layout;
mod ocr_layer;
mod settings;
mod virtual_pdf;

pub use annotation_filter::{filter, needs_filter};
pub use ink::{Effects, InkSaver};
pub use job::{Document, Job, Preview, Running};
pub use layout::{plan, Context, Mark, Placed, Plan, Side};
pub use ocr_layer::add_words;
pub use settings::{Binding, BookletSubset, ColorMode, Content, LayoutKind, Order, Orientation, PrintSettings, SaveInk, SizeMode, Subset};
pub use virtual_pdf::{capabilities as pdf_capabilities, PDF_PRINTER};
