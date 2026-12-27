//! Markdown with pictures in a folder next to the file.

use crate::doc_model::{Block, Model, Span};
use crate::files;
use feiye_core::Result;
use std::path::{Path, PathBuf};

pub fn write(m: &Model, path: &Path) -> Result<Vec<PathBuf>> {
    let mut o = String::new();
    let mut names: Vec<Option<String>> = vec![None; m.pictures.len()];
    let mut outputs = files::Outputs::default();
    let folder = format!("{}_files", files::sanitize(&files::stem(path)));
    let dir = path.parent().unwrap_or(Path::new(".")).join(&folder);
    for b in m.pages.iter().flat_map(|p| &p.blocks) {
        match b {
            Block::Paragraph(p) => {
                if let Some(n) = p.heading {
                    o.push_str(&"#".repeat(n as usize));
                    o.push(' ');
                } else if p.bullet {
                    o.push_str("- ");
                }
                let text = spans(&p.spans, p.heading.is_some());
                o.push_str(&guard_start(&text, p.heading.is_none() && !p.bullet));
                o.push_str("\n\n");
            }
            Block::Table(rows, _) => {
                for (i, r) in rows.iter().enumerate() {
                    let cells: Vec<String> = r.iter().map(|c| spans(c, false).replace('|', "\\|")).collect();
                    o.push_str(&format!("| {} |\n", cells.join(" | ")));
                    if i == 0 {
                        o.push_str(&format!("|{}\n", " --- |".repeat(r.len())));
                    }
                }
                o.push('\n');
            }
            Block::Picture { index, .. } => {
                if names[*index].is_none() {
                    let p = &m.pictures[*index];
                    files::check_dir(&dir)?;
                    let (made, mut f) = files::create_new(&dir, &format!("image-{}", index + 1), p.ext)?;
                    std::io::Write::write_all(&mut f, &p.data)?;
                    names[*index] = made.file_name().map(|n| n.to_string_lossy().into_owned());
                    outputs.add(made);
                }
                let name = names[*index].clone().unwrap_or_default();
                o.push_str(&format!("![](<{folder}/{name}>)\n\n"));
            }
        }
    }
    o.truncate(o.trim_end().len());
    o.push('\n');
    files::write(path, o.as_bytes())?;
    let mut all = vec![path.to_path_buf()];
    all.extend(outputs.finish());
    Ok(all)
}

/// Escapes what Markdown would read as a heading, list or quote at the start of a line.
fn guard_start(text: &str, plain: bool) -> String {
    if !plain {
        return text.to_string();
    }
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && text[digits..].starts_with(") ") {
        return format!("{}\\{}", &text[..digits], &text[digits..]);
    }
    if text.starts_with(['#', '>', '+', '-', '=']) {
        format!("\\{text}")
    } else {
        text.to_string()
    }
}

fn spans(spans: &[Span], heading: bool) -> String {
    let mut o = String::new();
    for s in spans {
        let mut text = String::new();
        for c in s.text.replace('\t', "  ").chars() {
            if matches!(c, '\\' | '*' | '_' | '`' | '[' | ']' | '<' | '>') {
                text.push('\\');
            }
            text.push(c);
        }
        // Emphasis marks must touch the words, not the spaces around them.
        let core = text.trim();
        if core.is_empty() {
            o.push_str(&text);
            continue;
        }
        let mark = match (s.style.bold && !heading, s.style.italic) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            _ => "",
        };
        let lead = &text[..text.len() - text.trim_start().len()];
        let trail = &text[text.trim_end().len()..];
        let mut body = format!("{mark}{core}{mark}");
        if let Some(url) = &s.style.link {
            body = format!("[{body}](<{}>)", url.replace(['<', '>', '\n'], ""));
        }
        o.push_str(&format!("{lead}{body}{trail}"));
    }
    o
}
