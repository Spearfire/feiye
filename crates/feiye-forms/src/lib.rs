//! AcroForm fields: filling, formatting, calculation, data exchange, authoring.
//!
//! [`tree`] reads the field tree into plain values. Everything else works from that:
//! [`fill`] changes values, [`appearance`] draws them, [`author`] changes the fields
//! themselves, [`exchange`] moves data in and out. Scripts are never executed; the
//! standard ones Acrobat writes are recognised by [`script`] and done natively.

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
pub use exchange::{export, import, DataFormat};
pub use fill::{reset, set};
pub use flatten::flatten;
pub use model::{Calculate, Choice, Field, FieldValue, FormInfo, Format, Kind, MarkStyle, Op, Special, Xfa};
pub use patch::Patch;

use feiye_core::Result;
use feiye_doc::lopdf::Document;

/// How many fields there are and whether the file carries an XFA form.
pub fn info(doc: &Document) -> Result<FormInfo> {
    let form = tree::Form::read(doc);
    Ok(FormInfo { fields: form.nodes.len(), xfa: form.xfa })
}

/// Every visible widget, in tab order.
pub fn list(doc: &Document) -> Result<Vec<Field>> {
    Ok(tree::Form::read(doc).fields(doc))
}
