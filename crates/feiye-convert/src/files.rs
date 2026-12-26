//! Output files: names built from patterns, and writes that never leave half a file behind.

use feiye_core::{Error, Result};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Turns text into a file name that is legal on every system.
pub fn sanitize(name: &str) -> String {
    let mut s: String =
        name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).take(150).collect();
    s.truncate(s.trim_end_matches([' ', '.']).len());
    let s = s.trim_start().to_string();
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    match s.is_empty() || device {
        true => format!("_{s}"),
        false => s,
    }
}

/// Fills in `{name}` and `{page}`. With several pages and no `{page}` in the pattern the
/// number is appended, so pages can never replace each other.
pub fn page_name(pattern: &str, name: &str, page: usize, page_count: usize, several: bool) -> Result<String> {
    let mut p = if pattern.trim().is_empty() { "{name}".to_string() } else { pattern.to_string() };
    let rest = p.replace("{name}", "").replace("{page}", "");
    if rest.contains(['{', '}']) {
        return Err(Error::Invalid("File names can only use {name} and {page} as placeholders.".into()));
    }
    if several && !p.contains("{page}") {
        p.push_str("-{page}");
    }
    let width = page_count.to_string().len();
    // `{page}` first: a document may itself be called "{page}".
    let numbered = p.replace("{page}", &format!("{:0width$}", page + 1));
    Ok(sanitize(&numbered.replace("{name}", name)))
}

/// Creates `dir/stem.ext`, or `stem (2).ext` and so on when that already exists.
pub fn create_new(dir: &Path, stem: &str, ext: &str) -> Result<(PathBuf, File)> {
    for n in 1..100_000 {
        let name = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
        let path = dir.join(name);
        match OpenOptions::new().write(true).read(true).create_new(true).open(&path) {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Error::Io(e)),
        }
    }
    Err(Error::Invalid(format!("There are already too many files called {stem} in that folder.")))
}

pub fn check_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| Error::Invalid(format!("Cannot use the folder {}: {e}", dir.display())))
}

/// Files made by one job. Unless the job finishes, they are removed again.
#[derive(Default)]
pub struct Outputs {
    paths: Vec<PathBuf>,
    done: bool,
}

impl Outputs {
    pub fn add(&mut self, p: PathBuf) {
        self.paths.push(p);
    }
    pub fn finish(mut self) -> Vec<PathBuf> {
        self.done = true;
        std::mem::take(&mut self.paths)
    }
}
impl Drop for Outputs {
    fn drop(&mut self) {
        if !self.done {
            for p in &self.paths {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Writes next to `path` and renames once complete, so an existing file is only replaced by
/// a whole one.
pub fn replace(path: &Path, fill: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".feiye-tmp");
    let tmp = PathBuf::from(tmp);
    let run = || -> Result<()> {
        let mut w = BufWriter::with_capacity(1 << 18, File::create(&tmp)?);
        fill(&mut w)?;
        w.flush()?;
        drop(w);
        Ok(std::fs::rename(&tmp, path)?)
    };
    let result = run();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub fn write(path: &Path, data: &[u8]) -> Result<()> {
    replace(path, |w| Ok(w.write_all(data)?))
}

/// A safe file name from a pattern with `{name}` in it.
pub fn file_name(pattern: &str, name: &str) -> Result<String> {
    page_name(pattern, name, 0, 1, false)
}

pub fn stem(path: &Path) -> String {
    path.file_stem().map_or_else(|| "document".into(), |s| s.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_cannot_make_pages_collide_or_escape_the_folder() {
        assert_eq!(page_name("{name}_{page}", "a", 4, 120, true).unwrap(), "a_005");
        assert_eq!(page_name("scan", "a", 4, 9, true).unwrap(), "scan-5");
        assert_eq!(page_name("scan", "a", 4, 9, false).unwrap(), "scan");
        assert_eq!(page_name("../{name}", "x/y", 0, 9, false).unwrap(), ".._x_y");
        assert_eq!(page_name("{name}", "CON", 0, 9, false).unwrap(), "_CON");
        assert!(page_name("{title}", "x", 0, 9, false).is_err());
    }
}
