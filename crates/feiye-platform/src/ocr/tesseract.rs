//! The `tesseract` program, when the user has it.

use super::*;
use feiye_core::Error;
use std::io::Write;
use std::process::{Command, Output, Stdio};

pub struct Tesseract;

fn missing() -> Error {
    Error::Unsupported(if cfg!(windows) {
        "Text recognition needs a language with OCR. Add one in Windows Settings > Time & language > Language.".into()
    } else {
        "Text recognition needs Tesseract. Install the \"tesseract-ocr\" package and try again.".into()
    })
}

fn command() -> Command {
    let mut c = Command::new("tesseract");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    // One process per page is already parallel enough; its own threads slow small pages down.
    c.env("OMP_THREAD_LIMIT", "1");
    c
}

fn run(args: &[&str], input: Vec<u8>) -> Result<Output> {
    let mut child = command()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| missing())?;
    let mut stdin = child.stdin.take();
    // Feed from another thread: both pipes can fill up at once.
    let feeder = std::thread::spawn(move || stdin.as_mut().map(|s| s.write_all(&input)));
    let out = child.wait_with_output()?;
    let _ = feeder.join();
    Ok(out)
}

const NAMES: [(&str, &str); 24] = [
    ("eng", "English"), ("deu", "German"), ("fra", "French"), ("spa", "Spanish"), ("ita", "Italian"),
    ("por", "Portuguese"), ("nld", "Dutch"), ("pol", "Polish"), ("ces", "Czech"), ("swe", "Swedish"),
    ("nor", "Norwegian"), ("dan", "Danish"), ("fin", "Finnish"), ("hun", "Hungarian"), ("ron", "Romanian"),
    ("tur", "Turkish"), ("ell", "Greek"), ("rus", "Russian"), ("ukr", "Ukrainian"), ("ara", "Arabic"),
    ("jpn", "Japanese"), ("kor", "Korean"), ("chi_sim", "Chinese (simplified)"), ("chi_tra", "Chinese (traditional)"),
];

impl Ocr for Tesseract {
    fn languages(&self) -> Result<Vec<Language>> {
        let out = run(&["--list-langs"], vec![])?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        // First line is a heading; `osd` detects orientation and is not a language.
        let mut list: Vec<Language> = text
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|l| !l.is_empty() && *l != "osd")
            .map(|id| Language {
                id: id.into(),
                name: NAMES.iter().find(|n| n.0 == id).map_or(id, |n| n.1).into(),
            })
            .collect();
        list.sort_by_key(|l| l.id != "eng");
        Ok(list)
    }
    fn max_side(&self) -> u32 {
        // Its internal limit is 32767.
        30_000
    }
    fn recognize(&self, img: &OcrImage, language: Option<&str>) -> Result<OcrPage> {
        let known = self.languages()?;
        let lang = match language {
            Some(l) => known.iter().find(|k| k.id == l).ok_or_else(|| Error::NotFound(format!("The language \"{l}\" is not installed.")))?,
            None => known.first().ok_or_else(missing)?,
        };
        let mut pgm = format!("P5\n{} {}\n255\n", img.width, img.height).into_bytes();
        pgm.extend_from_slice(img.gray);
        let out = run(&["stdin", "stdout", "-l", &lang.id, "--dpi", &img.dpi.to_string(), "tsv"], pgm)?;
        if !out.status.success() {
            return Err(Error::Unsupported(format!("Text recognition failed: {}", String::from_utf8_lossy(&out.stderr).trim())));
        }
        Ok(OcrPage { words: parse_tsv(&String::from_utf8_lossy(&out.stdout)), angle: 0.0 })
    }
}

/// Columns: level page block par line word left top width height conf text.
fn parse_tsv(tsv: &str) -> Vec<OcrWord> {
    let mut lines: Vec<String> = vec![];
    let mut words = vec![];
    for row in tsv.lines() {
        let c: Vec<&str> = row.splitn(12, '\t').collect();
        if c.len() < 12 || c[0] != "5" || c[11].trim().is_empty() {
            continue;
        }
        // Below this the "words" are specks and picture edges.
        if c[10].parse::<f64>().unwrap_or(0.0) < 20.0 {
            continue;
        }
        let key = c[1..5].join(".");
        if lines.last() != Some(&key) {
            lines.push(key);
        }
        let n = |i: usize| c[i].parse::<f64>().unwrap_or(0.0);
        words.push(OcrWord { text: c[11].trim().into(), rect: [n(6), n(7), n(8), n(9)], line: lines.len() - 1 });
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_words_and_lines() {
        let t = "level\tpage\n5\t1\t1\t1\t1\t1\t10\t20\t30\t8\t96.1\tHello\n5\t1\t1\t1\t1\t2\t45\t20\t30\t8\t90\tworld\n\
                 5\t1\t1\t1\t2\t1\t10\t40\t30\t8\t90\tnext\n5\t1\t1\t1\t2\t2\t10\t40\t3\t8\t3\t~\n";
        let w = parse_tsv(t);
        assert_eq!(w.len(), 3);
        assert_eq!((w[1].text.as_str(), w[1].rect, w[1].line, w[2].line), ("world", [45.0, 20.0, 30.0, 8.0], 0, 1));
    }
}
