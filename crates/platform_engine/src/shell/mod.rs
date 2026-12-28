#[cfg(not(windows))]
pub mod unix;
#[cfg(windows)]
pub mod windows;

use serde::Serialize;
use core_engine::{Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct OsInfo {
    pub os: &'static str,
    pub version: String,
    pub default_pdf_app: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
}

pub trait Shell: Send + Sync {
    fn info(&self) -> OsInfo;
    fn open_url(&self, url: &str) -> Result<()>;
    fn reveal(&self, path: &Path) -> Result<()>;
    fn choose_default_app(&self) -> Result<()>;
    fn font_dirs(&self) -> Vec<PathBuf>;
}

pub fn check_url(url: &str) -> Result<&str> {
    core_engine::net::check()?;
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
}
