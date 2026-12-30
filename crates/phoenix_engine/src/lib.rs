//! This is the Phoenix engine: print layout, ink and jobs.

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
