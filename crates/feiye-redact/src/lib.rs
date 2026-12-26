//! Permanent removal of content: redaction, blur and pixelate, sanitising.
//!
//! Nothing here hides anything. Content is taken out of the file and the document is
//! rewritten without its old revisions.
//!
//! What a reader can still learn: the size of a box (roughly how much text was there) and
//! which glyphs a subset font contains. The same words elsewhere, in bookmarks, properties or
//! attachments, are the job of [`sanitize`].

mod apply;
mod clip;
mod effect;
mod find;
mod fonts;
mod images;
mod lexer;
mod remains;
pub mod sanitize;
mod scrub;
mod tags;

pub use apply::{apply, Applied};
pub use effect::{effect, Effect};
pub use find::{find, patterns, PatternInfo};
