//! This is the redaction engine: permanent removal of content and metadata.

mod apply;
mod clip;
mod effect;
mod find;
mod fonts;
mod images;
mod remains;
pub mod sanitize;
mod scrub;
mod tags;

pub use apply::{apply, Applied};
pub use effect::{effect, Effect};
pub use find::{find, patterns, PatternInfo};
