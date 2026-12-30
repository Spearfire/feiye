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
mod folder;
mod headings;
mod hidden;
mod inks;
mod lift;
mod measure;
mod named;
mod security;
mod convert;
mod print;
mod recovery;
mod scan;
mod view;

pub(crate) fn register(r: &mut Registry) {
    document::register(r);
    access::register(r);
    annot::register(r);
    batch::register(r);
    fill::register(r);
    folder::register(r);
    headings::register(r);
    hidden::register(r);
    inks::register(r);
    form::register(r);
    edit::register(r);
    lift::register(r);
    measure::register(r);
    security::register(r);
    convert::register(r);
    recovery::register(r);
    print::register(r);
    scan::register(r);
    view::register(r);
}

/// Reads one file of many. A damaged one must not take the work on all the others with it.
pub(crate) fn sturdy<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(Error::Pdf("It is damaged.".into())))
}

pub(crate) fn reason(e: &Error) -> String {
    match e {
        Error::PasswordRequired | Error::BadPassword | Error::CertificatePassword(_) => "It needs a password. Open it, then try again.".into(),
        e => e.to_string(),
    }
}

pub(crate) fn not_open(app: &App, path: &Path) -> Result<()> {
    if app.sessions().iter().any(|s| s.origin.read().path.as_deref() == Some(path)) {
        return Err(Error::Invalid("Choose another name. This would replace a document that is open.".into()));
    }
    Ok(())
}

pub(crate) fn finish_for_disk(
    w: &mut atlas_engine::WorkingDoc,
    style: atlas_engine::SaveStyle,
) -> Result<Vec<u8>> {
    cerberus_engine::protect::seal(w, style)
}
