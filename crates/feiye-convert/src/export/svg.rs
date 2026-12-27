//! Pages as SVG: vector shapes, embedded pictures and selectable text.
//!
//! Text uses the reader's fonts, stretched to the width it has in the PDF. Pages that use
//! features SVG viewers would show differently (gradients, patterns, soft masks, unusual
//! fonts, comments) are embedded as a picture with invisible, selectable text on top.

use super::{base64, escape, num, Options, Source};
use crate::doc_model::Piece;
use crate::interpret::{self, Context, Visitor};
use crate::layout::{self, Detail};
use crate::raster::Raster;
use crate::encode::{self, Pixels};
use crate::{files, parallel, picture, Progress};
use lopdf::content::Operation;
use lopdf::{Document, Object, ObjectId, Stream};
use feiye_core::{Color, Error, Matrix, Result};
use feiye_doc::structure as st;
use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// One file per page. With several pages, `name.svg` becomes `name-1.svg`, `name-2.svg`...
pub fn files(s: &Source, path: &Path, pages: &[usize], o: &Options, progress: Progress) -> Result<Vec<PathBuf>> {
    let mut out = files::Outputs::default();
    let dir = path.parent().unwrap_or(Path::new("."));
    each(s, pages, o, progress, |p, svg| {
        let svg = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{svg}");
        if pages.len() == 1 {
            return files::write(path, svg.as_bytes());
        }
        let name = files::page_name("{name}-{page}", &files::stem(path), p, s.view.page_count(), true)?;
        let (made, mut f) = files::create_new(dir, &name, "svg")?;
        out.add(made);
        Ok(std::io::Write::write_all(&mut f, svg.as_bytes())?)
    })?;
    Ok(if pages.len() == 1 { vec![path.to_path_buf()] } else { out.finish() })
}

/// Hands over every page as SVG, in order.
fn each(s: &Source, pages: &[usize], o: &Options, progress: Progress, mut sink: impl FnMut(usize, String) -> Result<()>) -> Result<()> {
    let ids = st::pages(s.doc);
    progress(0, pages.len())?;
    parallel::ordered(
        pages.len(),
        parallel::cores().min(6),
        |n| {
            let p = pages[n];
            let id = *ids.get(p).ok_or_else(|| Error::NotFound(format!("There is no page {}", p + 1)))?;
            page(s, p, id, o, &format!("p{p}"))
        },
        |n, svg| {
            sink(pages[n], svg)?;
            progress(n + 1, pages.len())
        },
    )
}

/// A web page that shows every PDF page exactly as laid out.
pub fn html(s: &Source, title: &str, pages: &[usize], o: &Options, progress: Progress) -> Result<Vec<u8>> {
    let mut out = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<style>\nbody{{margin:0;background:#e5e7eb}}\n\
         svg{{display:block;margin:16px auto;max-width:calc(100% - 32px);height:auto;background:#fff;box-shadow:0 1px 4px #0004}}\n\
         @media print{{body{{background:none}}svg{{margin:0;box-shadow:none;break-after:page}}}}\n</style>\n</head>\n<body>\n",
        escape(title)
    );
    each(s, pages, o, progress, |_, svg| {
        out.push_str(&svg);
        out.push('\n');
        Ok(())
    })?;
    out.push_str("</body>\n</html>\n");
    Ok(out.into_bytes())
}

/// `prefix` keeps ids unique when several pages share a document.
fn page(s: &Source, index: usize, id: ObjectId, o: &Options, prefix: &str) -> Result<String> {
    let g = st::geometry(s.doc, id);
    let pieces = layout::pieces(s.view, s.doc, index, Some(id), &g, Detail::Exact)?;
    let mut d = Drawing {
        source: s,
        base: g.to_display().then(&Matrix([1.0, 0.0, 0.0, -1.0, 0.0, g.height])),
        to_display: g.to_display(),
        height: g.height,
        prefix,
        body: String::new(),
        defs: String::new(),
        path: String::new(),
        pending_clip: None,
        clip: None,
        clips: vec![],
        open: None,
        next_id: 0,
        images: HashMap::new(),
        pieces: pieces.iter().cloned().map(Some).collect(),
        shown: vec![],
        simple: !has_drawn_comments(s.doc, id),
    };
    d.shown = vec![None; d.pieces.len()];
    let ok = d.simple && interpret::page(s.doc, id, &mut d).is_ok() && d.simple;
    let size = format!("width=\"{0}pt\" height=\"{1}pt\" viewBox=\"0 0 {0} {1}\"", num(g.width), num(g.height));
    let head =
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" {size}>\n");
    if ok {
        d.finish();
        return Ok(format!("{head}<defs>\n{}</defs>\n{}</svg>\n", d.defs, d.body));
    }
    let mut body = String::new();
    let r = Raster::new(s.view, index, o.dpi.unwrap_or(150.0), Pixels::Rgb, true)?;
    let mut data = vec![];
    encode::png(&mut data, &r.header, r.rows())?;
    let _ = writeln!(
        body,
        "<image width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" xlink:href=\"data:image/png;base64,{}\"/>",
        num(g.width),
        num(g.height),
        base64(&data)
    );
    for p in pieces {
        text(&mut body, &p, g.height, 0.0);
    }
    Ok(format!("{head}{body}</svg>\n"))
}

/// Comments and fields with an appearance; those are drawn by the engine only.
fn has_drawn_comments(doc: &Document, page: ObjectId) -> bool {
    let Ok(d) = doc.get_dictionary(page) else { return false };
    st::array(doc, d, "Annots").into_iter().flatten().any(|a| {
        st::as_dict(st::resolve(doc, a)).is_some_and(|a| {
            !matches!(st::name(doc, a, "Subtype").as_deref(), Some("Link" | "Popup"))
                && st::dict(doc, a, "AP").is_some()
                && st::int(doc, a, "F").unwrap_or(0) & 2 == 0
        })
    })
}

struct Drawing<'a> {
    source: &'a Source<'a>,
    /// PDF user space to SVG coordinates.
    base: Matrix,
    to_display: Matrix,
    height: f64,
    prefix: &'a str,
    body: String,
    defs: String,
    path: String,
    /// `W` or `W*` waiting for the path to be painted: even-odd?
    pending_clip: Option<bool>,
    clip: Option<usize>,
    clips: Vec<Option<usize>>,
    /// Clip of the currently open group.
    open: Option<usize>,
    next_id: usize,
    images: HashMap<(ObjectId, Color3), Option<String>>,
    pieces: Vec<Option<Piece>>,
    /// Opacity each piece was drawn with, once known.
    shown: Vec<Option<f64>>,
    /// Everything so far can be expressed faithfully.
    simple: bool,
}

type Color3 = [u8; 3];

impl Drawing<'_> {
    fn id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    /// Opens the group for the current clip, closing the previous one.
    fn enter(&mut self) {
        if self.open == self.clip {
            return;
        }
        self.leave();
        if let Some(c) = self.clip {
            let _ = writeln!(self.body, "<g clip-path=\"url(#{}c{c})\">", self.prefix);
        }
        self.open = self.clip;
    }
    fn leave(&mut self) {
        if self.open.take().is_some() {
            self.body.push_str("</g>\n");
        }
    }

    fn matrix(&self, ctm: &Matrix) -> String {
        let m = ctm.then(&self.base).0;
        let v: Vec<String> =
            m.iter().map(|v| format!("{v:.5}").trim_end_matches('0').trim_end_matches('.').to_string()).collect();
        format!("matrix({})", v.join(" "))
    }

    fn add_clip(&mut self, path: &str, ctm: &Matrix, even_odd: bool) {
        let id = self.id();
        let parent = self.clip.map(|c| format!(" clip-path=\"url(#{}c{c})\"", self.prefix)).unwrap_or_default();
        let rule = if even_odd { " clip-rule=\"evenodd\"" } else { "" };
        let _ = writeln!(
            self.defs,
            "<clipPath id=\"{}c{id}\"{parent}><path d=\"{path}\" transform=\"{}\"{rule}/></clipPath>",
            self.prefix,
            self.matrix(ctm)
        );
        self.clip = Some(id);
    }

    fn paint(&mut self, c: &Context, fill: Option<bool>, stroke: bool, close: bool) {
        let s = c.state;
        if close {
            self.path.push('Z');
        }
        let path = std::mem::take(&mut self.path);
        if !path.is_empty() && (fill.is_some() || stroke) {
            if s.soft_mask || (fill.is_some() && s.fill.is_none()) || (stroke && s.stroke.is_none()) {
                self.simple = false;
                return;
            }
            let Some(blend) = blend(&s.blend) else {
                self.simple = false;
                return;
            };
            self.enter();
            let mut a = String::new();
            match (fill, s.fill) {
                (Some(even_odd), Some(color)) => {
                    let _ = write!(a, " fill=\"{color}\"{}", if even_odd { " fill-rule=\"evenodd\"" } else { "" });
                    if s.fill_alpha < 1.0 {
                        let _ = write!(a, " fill-opacity=\"{}\"", num(s.fill_alpha));
                    }
                }
                _ => a.push_str(" fill=\"none\""),
            }
            if let (true, Some(color)) = (stroke, s.stroke) {
                let m = &s.ctm.0;
                let scale = (m[0] * m[3] - m[1] * m[2]).abs().sqrt().max(1e-9);
                // Thinner lines are drawn one device pixel wide by PDF viewers.
                let width = s.line_width.abs().max(0.25 / scale);
                let _ = write!(a, " stroke=\"{color}\" stroke-width=\"{}\"", num5(width));
                if s.stroke_alpha < 1.0 {
                    let _ = write!(a, " stroke-opacity=\"{}\"", num(s.stroke_alpha));
                }
                if s.cap > 0 {
                    let _ = write!(a, " stroke-linecap=\"{}\"", if s.cap == 1 { "round" } else { "square" });
                }
                if s.join > 0 {
                    let _ = write!(a, " stroke-linejoin=\"{}\"", if s.join == 1 { "round" } else { "bevel" });
                } else {
                    let _ = write!(a, " stroke-miterlimit=\"{}\"", num(s.miter.max(1.0)));
                }
                if s.dash.0.iter().sum::<f64>() > 0.0 {
                    let d: Vec<String> = s.dash.0.iter().map(|v| num5(*v)).collect();
                    let _ = write!(a, " stroke-dasharray=\"{}\" stroke-dashoffset=\"{}\"", d.join(" "), num5(s.dash.1));
                }
            }
            let transform = self.matrix(&s.ctm);
            let _ = writeln!(self.body, "<path d=\"{path}\" transform=\"{transform}\"{a}{blend}/>");
        }
        if let Some(even_odd) = self.pending_clip.take() {
            self.add_clip(&path, &s.ctm, even_odd);
        }
    }

    /// Emits the text that starts where this operator starts drawing, so shapes and text
    /// cover each other in the same order as in the PDF.
    fn show(&mut self, c: &Context) {
        let s = c.state;
        if s.mode >= 4 || s.soft_mask || (s.fill.is_none() && s.mode != 3 && s.mode != 1) {
            self.simple = false;
            return;
        }
        if s.font.as_ref().is_some_and(|f| {
            let fonts = st::dict(c.doc, c.resources, "Font");
            let font = fonts.and_then(|d| st::dict(c.doc, d, &String::from_utf8_lossy(&f.name)));
            font.is_some_and(|f| st::name(c.doc, f, "Subtype").as_deref() == Some("Type3"))
        }) {
            self.simple = false;
            return;
        }
        let at = s.text.then(&s.ctm).then(&self.to_display).apply([0.0, 0.0]);
        let near = |p: &Option<Piece>| {
            p.as_ref().is_some_and(|p| (p.origin[0] - at[0]).abs() < 1.5 && (p.origin[1] - at[1]).abs() < 1.5)
        };
        let Some(i) = self.pieces.iter().position(near) else { return };
        let opacity = if s.mode == 3 { 0.0 } else { s.fill_alpha };
        self.enter();
        self.shown[i] = Some(opacity);
        if let Some(p) = self.pieces[i].take() {
            text(&mut self.body, &p, self.height, opacity);
        }
    }

    fn finish(&mut self) {
        self.leave();
        // Pieces in the middle of an operator were not matched; they look like the one before.
        let mut opacity = self.shown.iter().flatten().next().copied().unwrap_or(1.0);
        for i in 0..self.pieces.len() {
            opacity = self.shown[i].unwrap_or(opacity);
            if let Some(p) = self.pieces[i].take() {
                text(&mut self.body, &p, self.height, opacity);
            }
        }
    }
}

fn add_segment(path: &mut String, letter: &str, v: &[f64]) {
    let v: Vec<String> = v.iter().map(|v| num5(*v)).collect();
    path.push_str(letter);
    path.push_str(&v.join(" "));
}

fn num5(v: f64) -> String {
    format!("{v:.5}").trim_end_matches('0').trim_end_matches('.').to_string()
}

fn blend(name: &str) -> Option<String> {
    let css = match name {
        "Normal" | "Compatible" => return Some(String::new()),
        "Multiply" => "multiply",
        "Screen" => "screen",
        "Overlay" => "overlay",
        "Darken" => "darken",
        "Lighten" => "lighten",
        "ColorDodge" => "color-dodge",
        "ColorBurn" => "color-burn",
        "HardLight" => "hard-light",
        "SoftLight" => "soft-light",
        "Difference" => "difference",
        "Exclusion" => "exclusion",
        _ => return None,
    };
    Some(format!(" style=\"mix-blend-mode:{css}\""))
}

fn text(o: &mut String, p: &Piece, height: f64, opacity: f64) {
    let (Some(first), t) = (p.spans.first(), p.text()) else { return };
    let s = &first.style;
    let (x, y) = (p.origin[0], height - p.origin[1]);
    let level = p.angle.abs() < 1.0;
    let _ =
        write!(o, "<text xml:space=\"preserve\" font-family=\"{}\" font-size=\"{}\"", s.family.names().1, num(s.size));
    if level {
        let _ = write!(o, " x=\"{}\" y=\"{}\"", num(x), num(y));
    } else {
        let _ = write!(o, " transform=\"translate({} {}) rotate({})\"", num(x), num(y), num(-p.angle));
    }
    // Quarter turns have an exact length too; other angles keep the natural width.
    let length = if level {
        Some(p.rect.width())
    } else if (p.angle.abs() - 90.0).abs() < 1.0 {
        Some(p.rect.height())
    } else {
        None
    };
    if let Some(l) = length.filter(|_| t.chars().count() > 1) {
        let _ = write!(o, " textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\"", num(l));
    }
    if s.bold {
        o.push_str(" font-weight=\"bold\"");
    }
    if s.italic {
        o.push_str(" font-style=\"italic\"");
    }
    if s.color != Color::BLACK {
        let _ = write!(o, " fill=\"{}\"", s.color);
    }
    if opacity < 1.0 {
        let _ = write!(o, " fill-opacity=\"{}\"", num(opacity));
    }
    let _ = writeln!(o, ">{}</text>", escape(&t));
}

impl Visitor for Drawing<'_> {
    fn op(&mut self, c: &Context, op: &Operation) {
        if !self.simple {
            return;
        }
        let v: Vec<f64> = op.operands.iter().filter_map(st::number).collect();
        let path = &mut self.path;
        let mut add = |letter: &str, v: &[f64]| add_segment(path, letter, v);
        match (op.operator.as_str(), &v[..]) {
            ("m", [_, _]) => add("M", &v),
            ("l", [_, _]) => add("L", &v),
            ("c", [_, _, _, _, _, _]) => add("C", &v),
            ("v", v @ [_, _, _, _]) => {
                // The current point doubles as the first control point.
                let numbers: Vec<f64> = path
                    .rsplit(|c: char| c == ' ' || c.is_ascii_alphabetic())
                    .take(2)
                    .filter_map(|n| n.parse().ok())
                    .collect();
                if let [y, x] = numbers[..] {
                    add_segment(path, "C", &[x, y, v[0], v[1], v[2], v[3]]);
                }
            }
            ("y", &[a, b, c, d]) => add("C", &[a, b, c, d, c, d]),
            ("h", _) => self.path.push('Z'),
            ("re", &[x, y, w, h]) => {
                add("M", &[x, y]);
                add("L", &[x + w, y]);
                add("L", &[x + w, y + h]);
                add("L", &[x, y + h]);
                self.path.push('Z');
            }
            ("W", _) => self.pending_clip = Some(false),
            ("W*", _) => self.pending_clip = Some(true),
            ("n", _) => self.paint(c, None, false, false),
            ("S", _) => self.paint(c, None, true, false),
            ("s", _) => self.paint(c, None, true, true),
            ("f" | "F", _) => self.paint(c, Some(false), false, false),
            ("f*", _) => self.paint(c, Some(true), false, false),
            ("B", _) => self.paint(c, Some(false), true, false),
            ("B*", _) => self.paint(c, Some(true), true, false),
            ("b", _) => self.paint(c, Some(false), true, true),
            ("b*", _) => self.paint(c, Some(true), true, true),
            ("Tj" | "TJ" | "'" | "\"", _) => self.show(c),
            ("sh", _) => self.simple = false,
            _ => {}
        }
    }

    fn save(&mut self, saved: bool) {
        if saved {
            self.clips.push(self.clip);
        } else if let Some(c) = self.clips.pop() {
            self.clip = c;
        }
    }

    fn form(&mut self, c: &Context, form: &Stream, begin: bool) {
        if !begin {
            self.save(false);
            return;
        }
        self.save(true);
        if c.state.soft_mask || (c.state.fill_alpha < 1.0 && form.dict.has(b"Group")) {
            // A group fades as a whole; fading its parts one by one looks different.
            self.simple = false;
        }
        if let Some(b) = st::rect(c.doc, &form.dict, "BBox") {
            let path = format!(
                "M{x} {y}L{r} {y}L{r} {t}L{x} {t}Z",
                x = num5(b.x0),
                y = num5(b.y0),
                r = num5(b.x1),
                t = num5(b.y1)
            );
            self.add_clip(&path, &c.state.ctm, false);
        }
    }

    fn image(&mut self, c: &Context, id: Option<ObjectId>, image: &Stream) {
        if !self.simple {
            return;
        }
        let s = c.state;
        let stencil = st::get(c.doc, &image.dict, "ImageMask").is_some_and(|o| o == &Object::Boolean(true));
        let ink = match (stencil, s.fill) {
            (true, None) => {
                self.simple = false;
                return;
            }
            (true, Some(c)) => c,
            _ => Color::BLACK,
        };
        let Some(blend) = blend(&s.blend).filter(|_| !s.soft_mask) else {
            self.simple = false;
            return;
        };
        // Only pictures with a number can turn up again.
        let key = id.map(|id| (id, [ink.r, ink.g, ink.b]));
        let known = key.and_then(|k| self.images.get(&k).cloned());
        let name = known.unwrap_or_else(|| {
            let made = picture::extract(self.source.engine, c.doc, image, 12e6, ink).ok().map(|p| {
                let number = self.id();
                let name = format!("{}i{number}", self.prefix);
                let _ = writeln!(
                    self.defs,
                    "<image id=\"{name}\" width=\"1\" height=\"1\" preserveAspectRatio=\"none\" xlink:href=\"data:{};base64,{}\"/>",
                    p.mime(),
                    base64(&p.data)
                );
                name
            });
            if let Some(k) = key {
                self.images.insert(k, made.clone());
            }
            made
        });
        let Some(name) = name else { return };
        self.enter();
        // Images fill the unit square with their first row at the top.
        let m = Matrix([1.0, 0.0, 0.0, -1.0, 0.0, 1.0]).then(&s.ctm);
        let opacity = if s.fill_alpha < 1.0 { format!(" opacity=\"{}\"", num(s.fill_alpha)) } else { String::new() };
        let _ = writeln!(self.body, "<use xlink:href=\"#{name}\" transform=\"{}\"{opacity}{blend}/>", self.matrix(&m));
    }
}
