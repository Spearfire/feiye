//! Desktop integration: links, folders, default app, fonts.

#[cfg(not(windows))]
pub mod unix;
#[cfg(windows)]
pub mod windows;

use serde::Serialize;
use feiye_core::{Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct OsInfo {
    /// `windows`, `macos`, `linux`…
    pub os: &'static str,
    pub version: String,
    /// Whether PDFs open with this program.
    pub default_pdf_app: bool,
    /// Display scale, 1.0 = 96 dpi.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
}

pub trait Shell: Send + Sync {
    fn info(&self) -> OsInfo;
    /// Opens a web or mail link in the user's own program. Everything else is refused.
    fn open_url(&self, url: &str) -> Result<()>;
    /// Shows the file in the file manager.
    fn reveal(&self, path: &Path) -> Result<()>;
    /// Opens the system page where the user picks the default PDF program.
    fn choose_default_app(&self) -> Result<()>;
    fn font_dirs(&self) -> Vec<PathBuf>;
    /// Whether the file carries the mark browsers and mail programs put on downloads.
    fn is_download(&self, path: &Path) -> bool {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::read(stream).is_ok_and(|b| zone(&b).is_some_and(|z| z >= 3))
    }
}

/// `ZoneId` of a mark-of-the-web: 3 is the internet, 4 is untrusted.
fn zone(mark: &[u8]) -> Option<u32> {
    String::from_utf8_lossy(mark).lines().find_map(|l| l.trim().strip_prefix("ZoneId=")?.trim().parse().ok())
}

/// A document can contain any string as a link, and the system would happily start programs or
/// connect to file servers for some of them. Only web and mail addresses pass.
pub fn check_url(url: &str) -> Result<&str> {
    let refuse = || Error::Unsupported("Only web and e-mail links can be opened.".into());
    let url = url.trim();
    let strange = |c: char| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\' | '<' | '>' | '`' | '^' | '|');
    if url.len() > 8192 || url.contains(strange) {
        return Err(refuse());
    }
    let (scheme, rest) = url.split_once(':').ok_or_else(refuse)?;
    let ok = match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => rest.strip_prefix("//").is_some_and(|h| !h.is_empty() && !h.starts_with(['/', '?', '#', ':', '@'])),
        "mailto" => !rest.is_empty() && !rest.starts_with('/'),
        _ => false,
    };
    ok.then_some(url).ok_or_else(refuse)
}

fn existing(path: &Path) -> Result<&Path> {
    if path.exists() { Ok(path) } else { Err(Error::NotFound(format!("{} no longer exists.", path.display()))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_links_pass() {
        for good in ["https://example.com/a?b=c#d", "HTTP://example.com", "mailto:me@example.com?subject=Hi%20there"] {
            assert!(check_url(good).is_ok(), "{good}");
        }
        for bad in [
            "file:///c:/windows/system32/calc.exe", "\\\\server\\share", "//server/share", "javascript:alert(1)",
            "ms-settings:", "http:\\\\server\\x", "https://", "https:///x", "http:evil", "C:\\x.exe", "calc", "search-ms:query=x",
            "https://a b", "mailto:", "mailto:a\" --x", "https://a\r\nb", "ftp://x", "",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_the_download_mark() {
        assert_eq!(zone(b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=about:internet\r\n"), Some(3));
        assert_eq!(zone(b"nothing"), None);
    }
}
