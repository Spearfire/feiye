//! This is the Sphinx engine: filling, calculating and creating form fields.

mod appearance;
mod author;
mod calc;
mod dates;
mod exchange;
mod fill;
mod flatten;
mod format;
mod model;
mod patch;
mod script;
mod tree;

pub use author::{create, delete, update};
pub use exchange::{answers, export, fill, import, table, DataFormat};
pub use fill::{reset, set};
pub use flatten::flatten;
pub use model::{Calculate, Choice, Field, FieldValue, FormInfo, Format, Kind, MarkStyle, Op, Special, Xfa};
pub use patch::Patch;

use core_engine::Result;
use atlas_engine::lopdf::Document;

pub fn info(doc: &Document) -> Result<FormInfo> {
    let form = tree::Form::read(doc);
    Ok(FormInfo { fields: form.nodes.len(), xfa: form.xfa })
}

pub fn list(doc: &Document) -> Result<Vec<Field>> {
    Ok(tree::Form::read(doc).fields(doc))
}
