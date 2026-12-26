//! One file per feature area. Each exposes `register(&mut Registry)`.

use crate::Registry;

mod document;
mod annot;
mod form;
mod edit;
mod security;
mod convert;
mod print;
mod view;

pub(crate) fn register(r: &mut Registry) {
    document::register(r);
    annot::register(r);
    form::register(r);
    edit::register(r);
    security::register(r);
    convert::register(r);
    print::register(r);
    view::register(r);
}

/// Final bytes for a save. Files that were opened with a password get their protection back,
/// and are never written in the clear.
pub(crate) fn finish_for_disk(
    w: &mut song_doc::WorkingDoc,
    style: song_doc::SaveStyle,
) -> song_core::Result<Vec<u8>> {
    song_security::protect::seal(w, style)
}
