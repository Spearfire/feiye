//! One file per feature area. Each exposes `register(&mut Registry)`.

use crate::Registry;

mod document;
mod access;
mod annot;
mod batch;
mod form;
mod edit;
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
    security::register(r);
    convert::register(r);
    recovery::register(r);
    print::register(r);
    view::register(r);
}

/// Final bytes for a save. Files that were opened with a password get their protection back,
/// and are never written in the clear.
pub(crate) fn finish_for_disk(
    w: &mut feiye_doc::WorkingDoc,
    style: feiye_doc::SaveStyle,
) -> feiye_core::Result<Vec<u8>> {
    feiye_security::protect::seal(w, style)
}
