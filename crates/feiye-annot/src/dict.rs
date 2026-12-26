//! Reading annotation dictionaries, whoever wrote them.

use crate::model::{Dash, Kind, LineEnd, Measure};
use feiye_content::{Align, Family, Font};
use feiye_core::{Color, Error, Point, Quad, Rect, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;

pub const F_HIDDEN: i64 = 1 << 1;
pub const F_PRINT: i64 = 1 << 2;
pub const F_NO_ZOOM: i64 = 1 << 3;
pub const F_NO_ROTATE: i64 = 1 << 4;
pub const F_NO_VIEW: i64 = 1 << 5;
pub const F_READ_ONLY: i64 = 1 << 6;
pub const F_LOCKED: i64 = 1 << 7;

/// Private bookkeeping on stamps (artwork text) and on their appearance (artwork object).
pub const PRIVATE: &str = "FeiyeStamp";

/// How an annotation is addressed. Some producers write annotations straight into the page's
/// array instead of as objects; those are named by position until their first edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Object(ObjectId),
    Inline { page: usize, index: usize },
}

impl Handle {
    pub fn parse(s: &str) -> Result<Handle> {
        let bad = || Error::Invalid(format!("Not a comment id: {s}"));
        if let Some((p, i)) = s.strip_prefix('@').and_then(|r| r.split_once(':')) {
            return Ok(Handle::Inline { page: p.parse().map_err(|_| bad())?, index: i.parse().map_err(|_| bad())? });
        }
        let (n, g) = s.split_once(' ').ok_or_else(bad)?;
        Ok(Handle::Object((n.parse().map_err(|_| bad())?, g.parse().map_err(|_| bad())?)))
    }
}
impl std::fmt::Display for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Handle::Object(id) => write!(f, "{} {}", id.0, id.1),
            Handle::Inline { page, index } => write!(f, "@{page}:{index}"),
        }
    }
}

pub struct Entry<'a> {
    pub index: usize,
    pub id: Option<ObjectId>,
    pub dict: &'a Dictionary,
}

/// The page's annotations in drawing order, damaged entries skipped.
pub fn entries(doc: &Document, page: ObjectId) -> Vec<Entry<'_>> {
    let Some(list) = doc.get_dictionary(page).ok().and_then(|p| st::array(doc, p, "Annots")) else { return vec![] };
    list.iter()
        .enumerate()
        .filter_map(|(index, o)| {
            let (id, target) = doc.dereference(o).ok()?;
            Some(Entry { index, id, dict: target.as_dict().ok()? })
        })
        .collect()
}

pub fn subtype(doc: &Document, d: &Dictionary) -> String {
    st::name(doc, d, "Subtype").unwrap_or_default()
}
pub fn reference(d: &Dictionary, key: &str) -> Option<ObjectId> {
    d.get(key.as_bytes()).ok()?.as_reference().ok()
}
pub fn flags(doc: &Document, d: &Dictionary) -> i64 {
    st::int(doc, d, "F").unwrap_or(0)
}
pub fn is_group_member(doc: &Document, d: &Dictionary) -> bool {
    d.has(b"IRT") && st::name(doc, d, "RT").as_deref() == Some("Group")
}
/// Review and "checked" marks are stored as hidden notes; they are not comments.
pub fn is_state(doc: &Document, d: &Dictionary) -> bool {
    subtype(doc, d) == "Text" && st::text(doc, d, "State").is_some()
}

/// `None` for links, form fields and pop-ups. A caret that belongs to a struck-out
/// selection is refined to [`Kind::Replace`] by callers that know the whole page.
pub fn kind(doc: &Document, d: &Dictionary) -> Option<Kind> {
    let intent = st::name(doc, d, "IT").unwrap_or_default().to_lowercase();
    Some(match subtype(doc, d).as_str() {
        "Link" | "Widget" | "Popup" | "" => return None,
        "Text" => Kind::Note,
        "Highlight" => Kind::Highlight,
        "Underline" => Kind::Underline,
        "Squiggly" => Kind::Squiggly,
        "StrikeOut" => Kind::Strikeout,
        "Caret" => Kind::Caret,
        "FreeText" => match intent.as_str() {
            "freetextcallout" => Kind::Callout,
            "freetexttypewriter" => Kind::Typewriter,
            _ if d.has(b"CL") => Kind::Callout,
            _ => Kind::Textbox,
        },
        "Ink" => Kind::Ink,
        "Line" => {
            let arrow = |e: &LineEnd| {
                !matches!(e, LineEnd::None | LineEnd::Butt | LineEnd::Slash | LineEnd::Circle | LineEnd::Square | LineEnd::Diamond)
            };
            match intent.as_str() {
                "linedimension" => Kind::Distance,
                "linearrow" => Kind::Arrow,
                _ if line_ends(doc, d).iter().any(arrow) => Kind::Arrow,
                _ => Kind::Line,
            }
        }
        "Square" => Kind::Square,
        "Circle" => Kind::Circle,
        "Polygon" => match intent.as_str() {
            "polygondimension" => Kind::Area,
            "polygoncloud" => Kind::Cloud,
            _ if cloud_intensity(doc, d).is_some() => Kind::Cloud,
            _ => Kind::Polygon,
        },
        "PolyLine" if intent == "polylinedimension" => Kind::Perimeter,
        "PolyLine" => Kind::Polyline,
        "Stamp" => Kind::Stamp,
        "FileAttachment" => Kind::File,
        "Redact" => Kind::Redact,
        _ => Kind::Other,
    })
}

pub fn color(doc: &Document, d: &Dictionary, key: &str) -> Option<Color> {
    Color::from_components(&st::numbers(doc, d.get(key.as_bytes()).ok()?))
}
pub fn color_object(c: Option<Color>) -> Object {
    Object::Array(c.map(|c| c.rgb().map(st::real).to_vec()).unwrap_or_default())
}

/// Line width and dash pattern; `/BS` wins over the older `/Border`.
pub fn border(doc: &Document, d: &Dictionary) -> (f64, Vec<f64>) {
    let sane = |w: f64| if w.is_finite() { w.clamp(0.0, 1000.0) } else { 1.0 };
    let usable = |v: Vec<f64>| if v.iter().any(|x| *x > 0.0) && v.iter().all(|x| *x >= 0.0) { v } else { vec![] };
    if let Some(bs) = st::dict(doc, d, "BS") {
        let dash = match st::name(doc, bs, "S").as_deref() {
            Some("D") => bs.get(b"D").map(|o| st::numbers(doc, o)).unwrap_or_else(|_| vec![3.0]),
            _ => vec![],
        };
        return (sane(st::num(doc, bs, "W").unwrap_or(1.0)), usable(dash));
    }
    match st::array(doc, d, "Border") {
        Some(b) => (
            sane(b.get(2).and_then(|o| st::number(st::resolve(doc, o))).unwrap_or(1.0)),
            usable(b.get(3).map(|o| st::numbers(doc, o)).unwrap_or_default()),
        ),
        None => (1.0, vec![]),
    }
}
pub fn dash_kind(width: f64, dash: &[f64]) -> Dash {
    match *dash {
        [] => Dash::Solid,
        [on, off, ..] if on < off && on <= width.max(0.5) * 1.5 => Dash::Dotted,
        _ => Dash::Dashed,
    }
}
pub fn dash_pattern(width: f64, dash: Dash) -> Vec<f64> {
    let w = width.max(1.0);
    match dash {
        Dash::Solid => vec![],
        Dash::Dashed => vec![3.0 * w, 3.0 * w],
        Dash::Dotted => vec![w, 2.0 * w],
    }
}

/// `/BE` cloudiness, 1 or 2 in practice.
pub fn cloud_intensity(doc: &Document, d: &Dictionary) -> Option<f64> {
    let be = st::dict(doc, d, "BE")?;
    (st::name(doc, be, "S").as_deref() == Some("C")).then(|| st::num(doc, be, "I").unwrap_or(1.0).clamp(0.5, 4.0))
}

pub fn line_ends(doc: &Document, d: &Dictionary) -> [LineEnd; 2] {
    match st::get(doc, d, "LE") {
        Some(Object::Array(a)) => [0, 1].map(|i| {
            a.get(i).and_then(|o| st::resolve(doc, o).as_name().ok()).map_or(LineEnd::None, |n| {
                LineEnd::from_name(&String::from_utf8_lossy(n))
            })
        }),
        Some(Object::Name(n)) => [LineEnd::from_name(&String::from_utf8_lossy(n)), LineEnd::None],
        _ => [LineEnd::None; 2],
    }
}

pub fn point_list(doc: &Document, d: &Dictionary, key: &str) -> Vec<Point> {
    d.get(key.as_bytes()).map(|o| pairs(&st::numbers(doc, o))).unwrap_or_default()
}
fn pairs(n: &[f64]) -> Vec<Point> {
    n.chunks_exact(2).map(|p| [p[0], p[1]]).collect()
}
pub fn strokes(doc: &Document, d: &Dictionary) -> Vec<Vec<Point>> {
    st::array(doc, d, "InkList")
        .map(|l| l.iter().map(|s| pairs(&st::numbers(doc, s))).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default()
}
/// Line end points, polygon vertices or a callout's leader, tip first.
pub fn points(doc: &Document, d: &Dictionary, kind: Kind) -> Vec<Point> {
    match kind {
        k if k.is_two_point() => point_list(doc, d, "L"),
        k if k.has_vertices() => point_list(doc, d, "Vertices"),
        Kind::Callout => point_list(doc, d, "CL"),
        _ => vec![],
    }
}
pub fn quads(doc: &Document, d: &Dictionary) -> Vec<Quad> {
    point_list(doc, d, "QuadPoints").chunks_exact(4).map(|q| normalise_quad([q[0], q[1], q[2], q[3]])).collect()
}

/// Producers disagree on corner order (Acrobat's Z, the spec's ring, and variants).
/// Returns reading order without losing the direction of rotated text.
fn normalise_quad(q: Quad) -> Quad {
    let sub = |a: Point, b: Point| [a[0] - b[0], a[1] - b[1]];
    let cross = |a: Point, b: Point| a[0] * b[1] - a[1] * b[0];
    // The bottom and top edges run the same way in a Z and opposite ways in a ring.
    let (top, other) = (sub(q[1], q[0]), sub(q[3], q[2]));
    let z = if top[0] * other[0] + top[1] * other[1] >= 0.0 { q } else { [q[0], q[1], q[3], q[2]] };
    // The second pair must lie on the right-hand side of the first one's direction.
    if cross(sub(z[1], z[0]), sub(z[2], z[0])) > 0.0 { [z[2], z[3], z[0], z[1]] } else { z }
}

/// `/RD`: insets from `/Rect` to the real shape.
pub fn inset(doc: &Document, d: &Dictionary) -> Option<Rect> {
    let r = st::rect(doc, d, "Rect")?;
    let [l, b, rt, t] = st::numbers(doc, d.get(b"RD").ok()?)[..] else { return None };
    let ok = [l, b, rt, t].iter().all(|v| *v >= 0.0) && l + rt < r.width() && b + t < r.height();
    ok.then(|| Rect::new(r.x0 + l, r.y0 + b, r.x1 - rt, r.y1 - t))
}
pub fn set_inset(d: &mut Dictionary, outer: &Rect, inner: &Rect) {
    let v = [inner.x0 - outer.x0, inner.y0 - outer.y0, outer.x1 - inner.x1, outer.y1 - inner.y1];
    d.set("RD", v.map(|x| st::real(x.max(0.0))).to_vec());
}

// ---- text style -----------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub font: Font,
    pub size: f64,
    pub color: Color,
    /// Text box outline. Shares the default appearance string with the text.
    pub outline: Option<Color>,
    pub align: Align,
}

/// Short font names Acrobat and most libraries use in `/DA`.
const SHORT: [(&str, Family, bool, bool); 12] = [
    ("Helv", Family::Sans, false, false),
    ("HeBo", Family::Sans, true, false),
    ("HeOb", Family::Sans, false, true),
    ("HeBO", Family::Sans, true, true),
    ("TiRo", Family::Serif, false, false),
    ("TiBo", Family::Serif, true, false),
    ("TiIt", Family::Serif, false, true),
    ("TiBI", Family::Serif, true, true),
    ("Cour", Family::Mono, false, false),
    ("CoBo", Family::Mono, true, false),
    ("CoOb", Family::Mono, false, true),
    ("CoBO", Family::Mono, true, true),
];

fn font_from_resource(doc: &Document, name: &str) -> Font {
    if let Some(s) = SHORT.iter().find(|s| s.0 == name) {
        return Font { family: s.1, bold: s.2, italic: s.3 };
    }
    let base = doc
        .catalog()
        .ok()
        .and_then(|c| st::dict(doc, c, "AcroForm"))
        .and_then(|f| st::dict(doc, f, "DR"))
        .and_then(|r| st::dict(doc, r, "Font"))
        .and_then(|f| st::dict(doc, f, name))
        .and_then(|f| st::name(doc, f, "BaseFont"));
    Font::from_name(base.as_deref().unwrap_or(name))
}

pub fn text_style(doc: &Document, d: &Dictionary) -> TextStyle {
    let mut s = TextStyle {
        font: Font::SANS,
        size: 12.0,
        color: Color::BLACK,
        outline: None,
        align: match st::int(doc, d, "Q") {
            Some(1) => Align::Center,
            Some(2) => Align::Right,
            _ => Align::Left,
        },
    };
    let mut fill = None;
    let mut stack: Vec<f64> = vec![];
    let mut resource = String::new();
    let da = st::text(doc, d, "DA").unwrap_or_default().replace('/', " /");
    for tok in da.split_ascii_whitespace() {
        if let Some(n) = tok.strip_prefix('/') {
            resource = n.to_string();
        } else if let Ok(v) = tok.parse::<f64>() {
            stack.push(v);
        } else {
            match tok {
                "g" | "rg" | "k" => fill = Color::from_components(&stack),
                "G" | "RG" | "K" => s.outline = Color::from_components(&stack),
                "Tf" => {
                    s.font = font_from_resource(doc, &resource);
                    s.size = stack.last().copied().unwrap_or(0.0);
                }
                _ => {}
            }
            stack.clear();
        }
    }
    if let Some(c) = fill {
        s.color = c;
        // Acrobat outlines the box in the default appearance's only colour.
        s.outline = s.outline.or(fill);
    }
    if let Some(ds) = st::text(doc, d, "DS") {
        css(&mut s, &ds);
    }
    if !(0.5..=2000.0).contains(&s.size) {
        s.size = 12.0;
    }
    s
}

/// The handful of CSS properties `/DS` may carry.
fn css(s: &mut TextStyle, ds: &str) {
    for (key, value) in ds.split(';').filter_map(|p| p.split_once(':')) {
        let value = value.trim();
        let size = |v: &str| v.strip_suffix("pt").and_then(|n| n.trim().parse::<f64>().ok()).filter(|n| *n > 0.0);
        match key.trim() {
            "color" => s.color = Color::parse(value).unwrap_or(s.color),
            "text-align" => {
                s.align = match value {
                    "center" => Align::Center,
                    "right" => Align::Right,
                    _ => Align::Left,
                }
            }
            "font-size" => s.size = size(value).unwrap_or(s.size),
            "font-weight" => s.font.bold = value.starts_with("bold") || value.parse::<u32>().is_ok_and(|n| n >= 600),
            "font-style" => s.font.italic = matches!(value, "italic" | "oblique"),
            "font-family" => s.font.family = Font::from_name(value).family,
            "font" => {
                let f = Font::from_name(value);
                s.font = f;
                s.size = value.split([' ', ',']).find_map(size).unwrap_or(s.size);
            }
            _ => {}
        }
    }
}

pub fn set_text_style(d: &mut Dictionary, s: &TextStyle) {
    let f = s.font;
    let name = SHORT.iter().find(|x| (x.1, x.2, x.3) == (f.family, f.bold, f.italic)).map_or("Helv", |x| x.0);
    let rgb = |c: Color| c.rgb().map(|v| format!("{:.4}", v).trim_end_matches('0').trim_end_matches('.').to_string()).join(" ");
    let outline = s.outline.map(|c| format!("{} RG ", rgb(c))).unwrap_or_default();
    d.set("DA", Object::string_literal(format!("{outline}{} rg /{name} {} Tf", rgb(s.color), s.size)));
    let family = match f.family {
        Family::Sans => "Helvetica,sans-serif",
        Family::Serif => "'Times New Roman',serif",
        Family::Mono => "'Courier New',monospace",
    };
    let (q, align) = match s.align {
        Align::Left => (0, "left"),
        Align::Center => (1, "center"),
        Align::Right => (2, "right"),
    };
    let weight = if f.bold { "bold " } else { "" };
    let slant = if f.italic { "italic " } else { "" };
    d.set("Q", q);
    let ds = format!("font: {slant}{weight}{}pt {family}; text-align:{align}; color:{}", s.size, s.color);
    d.set("DS", Object::string_literal(ds));
}

// ---- measuring ------------------------------------------------------------

pub fn measure(doc: &Document, d: &Dictionary) -> Option<Measure> {
    let m = st::dict(doc, d, "Measure")?;
    let first = |key| st::array(doc, m, key)?.first().and_then(|o| st::as_dict(st::resolve(doc, o)));
    let (x, dist) = (first("X")?, first("D"));
    let factor = |f: Option<&Dictionary>| f.and_then(|f| st::num(doc, f, "C")).unwrap_or(1.0);
    let main = dist.unwrap_or(x);
    let unit = st::text(doc, main, "U").or_else(|| st::text(doc, x, "U")).unwrap_or_default();
    // `/D` is a power of ten for decimal formats and a denominator for fractions.
    let precision = match st::name(doc, main, "F").as_deref() {
        None | Some("D") => st::num(doc, main, "D").unwrap_or(100.0).max(1.0).log10().round() as u32,
        _ => 2,
    };
    let scale = factor(Some(x)) * factor(dist);
    (scale.is_finite() && scale > 0.0).then_some(Measure { scale, unit, precision: precision.min(8), label: None })
}

pub fn measure_object(m: &Measure) -> Object {
    let format = |unit: &str, factor: f64| {
        let mut f = Dictionary::new();
        f.set("Type", "NumberFormat");
        f.set("U", feiye_doc::text::string(unit));
        f.set("C", Object::Real(factor));
        f.set("F", "D");
        f.set("D", 10i64.pow(m.precision.min(8)));
        // Neither grouping nor a trailing-zero cut, to match the label we draw.
        f.set("RT", Object::string_literal(""));
        f.set("FD", true);
        Object::Array(vec![Object::Dictionary(f)])
    };
    let mut d = Dictionary::new();
    d.set("Type", "Measure");
    d.set("Subtype", "RL");
    d.set("R", feiye_doc::text::string(&format!("1 in = {} {}", trimmed(m.scale * 72.0), m.unit)));
    d.set("X", format(&m.unit, m.scale));
    d.set("D", format(&m.unit, 1.0));
    d.set("A", format(&format!("{}²", m.unit), 1.0));
    Object::Dictionary(d)
}
fn trimmed(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn measure_label(m: &Measure, kind: Kind, pts: &[Point]) -> String {
    let length: f64 = pts.windows(2).map(|w| distance(w[0], w[1])).sum();
    let p = m.precision.min(8) as usize;
    match kind {
        Kind::Area => format!("{:.p$} {}²", polygon_area(pts).abs() * m.scale * m.scale, m.unit),
        _ => format!("{:.p$} {}", length * m.scale, m.unit),
    }
}
pub fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
/// Positive when counter-clockwise.
pub fn polygon_area(p: &[Point]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quads_from_any_producer_read_the_same() {
        let want: Quad = [[0., 10.], [50., 10.], [0., 0.], [50., 0.]];
        let [tl, tr, bl, br] = want;
        for q in [[tl, tr, bl, br], [bl, br, tr, tl], [bl, br, tl, tr], [tl, tr, br, bl]] {
            assert_eq!(normalise_quad(q), want, "{q:?}");
        }
        // Text running up the page keeps its direction.
        let up: Quad = [[0., 0.], [0., 50.], [10., 0.], [10., 50.]];
        assert_eq!(normalise_quad(up), up);
    }

    #[test]
    fn labels() {
        let m = Measure { scale: 0.5, unit: "m".into(), precision: 1, label: None };
        assert_eq!(measure_label(&m, Kind::Distance, &[[0., 0.], [30., 40.]]), "25.0 m");
        assert_eq!(measure_label(&m, Kind::Area, &[[0., 0.], [0., 10.], [10., 10.], [10., 0.]]), "25.0 m²");
    }

    #[test]
    fn styles_round_trip_and_acrobat_strings_parse() {
        let doc = Document::new();
        let mut d = Dictionary::new();
        let s = TextStyle {
            font: Font { family: Family::Serif, bold: true, italic: true },
            size: 9.5,
            color: Color { r: 1, g: 2, b: 200 },
            outline: Some(Color { r: 255, g: 0, b: 0 }),
            align: Align::Right,
        };
        set_text_style(&mut d, &s);
        assert_eq!(text_style(&doc, &d), s);
        let mut d = Dictionary::new();
        d.set("DA", Object::string_literal("0 0 1 rg /Helv 10 Tf"));
        d.set("DS", Object::string_literal("font: bold Helvetica,sans-serif 14.0pt; color:#E52237"));
        let s = text_style(&doc, &d);
        assert_eq!((s.size, s.font.bold, s.color.r, s.outline.unwrap().b), (14.0, true, 0xE5, 255));
    }
}
