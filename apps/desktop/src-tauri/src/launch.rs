//! Which files a command line asks for.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Existing files named by `args`, resolved against `cwd`. Options are ignored.
pub fn files(args: impl Iterator<Item = OsString>, cwd: &Path) -> Vec<PathBuf> {
    args.filter(|a| !a.to_string_lossy().starts_with('-'))
        .map(|a| match a.to_str().and_then(from_file_url) {
            Some(p) => p,
            None => cwd.join(a),
        })
        .filter(|p| p.is_file())
        .collect()
}
/// Only `file://` counts as a URL: `C:\a.pdf` would otherwise parse as scheme "c".
fn from_file_url(s: &str) -> Option<PathBuf> {
    s.get(..7).filter(|p| p.eq_ignore_ascii_case("file://"))?;
    tauri::Url::parse(s).ok()?.to_file_path().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_existing_files_only() {
        let dir = std::env::temp_dir().join(format!("feiye-launch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a b.pdf");
        std::fs::write(&f, b"x").unwrap();
        let url = tauri::Url::from_file_path(&f).unwrap().to_string();
        let args = ["--flag", "a b.pdf", "missing.pdf", url.as_str(), "https://example.com/a.pdf"];
        assert_eq!(files(args.iter().map(Into::into), &dir), vec![f.clone(), f]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
