//! One file per feature area. Each exposes `register(&mut Registry)`.

use crate::{App, Registry};
use feiye_core::{Error, Result};
use std::path::Path;

mod document;
mod access;
mod annot;
mod batch;
mod form;
mod edit;
mod lift;
mod measure;
mod security;
mod convert;
mod print;
mod recovery;
mod view;

pub(crate) fn register(r: &mut Registry) {
    document::register(r);
    access::register(r);
    annot::register(r);
    batch::register(r);
    form::register(r);
    edit::register(r);
    lift::register(r);
    measure::register(r);
    security::register(r);
    convert::register(r);
    recovery::register(r);
    print::register(r);
    view::register(r);
}

/// Copies must not replace a file that is open: its tab would go on with something else.
pub(crate) fn not_open(app: &App, path: &Path) -> Result<()> {
    if app.sessions().iter().any(|s| s.origin.read().path.as_deref() == Some(path)) {
        return Err(Error::Invalid("Choose another name. This would replace a document that is open.".into()));
    }
    Ok(())
}

/// Final bytes for a save. Files that were opened with a password get their protection back,
/// and are never written in the clear.
pub(crate) fn finish_for_disk(
    w: &mut feiye_doc::WorkingDoc,
    style: feiye_doc::SaveStyle,
) -> Result<Vec<u8>> {
    feiye_security::protect::seal(w, style)
}
