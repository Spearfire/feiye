//! This is the platform engine: every call into the operating system.

mod ocr;
mod print;
mod shell;

pub use ocr::{Language, Ocr, OcrImage, OcrPage, OcrWord};
pub use print::papers::{by_size as paper_by_size, standard as standard_papers};
pub use print::{
    Bin, Capabilities, CopyPlan, Duplex, Margins, Media, Paper, PrintBackend, PrintSource, Printer, Ticket, MAX_COPIES,
};
#[cfg(windows)]
pub use shell::windows::is_mine;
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
