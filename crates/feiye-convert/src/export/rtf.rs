//! Rich Text Format.

use crate::doc_model::{Align, Block, Family, Model, Span};
use feiye_core::Color;
use std::fmt::Write;

pub fn write(m: &Model, breaks: bool) -> Vec<u8> {
    let mut colors: Vec<Color> = vec![Color::BLACK];
    let mut body = String::new();
    let (w, h) = m.pages.first().map_or((612.0, 792.0), |p| (p.width, p.height));
    let margin = super::docx::margin(w);
    let text_width = w - 2.0 * margin;
    for (i, page) in m.pages.iter().enumerate() {
        if i > 0 && breaks {
            body.push_str("\\page\n");
        }
        for b in &page.blocks {
            match b {
                Block::Paragraph(p) => {
                    body.push_str("\\pard\\sa120");
                    if let Some(n) = p.heading {
                        let _ = write!(body, "\\sb160\\keepn\\outlinelevel{}", n - 1);
                    }
                    body.push_str(match p.align {
                        Align::Left => "\\ql",
                        Align::Center => "\\qc",
                        Align::Right => "\\qr",
                    });
                    body.push_str(if p.bullet { "\\fi-360\\li360 \\bullet\\tab " } else { " " });
                    spans(&mut body, &p.spans, &mut colors);
                    body.push_str("\\par\n");
                }
                Block::Table(rows, _) => {
                    for r in rows {
                        body.push_str("\\trowd\\trgaph80");
                        for i in 1..=r.len() {
                            for side in ["t", "l", "b", "r"] {
                                let _ = write!(body, "\\clbrdr{side}\\brdrs\\brdrw10");
                            }
                            let _ = write!(body, "\\cellx{}", (text_width * 20.0 * i as f64 / r.len() as f64) as i64);
                        }
                        body.push_str("\\pard\\intbl ");
                        for c in r {
                            spans(&mut body, c, &mut colors);
                            body.push_str("\\cell ");
                        }
                        body.push_str("\\row\n");
                    }
                    body.push_str("\\pard\\par\n");
                }
                Block::Picture { index, width, height, .. } => {
                    let p = &m.pictures[*index];
                    let k = (text_width / width).min((h - 2.0 * margin) / height).min(1.0);
                    let kind = if p.ext == "jpg" { "jpegblip" } else { "pngblip" };
                    let _ = write!(
                        body,
                        "\\pard\\sa120 {{\\pict\\{kind}\\picw{}\\pich{}\\picwgoal{}\\pichgoal{}\n",
                        p.width,
                        p.height,
                        (width * k * 20.0) as i64,
                        (height * k * 20.0) as i64
                    );
                    for line in p.data.chunks(64) {
                        line.iter().for_each(|b| {
                            let _ = write!(body, "{b:02x}");
                        });
                        body.push('\n');
                    }
                    body.push_str("}\\par\n");
                }
            }
        }
    }
    let mut o = String::from("{\\rtf1\\ansi\\ansicpg1252\\uc1\\deff0{\\fonttbl");
    for (i, (f, kind)) in
        [(Family::Sans, "fswiss"), (Family::Serif, "froman"), (Family::Mono, "fmodern")].iter().enumerate()
    {
        let _ = write!(o, "{{\\f{i}\\{kind} {};}}", f.names().0);
    }
    o.push_str("}{\\colortbl;");
    for c in &colors {
        let _ = write!(o, "\\red{}\\green{}\\blue{};", c.r, c.g, c.b);
    }
    let mut title = String::new();
    escape(&mut title, &m.title);
    let t = |v: f64| (v * 20.0) as i64;
    let _ = writeln!(
        o,
        "}}{{\\info{{\\title {title}}}}}\\paperw{}\\paperh{}\\margl{mm}\\margr{mm}\\margt{mm}\\margb{mm}{}",
        t(w),
        t(h),
        if w > h { "\\landscape" } else { "" },
        mm = t(margin)
    );
    o.push_str(&body);
    o.push('}');
    o.into_bytes()
}

fn spans(o: &mut String, spans: &[Span], colors: &mut Vec<Color>) {
    for s in spans {
        let st = &s.style;
        let color = colors.iter().position(|c| *c == st.color).unwrap_or_else(|| {
            colors.push(st.color);
            colors.len() - 1
        });
        let font = match st.family {
            Family::Sans => 0,
            Family::Serif => 1,
            Family::Mono => 2,
        };
        if let Some(url) = &st.link {
            o.push_str("{\\field{\\*\\fldinst{HYPERLINK \"");
            escape(o, &url.replace('"', "%22"));
            o.push_str("\"}}{\\fldrslt");
        }
        let _ = write!(o, "{{\\f{font}\\fs{}\\cf{}", (st.size * 2.0).round().max(2.0) as i64, color + 1);
        o.push_str(if st.bold { "\\b" } else { "" });
        o.push_str(if st.italic { "\\i" } else { "" });
        o.push(' ');
        escape(o, &s.text);
        o.push('}');
        if st.link.is_some() {
            o.push_str("}}");
        }
    }
}

fn escape(o: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                o.push('\\');
                o.push(c);
            }
            '\t' => o.push_str("\\tab "),
            ' '..='~' => o.push(c),
            c if c < ' ' => {}
            c => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| {
                let _ = write!(o, "\\u{}?", *u as i16);
            }),
        }
    }
}
