#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use self::windows::{copy_quietly, harden, mark, zone};

use std::path::Path;

/// What Windows calls the internet in the mark that it puts on downloaded files.
pub const INTERNET: u8 = 3;

pub enum Copied<'a> {
    Text(&'a str),
    /// Four bytes per pixel, blue first, from the top left.
    Picture { width: u32, height: u32, bgra: &'a [u8] },
}

/// Whether opening a file of this kind can run something.
pub fn runs(file: &Path) -> bool {
    const KINDS: &[&str] = &[
        "appinstaller", "application", "appref-ms", "appx", "appxbundle", "bat", "chm", "cmd", "com", "cpl", "dll", "docm", "dotm", "exe", "gadget",
        "hta", "img", "inf", "iso", "jar", "js", "jse", "lnk", "msc", "msi", "msix", "msixbundle", "msp", "mst", "one", "pif", "potm", "ppam", "ppsm",
        "pptm", "ps1", "ps1xml", "psc1", "psd1", "psm1", "py", "pyw", "rdp", "reg", "scf", "scr", "sct", "search-ms", "settingcontent-ms", "sldm",
        "url", "vb", "vbe", "vbs", "vhd", "vhdx", "website", "ws", "wsc", "wsf", "wsh", "xlam", "xll", "xlsb", "xlsm", "xltm",
    ];
    // Windows drops dots and spaces at the end of a name.
    let name = file.file_name().unwrap_or_default().to_string_lossy().trim_end_matches(['.', ' ']).to_ascii_lowercase();
    name.rsplit_once('.').is_some_and(|(_, kind)| KINDS.contains(&kind))
}

#[cfg(not(windows))]
mod elsewhere {
    use super::*;
    use core_engine::{Error, Result};

    pub fn harden() {}
    pub fn zone(_: &Path) -> Option<u8> {
        None
    }
    pub fn mark(_: &Path, _: u8) {}
    pub fn copy_quietly(_: Copied) -> Result<()> {
        Err(Error::Unsupported("Private copying needs Windows.".into()))
    }
}
#[cfg(not(windows))]
pub use elsewhere::{copy_quietly, harden, mark, zone};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_run_are_known() {
        for f in ["a.exe", "Invoice.pdf.EXE", "b.lnk. ", "macro.xlsm", "c.ps1"] {
            assert!(runs(Path::new(f)), "{f}");
        }
        for f in ["a.pdf", "table.xlsx", "exe", "notes.txt", "exe.png"] {
            assert!(!runs(Path::new(f)), "{f}");
        }
    }
}
