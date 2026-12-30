//! This is the Siren engine: comments, drawings, stamps and measurements on a page.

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
pub use read::{attachment, list, name, what, COUNT};
pub use stamps::{list as stamps, preview as stamp_svg, StampInfo};
pub use summary::{summary, Format as SummaryFormat, Options as SummaryOptions, Sort};
