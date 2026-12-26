//! What the print pipeline needs from an operating system.

#[cfg(not(windows))]
pub mod cups;
pub mod papers;
#[cfg(windows)]
pub mod windows;

use serde::{Deserialize, Serialize};
use feiye_core::Result;
use std::sync::atomic::AtomicBool;

/// `[top, right, bottom, left]` in points: the edge a printer cannot reach.
pub type Margins = [f64; 4];

/// Repeating pages ourselves removes the driver's limit; this one only stops typing mistakes.
pub const MAX_COPIES: u32 = 9999;

#[derive(Debug, Clone, Serialize)]
pub struct Printer {
    pub id: String,
    pub name: String,
    pub default: bool,
    /// Plain words for the user, such as "Ready" or "Out of paper".
    pub status: String,
    pub location: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Paper {
    pub id: String,
    pub name: String,
    /// Portrait size in points.
    pub width: f64,
    pub height: f64,
    pub margins: Margins,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bin {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Capabilities {
    pub papers: Vec<Paper>,
    pub bins: Vec<Bin>,
    pub duplex: bool,
    pub color: bool,
    pub collate: bool,
    pub max_copies: u32,
    pub dpis: Vec<u32>,
    pub default_paper: String,
    pub default_dpi: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Duplex {
    #[default]
    Off,
    /// Turn like a book: flip on the long edge.
    Long,
    /// Turn like a notepad: flip on the short edge.
    Short,
}

/// One sheet of paper and the way it is turned.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// `None` is a custom size.
    pub paper: Option<String>,
    /// Portrait size in points.
    pub width: f64,
    pub height: f64,
    pub landscape: bool,
}

impl Media {
    /// Size as the reader sees it.
    pub fn size(&self) -> (f64, f64) {
        if self.landscape { (self.height, self.width) } else { (self.width, self.height) }
    }
}

/// Everything the driver has to be told.
#[derive(Debug, Clone)]
pub struct Ticket {
    pub printer: String,
    pub job_name: String,
    pub copies: u32,
    pub collate: bool,
    pub duplex: Duplex,
    pub color: bool,
    pub dpi: u32,
    pub bin: Option<String>,
    /// Let the paper size choose the tray.
    pub tray_by_size: bool,
    /// Private driver settings returned by [`PrintBackend::properties`].
    pub driver: Option<Vec<u8>>,
    /// Print into a file instead of to the device.
    pub output: Option<std::path::PathBuf>,
}

/// Finished sheet sides, drawn on demand. Backends pull from it on their own thread.
pub trait PrintSource: Sync {
    fn sides(&self) -> usize;
    fn media(&self, side: usize) -> Media;
    /// Whole side in pixels.
    fn pixels(&self, side: usize, dpi: f64) -> (u32, u32);
    /// Rows `y .. y + rows` as tightly packed RGB.
    fn band(&self, side: usize, dpi: f64, y: u32, rows: u32) -> Result<Vec<u8>>;
    /// All sides as one PDF, for systems whose spooler prefers documents.
    fn document(&self) -> Result<Vec<u8>>;
    /// Called after each printed side. An error stops the job.
    fn progress(&self, done: usize, total: usize) -> Result<()>;
}

/// Calls block and may take seconds on network printers. Never call them from a UI thread.
pub trait PrintBackend: Send + Sync {
    fn printers(&self) -> Result<Vec<Printer>>;
    fn capabilities(&self, printer: &str, driver: Option<&[u8]>) -> Result<Capabilities>;
    /// Unprintable edges for this exact paper and orientation, as displayed.
    fn margins(&self, printer: &str, media: &Media, driver: Option<&[u8]>) -> Result<Margins>;
    /// Shows the driver's own dialog. `None` when the user cancelled.
    fn properties(&self, printer: &str, window: Option<isize>, driver: Option<&[u8]>) -> Result<Option<Vec<u8>>>;
    fn print(&self, ticket: &Ticket, source: &dyn PrintSource, cancel: &AtomicBool) -> Result<()>;
}

/// Who repeats the pages: the driver, or we do. Never both, or the user gets copies squared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyPlan {
    pub driver_copies: u32,
    copies: usize,
    collate: bool,
    sides: usize,
    /// Sides per sheet.
    unit: usize,
}

impl CopyPlan {
    pub fn new(sides: usize, copies: u32, collate: bool, duplex: bool, driver_max: u32, driver_collates: bool) -> CopyPlan {
        let copies = copies.clamp(1, MAX_COPIES);
        let unit = if duplex { 2 } else { 1 };
        let by_driver = copies <= driver_max && (!collate || driver_collates || sides <= unit);
        CopyPlan {
            driver_copies: if by_driver { copies } else { 1 },
            copies: if by_driver { 1 } else { copies as usize },
            collate,
            sides,
            unit,
        }
    }
    fn padded(&self) -> usize {
        self.sides.div_ceil(self.unit) * self.unit
    }
    /// Sides to send. A copy with an odd number of sides gets a blank back so the next starts on fresh paper.
    pub fn len(&self) -> usize {
        self.padded() * self.copies - (self.padded() - self.sides)
    }
    pub fn is_empty(&self) -> bool {
        self.sides == 0
    }
    /// The side to send in position `i`; `None` is a blank.
    pub fn side(&self, i: usize) -> Option<usize> {
        let side = if self.collate {
            i % self.padded()
        } else {
            i / (self.unit * self.copies) * self.unit + i % self.unit
        };
        (side < self.sides).then_some(side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(p: CopyPlan) -> Vec<Option<usize>> {
        (0..p.len()).map(|i| p.side(i)).collect()
    }

    #[test]
    fn driver_or_we_make_copies_but_never_both() {
        let p = CopyPlan::new(3, 2, true, false, 99, true);
        assert_eq!((p.driver_copies, order(p)), (2, vec![Some(0), Some(1), Some(2)]));
        let p = CopyPlan::new(3, 2, true, false, 99, false);
        assert_eq!((p.driver_copies, order(p)), (1, vec![Some(0), Some(1), Some(2), Some(0), Some(1), Some(2)]));
        let p = CopyPlan::new(2, 3, false, false, 1, false);
        assert_eq!((p.driver_copies, order(p)), (1, [0, 0, 0, 1, 1, 1].map(Some).to_vec()));
    }

    #[test]
    fn duplex_copies_start_on_a_fresh_sheet() {
        let p = CopyPlan::new(3, 2, true, true, 1, false);
        assert_eq!(order(p), [Some(0), Some(1), Some(2), None, Some(0), Some(1), Some(2)]);
        let p = CopyPlan::new(3, 2, false, true, 1, false);
        assert_eq!(order(p), [Some(0), Some(1), Some(0), Some(1), Some(2), None, Some(2)]);
    }
}
