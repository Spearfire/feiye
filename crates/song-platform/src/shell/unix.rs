//! Linux, macOS and BSD desktops through their standard command line helpers.

use super::*;
use std::process::{Command, Stdio};

const MAC: bool = cfg!(target_os = "macos");
const DESKTOP_FILE: &str = "song-pdf-viewer.desktop";

pub struct Desktop;

fn start(tool: &str, args: &[&std::ffi::OsStr]) -> Result<()> {
    let child = Command::new(tool).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let mut child = child.map_err(|_| Error::Unsupported(format!("This needs the \"{tool}\" command.")))?;
    // Collect the exit status later so no zombie stays behind.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn output(tool: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(tool).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

impl Shell for Desktop {
    fn info(&self) -> OsInfo {
        let version = if MAC {
            output("sw_vers", &["-productVersion"])
        } else {
            std::fs::read_to_string("/etc/os-release")
                .ok()
                .and_then(|t| t.lines().find_map(|l| Some(l.strip_prefix("PRETTY_NAME=")?.trim_matches('"').to_string())))
        };
        OsInfo {
            os: std::env::consts::OS,
            version: version.unwrap_or_default(),
            default_pdf_app: !MAC && output("xdg-mime", &["query", "default", "application/pdf"]).as_deref() == Some(DESKTOP_FILE),
            scale: None,
        }
    }
    fn open_url(&self, url: &str) -> Result<()> {
        start(if MAC { "open" } else { "xdg-open" }, &[check_url(url)?.as_ref()])
    }
    fn reveal(&self, path: &Path) -> Result<()> {
        let path = existing(path)?.canonicalize()?;
        if MAC {
            return start("open", &["-R".as_ref(), path.as_os_str()]);
        }
        start("xdg-open", &[path.parent().unwrap_or(&path).as_os_str()])
    }
    fn choose_default_app(&self) -> Result<()> {
        if MAC {
            return Err(Error::Unsupported("In Finder, select a PDF, choose Get Info, then Open with and Change All.".into()));
        }
        match output("xdg-mime", &["default", DESKTOP_FILE, "application/pdf"]) {
            Some(_) => Ok(()),
            None => Err(Error::Unsupported("Choose the default PDF app in your desktop's settings.".into())),
        }
    }
    fn font_dirs(&self) -> Vec<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        if MAC {
            return vec!["/System/Library/Fonts".into(), "/Library/Fonts".into(), home.join("Library/Fonts")];
        }
        vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into(), home.join(".local/share/fonts"), home.join(".fonts")]
    }
}
