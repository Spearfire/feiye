//! Document editing: pages, bookmarks, attachments, layers, links, properties, page
//! decorations and page content. See the `edit` section of docs/COMMANDS.md.
//!
//! Reading functions take `&Document`, changing functions take `&mut Tx`. Functions that
//! build a new file return a [`feiye_doc::WorkingDoc`], so the caller decides how it is saved.

pub mod attach;
pub mod content;
pub mod decor;
mod dest;
mod fields;
mod import;
pub mod info;
pub mod labels;
pub mod layers;
pub mod links;
pub mod new_doc;
pub mod outline;
pub mod pages;
mod picture;
mod tree;
mod util;

pub use dest::Target;
pub use import::Source;
pub use picture::is_image;
pub use util::selection;
