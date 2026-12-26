//! The built-in "Save as PDF" printer.

use feiye_platform::{standard_papers, Capabilities, MAX_COPIES};

pub const PDF_PRINTER: &str = "pdf";

pub fn capabilities() -> Capabilities {
    let papers = standard_papers(0.0);
    Capabilities {
        default_paper: papers[0].id.clone(),
        papers,
        bins: vec![],
        duplex: false,
        color: true,
        collate: true,
        max_copies: MAX_COPIES,
        dpis: vec![72, 150, 300, 600, 1200],
        default_dpi: 300,
    }
}
