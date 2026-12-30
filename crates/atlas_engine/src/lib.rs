//! This is the Atlas engine: the open document, its edits, undo and saving.

mod alone;
mod append;
mod locked;
pub mod structure;
pub mod text;
mod working;

pub use alone::alone;
pub use append::{build_section, last_startxref};
pub use locked::{key_as_password, load, locked, state_of};
pub use lopdf;
pub use working::{Draft, Lock, NewProtection, ReuseSecurity, SaveStyle, SealedSource, SecurityChange, State, Tx, WorkingDoc};
