//! This is the document engine: the open document, its edits, undo and saving.

mod alone;
mod append;
pub mod structure;
pub mod text;
mod working;

pub use alone::alone;
pub use append::{build_section, last_startxref};
pub use lopdf;
pub use working::{Draft, NewProtection, ReuseSecurity, SaveStyle, SealedSource, SecurityChange, State, Tx, WorkingDoc};
