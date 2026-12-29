use crate::{App, Registry};
use core_engine::{Error, Result};
use std::path::Path;

mod document;
mod access;
mod annot;
mod batch;
mod form;
mod edit;
mod fill;
mod lift;
mod measure;
mod named;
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
    fill::register(r);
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

pub(crate) fn not_open(app: &App, path: &Path) -> Result<()> {
    if app.sessions().iter().any(|s| s.origin.read().path.as_deref() == Some(path)) {
        return Err(Error::Invalid("Choose another name. This would replace a document that is open.".into()));
    }
    Ok(())
}

pub(crate) fn finish_for_disk(
    w: &mut document_engine::WorkingDoc,
    style: document_engine::SaveStyle,
) -> Result<Vec<u8>> {
    security_engine::protect::seal(w, style)
}
