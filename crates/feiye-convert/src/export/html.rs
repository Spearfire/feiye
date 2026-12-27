//! One self-contained HTML file; pictures are embedded.

use super::{base64, escape, num};
use crate::doc_model::{Align, Block, Model, Span};
use feiye_core::Color;
use std::fmt::Write;

pub fn write(m: &Model, breaks: bool) -> Vec<u8> {
    let mut o = String::new();
    let family = m.pages.iter().flat_map(|p| &p.blocks).find_map(|b| match b {
        Block::Paragraph(p) if p.heading.is_none() => p.spans.first().map(|s| s.style.family),
        _ => None,
    });
    let family = family.unwrap_or(crate::doc_model::Family::Sans).names().1;
    let _ = write!(
        o,
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width\">\n\
         <title>{}</title>\n<style>\nbody{{max-width:48em;margin:2em auto;padding:0 1em;font:{}pt/1.45 {family};color:#000}}\n\
         img{{max-width:100%;height:auto}}\ntable{{border-collapse:collapse;margin:1em 0}}\ntd{{border:1px solid #bbb;padding:.25em .6em;vertical-align:top}}\n\
         section+section{{border-top:1px solid #ddd;margin-top:2em;padding-top:1em}}\n@media print{{section+section{{border:0;break-before:page}}}}\n</style>\n</head>\n<body>\n",
        escape(&m.title),
        num(m.body_size),
    );
    for page in &m.pages {
        if breaks {
            o.push_str("<section>\n");
        }
        let mut list = false;
        for b in &page.blocks {
            let item = matches!(b, Block::Paragraph(p) if p.bullet);
            if item != list {
                o.push_str(if item { "<ul>\n" } else { "</ul>\n" });
                list = item;
            }
            match b {
                Block::Paragraph(p) => {
                    let tag = match (p.heading, p.bullet) {
                        (Some(n), _) => format!("h{n}"),
                        (_, true) => "li".into(),
                        _ => "p".into(),
                    };
                    let align = match p.align {
                        Align::Left => "",
                        Align::Center => " style=\"text-align:center\"",
                        Align::Right => " style=\"text-align:right\"",
                    };
                    let _ = write!(o, "<{tag}{align}>");
                    spans(&mut o, &p.spans, m.body_size, p.heading.is_some());
                    let _ = writeln!(o, "</{tag}>");
                }
                Block::Table(rows, _) => {
                    o.push_str("<table>\n");
                    for r in rows {
                        o.push_str("<tr>");
                        for c in r {
                            o.push_str("<td>");
                            spans(&mut o, c, m.body_size, false);
                            o.push_str("</td>");
                        }
                        o.push_str("</tr>\n");
                    }
                    o.push_str("</table>\n");
                }
                Block::Picture { index, width, .. } => {
                    let p = &m.pictures[*index];
                    let _ = writeln!(
                        o,
                        "<p><img alt=\"\" style=\"width:{}pt\" src=\"data:{};base64,{}\"></p>",
                        num(*width),
                        p.mime(),
                        base64(&p.data)
                    );
                }
            }
        }
        if list {
            o.push_str("</ul>\n");
        }
        if breaks {
            o.push_str("</section>\n");
        }
    }
    o.push_str("</body>\n</html>\n");
    o.into_bytes()
}

fn spans(o: &mut String, spans: &[Span], body: f64, heading: bool) {
    for s in spans {
        let st = &s.style;
        let mut css = String::new();
        if st.color != Color::BLACK && st.link.is_none() {
            let _ = write!(css, "color:{};", st.color);
        }
        if (st.size - body).abs() > 0.6 {
            let _ = write!(css, "font-size:{}pt;", num(st.size));
        }
        let mut close = vec![];
        if let Some(url) = &st.link {
            let _ = write!(o, "<a href=\"{}\">", escape(url));
            close.push("</a>");
        }
        // Headings are bold by themselves.
        if st.bold && !heading {
            o.push_str("<b>");
            close.push("</b>");
        }
        if st.italic {
            o.push_str("<i>");
            close.push("</i>");
        }
        if !css.is_empty() {
            let _ = write!(o, "<span style=\"{css}\">");
            close.push("</span>");
        }
        o.push_str(&escape(&s.text).replace('\t', "&emsp;"));
        close.iter().rev().for_each(|c| o.push_str(c));
    }
}
