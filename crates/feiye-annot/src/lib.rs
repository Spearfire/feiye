//! Comments and markup: read, write, appearances, FDF/XFDF, summaries.
//!
//! The annotation dictionary is the single source of truth. [`edit`] turns a [`Props`] patch
//! into dictionary entries, and [`appearance`] draws from the dictionary alone. New comments,
//! edits, comments written by other programs and imported ones therefore all take one path,
//! and entries we do not know about survive.

mod appearance;
mod dict;
mod edit;
mod erase;
mod exchange;
mod flatten;
mod model;
mod picture;
mod read;
mod stamps;
mod summary;

pub use edit::{add, delete, duplicate, reply, set_status, shift, update};
pub use erase::erase;
pub use exchange::{export, import, Format as ExchangeFormat};
pub use flatten::flatten;
pub use model::{Annot, Dash, Kind, LineEnd, Measure, Props, Status};
pub use read::{attachment, list, name, what};
pub use stamps::{list as stamps, preview as stamp_svg, StampInfo};
pub use summary::{summary, Format as SummaryFormat, Options as SummaryOptions, Sort};
