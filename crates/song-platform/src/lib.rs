//! Operating system services behind traits.
//!
//! Porting means implementing [`PrintBackend`], [`Shell`] and [`Ocr`] for the new system and
//! returning them from the functions below. Everything that is not Windows gets portable
//! implementations (CUPS, `xdg-open`, Tesseract).

mod ocr;
mod print;
mod shell;

pub use ocr::{Language, Ocr, OcrImage, OcrPage, OcrWord};
pub use print::papers::{by_size as paper_by_size, standard as standard_papers};
pub use print::{
    Bin, Capabilities, CopyPlan, Duplex, Margins, Media, Paper, PrintBackend, PrintSource, Printer, Ticket, MAX_COPIES,
};
pub use shell::{check_url, OsInfo, Shell};

pub fn printing() -> Box<dyn PrintBackend> {
    #[cfg(windows)]
    return Box::new(print::windows::Gdi);
    #[cfg(not(windows))]
    Box::new(print::cups::Cups)
}

pub fn shell() -> Box<dyn Shell> {
    #[cfg(windows)]
    return Box::new(shell::windows::Explorer);
    #[cfg(not(windows))]
    Box::new(shell::unix::Desktop)
}

/// The system's own text recognition, or Tesseract when it is installed.
pub fn ocr() -> Box<dyn Ocr> {
    #[cfg(windows)]
    {
        let native = ocr::windows::WindowsOcr;
        if native.languages().is_ok_and(|l| !l.is_empty()) {
            return Box::new(native);
        }
    }
    Box::new(ocr::tesseract::Tesseract)
}
