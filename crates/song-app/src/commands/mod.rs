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

/// Final bytes for a save. Files that were opened with a password get their protection back.
pub(crate) fn finish_for_disk(
    w: &mut song_doc::WorkingDoc,
    style: song_doc::SaveStyle,
) -> song_core::Result<Vec<u8>> {
    let bytes = w.export(style)?;
    if w.security().is_some() {
        // Replaced by song-security once that crate is wired in: never write a protected
        // document out in the clear.
        return Err(song_core::Error::Unsupported("Saving protected documents is not wired up yet.".into()));
    }
    Ok(bytes)
}
