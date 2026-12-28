//! The editable document.
//!
//! [`WorkingDoc`] owns the file bytes. Edits run in a transaction ([`Tx`]) that
//! records which objects changed; committing appends just those objects as a PDF
//! incremental update. That makes edits cheap on large files, keeps existing
//! digital signatures intact, and turns undo into "drop the tail".

mod alone;
mod append;
pub mod structure;
pub mod text;
mod working;

pub use alone::alone;
pub use append::{build_section, last_startxref};
pub use lopdf;
pub use working::{Draft, NewProtection, ReuseSecurity, SaveStyle, SealedSource, SecurityChange, State, Tx, WorkingDoc};
