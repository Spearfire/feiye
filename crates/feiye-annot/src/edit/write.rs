//! Props -> dictionary entries. Only touches keys the props mention.

use crate::dict as x;
use crate::model::{Dash, Kind, LineEnd, Measure, Props};
use feiye_core::{Color, PageGeometry};
use feiye_doc::lopdf::{Dictionary, Document, Object};
use feiye_doc::structure as st;
use feiye_doc::text;

/// `/Subtype` and `/IT`.
pub fn subtype(kind: Kind) -> Option<(&'static str, Option<&'static str>)> {
    Some(match kind {
        Kind::Note => ("Text", None),
        Kind::Highlight => ("Highlight", None),
        Kind::Underline => ("Underline", None),
        Kind::Squiggly => ("Squiggly", None),
        Kind::Strikeout => ("StrikeOut", None),
        Kind::Caret => ("Caret", None),
        Kind::Replace => ("Caret", Some("Replace")),
        Kind::Textbox => ("FreeText", None),
        Kind::Callout => ("FreeText", Some("FreeTextCallout")),
        Kind::Typewriter => ("FreeText", Some("FreeTextTypeWriter")),
        Kind::Ink => ("Ink", None),
        Kind::Line => ("Line", None),
        Kind::Arrow => ("Line", Some("LineArrow")),
        Kind::Square => ("Square", None),
        Kind::Circle => ("Circle", None),
        Kind::Polygon => ("Polygon", None),
        Kind::Polyline => ("PolyLine", None),
        Kind::Cloud => ("Polygon", Some("PolygonCloud")),
        Kind::Stamp => ("Stamp", None),
        Kind::File => ("FileAttachment", None),
        Kind::Redact => ("Redact", None),
        Kind::Distance => ("Line", Some("LineDimension")),
        Kind::Perimeter => ("PolyLine", Some("PolyLineDimension")),
        Kind::Area => ("Polygon", Some("PolygonDimension")),
        Kind::Angle => ("PolyLine", Some("PolyLineAngle")),
        Kind::Other => return None,
    })
}

const fn rgb(v: u32) -> Color {
    Color { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 }
}

/// Fills in what a new comment leaves out.
pub fn defaults(kind: Kind, p: &mut Props) {
    let color = match kind {
        Kind::Note | Kind::Highlight => rgb(0xFFD100),
        Kind::Underline | Kind::Squiggly => rgb(0x16A34A),
        Kind::Caret | Kind::Replace | Kind::File => rgb(0x1D4ED8),
        Kind::Stamp => p
            .stamp
            .as_deref()
            .or(Some("Approved"))
            .and_then(crate::stamps::find)
            .and_then(|s| Color::parse(s.color).ok())
            .unwrap_or(rgb(0x1D4ED8)),
        _ => rgb(0xDC2626),
    };
    // Typewriter text has no outline: a plain "colour" can only mean the text.
    if kind == Kind::Typewriter {
        if let (None, Some(Some(c))) = (p.text_color, p.color) {
            p.text_color = Some(c);
        }
        p.color = Some(None);
        p.width = Some(0.0);
    }
    if kind == Kind::Textbox {
        p.color.get_or_insert(None);
    }
    if kind == Kind::Stamp && p.color == Some(None) {
        p.color = None;
    }
    let color = p.color.get_or_insert(Some(color)).unwrap_or(color);
    p.width.get_or_insert(if kind == Kind::Ink { 2.0 } else { 1.0 });
    p.dash.get_or_insert(Dash::Solid);
    p.subject.get_or_insert_with(|| kind.label().into());
    p.contents.get_or_insert_with(String::new);
    p.author.get_or_insert_with(String::new);
    let arrow = LineEnd::ClosedArrow;
    match kind {
        Kind::Line | Kind::Polyline | Kind::Perimeter => {
            p.line_ends.get_or_insert([LineEnd::None; 2]);
        }
        Kind::Arrow => {
            p.line_ends.get_or_insert([LineEnd::None, arrow]);
        }
        Kind::Distance => {
            p.line_ends.get_or_insert([arrow; 2]);
        }
        Kind::Callout => {
            p.line_ends.get_or_insert([arrow, LineEnd::None]);
            p.fill.get_or_insert(Some(Color::WHITE));
        }
        Kind::Redact => {
            p.fill.get_or_insert(Some(Color::BLACK));
        }
        Kind::Note => {
            p.icon.get_or_insert_with(|| "Comment".into());
        }
        Kind::File => {
            p.icon.get_or_insert_with(|| "PushPin".into());
        }
        Kind::Stamp => {
            p.stamp.get_or_insert_with(|| if p.image_data.is_some() || p.image_path.is_some() { "CustomImage" } else { "Approved" }.into());
        }
        _ => {}
    }
    if matches!(kind, Kind::Line | Kind::Arrow | Kind::Distance | Kind::Polyline | Kind::Perimeter) {
        // Solid arrowheads unless asked otherwise.
        p.fill.get_or_insert(Some(color));
    }
    if kind.is_measurement() {
        p.measure.get_or_insert_with(Measure::default);
        p.text_color.get_or_insert(color);
        p.font_size.get_or_insert(9.0);
    }
    if kind.is_free_text() || kind == Kind::Redact {
        p.text_color.get_or_insert(if kind == Kind::Redact { Color::WHITE } else { Color::BLACK });
        p.font_size.get_or_insert(if kind == Kind::Redact { 10.0 } else { 12.0 });
    }
}

pub fn moves(p: &Props) -> bool {
    p.rect.is_some() || p.quads.is_some() || p.points.is_some() || p.strokes.is_some() || p.rotation.is_some()
}
/// Changes that show, other than position.
pub fn restyles(p: &Props) -> bool {
    p.color.is_some()
        || p.fill.is_some()
        || p.text_color.is_some()
        || p.opacity.is_some()
        || p.width.is_some()
        || p.dash.is_some()
        || p.line_ends.is_some()
        || p.font.is_some()
        || p.font_size.is_some()
        || p.align.is_some()
        || p.icon.is_some()
        || p.stamp.is_some()
        || p.measure.is_some()
        || p.image_data.is_some()
        || p.image_path.is_some()
}

const NOTE_ICONS: [&str; 15] = [
    "Comment", "Note", "Help", "Key", "Insert", "NewParagraph", "Paragraph", "Check", "Circle", "Cross", "RightArrow",
    "RightPointer", "Star", "UpArrow", "UpLeftArrow",
];
const FILE_ICONS: [&str; 4] = ["PushPin", "Paperclip", "Graph", "Tag"];

fn icon_name(kind: Kind, s: &str) -> String {
    let key = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let known: &[&str] = if kind == Kind::File { &FILE_ICONS } else { &NOTE_ICONS };
    known.iter().find(|n| key(n) == key(s)).map_or_else(|| s.to_string(), |n| n.to_string())
}

pub fn apply(doc: &Document, d: &mut Dictionary, kind: Kind, p: &Props, geo: &PageGeometry) {
    let free = kind.is_free_text();
    for (key, value) in [("Contents", &p.contents), ("T", &p.author), ("Subj", &p.subject), ("OverlayText", &p.overlay_text)] {
        if let Some(v) = value {
            d.set(key, text::string(v));
        }
    }
    // The rich-text copy would win over what we just wrote.
    if p.contents.is_some() || (free && restyles(p)) {
        d.remove(b"RC");
    }
    if let Some(o) = p.opacity {
        d.set("CA", st::real(o.clamp(0.0, 1.0)));
    }
    let mut flags = x::flags(doc, d);
    let mut flag = |on: Option<bool>, set: i64, clear: i64| {
        if let Some(on) = on {
            flags = if on { flags | set } else { flags & !clear };
        }
    };
    flag(p.locked, x::F_LOCKED, x::F_LOCKED);
    flag(p.printable, x::F_PRINT, x::F_PRINT);
    // Replies are always stored hidden; see `Annot::hidden`.
    if !d.has(b"IRT") || x::is_group_member(doc, d) {
        flag(p.hidden, x::F_HIDDEN, x::F_HIDDEN | x::F_NO_VIEW);
    }
    d.set("F", flags);

    border(doc, d, kind, p);
    if free {
        if let Some(c) = p.fill {
            d.set("C", x::color_object(c));
        }
    } else {
        if let Some(c) = p.color {
            d.set("C", x::color_object(c));
        }
        match p.fill {
            Some(Some(c)) => d.set("IC", x::color_object(Some(c))),
            Some(None) => {
                d.remove(b"IC");
            }
            None => {}
        }
    }
    if free || kind.is_measurement() || kind == Kind::Redact {
        text_style(doc, d, free, p);
    }
    if let Some(e) = p.line_ends {
        let name = |e: LineEnd| Object::Name(e.name().into());
        d.set("LE", if kind == Kind::Callout { name(e[0]) } else { Object::Array(e.map(name).to_vec()) });
    }
    if let Some(i) = &p.icon {
        d.set("Name", icon_name(kind, i).as_str());
    }
    if let Some(s) = &p.stamp {
        d.set("Name", s.as_str());
    }
    if let (Some(r), true) = (p.rotation, free || kind == Kind::Stamp) {
        let r = if free { (r / 90.0).round() * 90.0 } else { r };
        d.set("Rotate", st::real((geo.rotate as f64 - r).rem_euclid(360.0)));
    } else if free && !d.has(b"Rotate") && !d.has(b"AP") {
        d.set("Rotate", geo.rotate as i64);
    }
    if let Some(m) = &p.measure {
        if m.scale.is_finite() && m.scale > 0.0 {
            forget_label(doc, d, kind);
            d.set("Measure", x::measure_object(&Measure { scale: m.scale * geo.unit, ..m.clone() }));
        }
    }
    shape(d, kind, p);
}

fn border(doc: &Document, d: &mut Dictionary, kind: Kind, p: &Props) {
    if matches!(kind, Kind::Note | Kind::File | Kind::Stamp | Kind::Caret) || kind.has_quads() {
        return;
    }
    let (old_width, old_dash) = x::border(doc, d);
    let mut width = p.width.map(|w| if w.is_finite() { w.clamp(0.0, 200.0) } else { 1.0 });
    if kind.is_free_text() {
        // "No outline" can only be stored as a zero width, because the outline shares the text's colour.
        match p.color {
            Some(None) if kind == Kind::Callout => {}
            Some(None) => width = Some(0.0),
            Some(Some(_)) if width.unwrap_or(old_width) == 0.0 && kind != Kind::Typewriter => width = Some(1.0),
            _ => {}
        }
    }
    if width.is_none() && p.dash.is_none() {
        return;
    }
    let w = width.unwrap_or(old_width);
    let dash = p.dash.unwrap_or_else(|| x::dash_kind(old_width, &old_dash));
    let pattern = x::dash_pattern(w, dash);
    let mut bs = st::dict(doc, d, "BS").cloned().unwrap_or_default();
    bs.set("Type", "Border");
    bs.set("W", st::real(w));
    if pattern.is_empty() {
        bs.set("S", "S");
        bs.remove(b"D");
    } else {
        bs.set("S", "D");
        bs.set("D", pattern.into_iter().map(st::real).collect::<Vec<_>>());
    }
    d.set("BS", bs);
    d.remove(b"Border");
    if matches!(kind, Kind::Square | Kind::Circle) && x::cloud_intensity(doc, d).is_none() {
        // Described the old outline's thickness.
        d.remove(b"RD");
    }
}

fn text_style(doc: &Document, d: &mut Dictionary, free: bool, p: &Props) {
    let outline = p.color.filter(|_| free);
    if d.has(b"DA")
        && p.font.is_none()
        && p.font_size.is_none()
        && p.align.is_none()
        && p.text_color.is_none()
        && outline.is_none()
    {
        return;
    }
    let mut s = x::text_style(doc, d);
    s.font = p.font.unwrap_or(s.font);
    s.size = p.font_size.filter(|v| (1.0..=1000.0).contains(v)).unwrap_or(s.size);
    s.align = p.align.unwrap_or(s.align);
    s.color = p.text_color.unwrap_or(s.color);
    if let Some(c) = outline {
        s.outline = c;
    }
    x::set_text_style(d, &s);
}

/// Measurements show their value as the comment text until the user writes their own.
pub fn forget_label(doc: &Document, d: &mut Dictionary, kind: Kind) {
    let label = x::measure(doc, d).map(|m| x::measure_label(&m, kind, &x::points(doc, d, kind)));
    if label.is_some() && label == st::text(doc, d, "Contents") {
        d.remove(b"Contents");
    }
}

fn numbers(pts: impl IntoIterator<Item = [f64; 2]>) -> Object {
    Object::Array(pts.into_iter().flatten().map(st::exact).collect())
}

fn shape(d: &mut Dictionary, kind: Kind, p: &Props) {
    if let (Some(q), true) = (&p.quads, kind.has_quads() && kind != Kind::Replace) {
        d.set("QuadPoints", numbers(q.iter().flatten().copied()));
    }
    if let Some(pts) = &p.points {
        match kind {
            k if k.is_two_point() && pts.len() >= 2 => d.set("L", numbers([pts[0], pts[pts.len() - 1]])),
            k if k.has_vertices() => {
                d.set("Vertices", numbers(pts.iter().copied()));
                d.remove(b"Path");
            }
            // The leader has at most one knee.
            Kind::Callout if pts.len() >= 2 => {
                let ends = if pts.len() == 2 { pts.clone() } else { vec![pts[0], pts[1], pts[pts.len() - 1]] };
                d.set("CL", numbers(ends));
            }
            _ => {}
        }
    }
    if let (Some(s), Kind::Ink) = (&p.strokes, kind) {
        d.set("InkList", s.iter().filter(|s| !s.is_empty()).map(|s| numbers(s.iter().copied())).collect::<Vec<_>>());
        d.remove(b"Path");
    }
    if let Some(r) = &p.rect {
        d.set("Rect", st::rect_object(r));
    }
}
