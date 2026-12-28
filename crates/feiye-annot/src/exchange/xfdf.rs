//! XFDF (ISO 19444-1): comments as XML.

use super::xml::{self, escape, Node};
use super::{exportable, is_comment, Slots};
use crate::dict as x;
use crate::edit::file_spec;
use crate::read;
use base64::Engine;
use feiye_core::{Error, Point, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use feiye_doc::text;
use feiye_doc::Tx;
use std::collections::HashMap;
use std::fmt::Write;

const FLAGS: [(i64, &str); 10] = [
    (1, "invisible"),
    (1 << 1, "hidden"),
    (1 << 2, "print"),
    (1 << 3, "nozoom"),
    (1 << 4, "norotate"),
    (1 << 5, "noview"),
    (1 << 6, "readonly"),
    (1 << 7, "locked"),
    (1 << 8, "togglenoview"),
    (1 << 9, "lockedcontents"),
];

const ELEMENTS: [(&str, &str); 16] = [
    ("Text", "text"),
    ("Highlight", "highlight"),
    ("Underline", "underline"),
    ("Squiggly", "squiggly"),
    ("StrikeOut", "strikeout"),
    ("Caret", "caret"),
    ("FreeText", "freetext"),
    ("Ink", "ink"),
    ("Line", "line"),
    ("Square", "square"),
    ("Circle", "circle"),
    ("Polygon", "polygon"),
    ("PolyLine", "polyline"),
    ("Stamp", "stamp"),
    ("FileAttachment", "fileattachment"),
    ("Redact", "redact"),
];

fn num(v: f64) -> String {
    let s = format!("{v:.9}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}
fn list(v: &[f64]) -> String {
    v.iter().map(|v| num(*v)).collect::<Vec<_>>().join(",")
}
fn point_list(p: &[Point]) -> String {
    p.iter().map(|p| list(p)).collect::<Vec<_>>().join(";")
}

struct Element {
    attrs: String,
    body: String,
}
impl Element {
    fn attr(&mut self, name: &str, value: impl AsRef<str>) {
        let _ = write!(self.attrs, " {name}=\"{}\"", escape(value.as_ref()));
    }
    fn maybe(&mut self, name: &str, value: Option<String>) {
        if let Some(v) = value {
            self.attr(name, v);
        }
    }
    fn child(&mut self, name: &str, value: &str) {
        let _ = write!(self.body, "<{name}>{}</{name}>", escape(value));
    }
}

pub fn export(doc: &Document, source: &str) -> (Vec<u8>, usize) {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n<annots>\n",
    );
    let mut count = 0;
    for (page, page_id) in doc.page_iter().enumerate() {
        let entries: Vec<_> = exportable(doc, page_id).collect();
        // Relations are by name here, so comments without one get theirs for this file only.
        let names: HashMap<ObjectId, String> = entries
            .iter()
            .filter_map(|e| {
                let id = e.id?;
                Some((id, st::text(doc, e.dict, "NM").unwrap_or_else(|| format!("feiye-{}-{}", id.0, id.1))))
            })
            .collect();
        for e in &entries {
            let subtype = x::subtype(doc, e.dict);
            // Pop-ups travel inside their comment.
            let Some((_, element)) = ELEMENTS.iter().find(|n| n.0 == subtype) else { continue };
            count += is_comment(doc, e.dict) as usize;
            let n = write_annot(doc, page, e, &names);
            let _ = writeln!(out, "<{element}{}>{}</{element}>", n.attrs, n.body);
        }
    }
    let _ = write!(out, "</annots>\n<f href=\"{}\"/>\n</xfdf>\n", escape(source));
    (out.into_bytes(), count)
}

fn write_annot(doc: &Document, page: usize, e: &x::Entry, names: &HashMap<ObjectId, String>) -> Element {
    let d = e.dict;
    let mut n = Element { attrs: String::new(), body: String::new() };
    let string = |k: &str| st::text(doc, d, k);
    let numbers = |k: &str| d.get(k.as_bytes()).ok().map(|o| st::numbers(doc, o)).filter(|v| !v.is_empty());

    n.attr("page", page.to_string());
    n.maybe("rect", numbers("Rect").map(|v| list(&v)));
    n.maybe("color", x::color(doc, d, "C").map(|c| c.to_string().to_uppercase()));
    n.maybe("interior-color", x::color(doc, d, "IC").map(|c| c.to_string().to_uppercase()));
    let flags = x::flags(doc, d);
    n.attr("flags", FLAGS.iter().filter(|f| flags & f.0 != 0).map(|f| f.1).collect::<Vec<_>>().join(","));
    n.maybe("name", e.id.and_then(|id| names.get(&id).cloned()).or_else(|| string("NM")));
    n.maybe("title", string("T"));
    n.maybe("subject", string("Subj"));
    n.maybe("date", string("M"));
    n.maybe("creationdate", string("CreationDate"));
    n.maybe("opacity", st::num(doc, d, "CA").map(num));
    if let Some(parent) = x::reference(d, "IRT").and_then(|id| names.get(&id)) {
        n.attr("inreplyto", parent);
        n.attr("replyType", if x::is_group_member(doc, d) { "group" } else { "reply" });
    }
    n.maybe("statemodel", string("StateModel"));
    n.maybe("state", string("State"));
    n.maybe("IT", st::name(doc, d, "IT"));
    n.maybe("icon", st::name(doc, d, "Name"));
    n.maybe("rotation", st::num(doc, d, "Rotate").map(num));
    n.maybe("fringe", numbers("RD").map(|v| list(&v)));
    n.maybe("coords", numbers("QuadPoints").map(|v| list(&v)));
    n.maybe("symbol", st::name(doc, d, "Sy").filter(|s| s == "P").map(|_| "paragraph".into()));
    n.maybe("overlay-text", string("OverlayText"));

    if d.has(b"BS") || d.has(b"Border") || d.has(b"BE") {
        let (width, dash) = x::border(doc, d);
        n.attr("width", num(width));
        let style = st::dict(doc, d, "BS").and_then(|b| st::name(doc, b, "S"));
        match (x::cloud_intensity(doc, d), dash.is_empty(), style.as_deref()) {
            (Some(i), ..) => {
                n.attr("style", "cloudy");
                n.attr("intensity", num(i));
            }
            (_, false, _) => n.attr("style", "dash"),
            (.., Some("B")) => n.attr("style", "bevelled"),
            (.., Some("I")) => n.attr("style", "inset"),
            (.., Some("U")) => n.attr("style", "underline"),
            _ => n.attr("style", "solid"),
        }
        if !dash.is_empty() {
            n.attr("dashes", list(&dash));
        }
    }
    let subtype = x::subtype(doc, d);
    if let ("Line", Some(l)) = (subtype.as_str(), numbers("L").filter(|l| l.len() >= 4)) {
        n.attr("start", list(&l[..2]));
        n.attr("end", list(&l[2..4]));
        for (key, name) in [("LL", "leaderLength"), ("LLE", "leaderExtend"), ("LLO", "leaderOffset")] {
            n.maybe(name, st::num(doc, d, key).map(num));
        }
        if st::get(doc, d, "Cap").and_then(|o| o.as_bool().ok()) == Some(true) {
            n.attr("caption", "yes");
        }
    }
    if d.has(b"LE") {
        let [head, tail] = x::line_ends(doc, d);
        n.attr("head", head.name());
        if subtype != "FreeText" {
            n.attr("tail", tail.name());
        }
    }
    if matches!(subtype.as_str(), "FreeText" | "Redact") {
        let q = ["left", "centered", "right"];
        n.maybe("justification", st::int(doc, d, "Q").and_then(|i| q.get(i as usize)).map(|s| s.to_string()));
    }
    n.maybe("callout", numbers("CL").map(|v| list(&v)));

    if let Some(c) = string("Contents").filter(|c| !c.is_empty()).or_else(|| string("RC").map(|r| read::plain_text(&r))) {
        n.child("contents", &c);
    }
    for (key, name) in [("DA", "defaultappearance"), ("DS", "defaultstyle")] {
        if let Some(v) = string(key) {
            n.child(name, &v);
        }
    }
    let vertices = x::point_list(doc, d, "Vertices");
    if !vertices.is_empty() {
        n.child("vertices", &point_list(&vertices));
    }
    if subtype == "Ink" {
        n.body += "<inklist>";
        for s in x::strokes(doc, d) {
            n.child("gesture", &point_list(&s));
        }
        n.body += "</inklist>";
    }
    if let Some(m) = st::dict(doc, d, "Measure") {
        write_measure(doc, m, &mut n);
    }
    if subtype == "Stamp" {
        // Comments with artwork of their own are meaningless without it.
        let mut art = String::new();
        if d.get(b"AP").ok().and_then(|ap| xml::object_xml(doc, ap, Some("AP"), &mut art, 0)).is_some() {
            let code = base64::engine::general_purpose::STANDARD.encode(art);
            let _ = write!(n.body, "<appearance>{code}</appearance>");
        }
    }
    if subtype == "FileAttachment" {
        let id = match e.id {
            Some(id) => x::Handle::Object(id),
            None => x::Handle::Inline { page, index: e.index },
        };
        if let Ok((name, data)) = read::attachment(doc, &id.to_string()) {
            n.attr("file", name);
            n.attr("size", data.len().to_string());
            let _ = write!(n.body, "<data MODE=\"RAW\" ENCODING=\"HEX\" LENGTH=\"{}\">{}</data>", data.len(), xml::hex(&data));
        }
    }
    if let Some(p) = st::dict(doc, d, "Popup") {
        if let Some(r) = st::rect(doc, p, "Rect") {
            let open = st::get(doc, p, "Open").and_then(|o| o.as_bool().ok()) == Some(true);
            let open = if open { "yes" } else { "no" };
            let _ = write!(n.body, "<popup page=\"{page}\" rect=\"{}\" open=\"{open}\"/>", list(&<[f64; 4]>::from(r)));
        }
    }
    n
}

const FORMATS: [(&str, &str); 3] = [("X", "xformat"), ("D", "distance"), ("A", "area")];

fn write_measure(doc: &Document, m: &Dictionary, n: &mut Element) {
    let _ = write!(n.body, "<measure rateValue=\"{}\">", escape(&st::text(doc, m, "R").unwrap_or_default()));
    for (key, tag) in FORMATS {
        let formats = st::array(doc, m, key).into_iter().flatten().filter_map(|o| st::as_dict(st::resolve(doc, o)));
        let _ = write!(n.body, "<{tag}>");
        for f in formats {
            let c = st::num(doc, f, "C").unwrap_or(1.0);
            let _ = write!(
                n.body,
                "<numberformat u=\"{}\" c=\"{c}\" f=\"{}\" d=\"{}\"/>",
                escape(&st::text(doc, f, "U").unwrap_or_default()),
                st::name(doc, f, "F").unwrap_or_else(|| "D".into()),
                st::int(doc, f, "D").unwrap_or(100),
            );
        }
        let _ = write!(n.body, "</{tag}>");
    }
    n.body += "</measure>";
}

// ---- reading --------------------------------------------------------------

fn decode(bytes: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>())
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn parse_numbers(s: &str) -> Vec<f64> {
    s.split([',', ';', ' ', '\n', '\r', '\t']).filter_map(|v| v.trim().parse().ok()).filter(|v: &f64| v.is_finite()).collect()
}
fn array(s: &str) -> Object {
    Object::Array(parse_numbers(s).into_iter().map(st::real).collect())
}

pub fn import(tx: &mut Tx, bytes: &[u8]) -> Result<usize> {
    let root = xml::parse(&decode(bytes))?;
    let annots = root
        .child("annots")
        .filter(|_| root.name.eq_ignore_ascii_case("xfdf"))
        .ok_or_else(|| Error::Invalid("This XFDF file holds no comments.".into()))?;
    let mut slots = Slots::new(tx);
    let mut read = vec![];
    for n in &annots.children {
        let Some((subtype, _)) = ELEMENTS.iter().find(|e| n.name.eq_ignore_ascii_case(e.1)) else { continue };
        let Some(page) = n.attr("page").and_then(|p| p.trim().parse::<usize>().ok()) else { continue };
        let Some(d) = read_annot(tx, n, subtype) else { continue };
        let Some(id) = slots.take(tx, page, n.attr("name")) else { continue };
        read.push((page, id, d, n));
    }
    for (page, id, mut d, n) in read {
        if let Some(parent) = n.attr("inreplyto").and_then(|p| slots.find(page, p)).filter(|p| *p != id) {
            d.set("IRT", parent);
            let group = n.attr("replyType").is_some_and(|t| t.eq_ignore_ascii_case("group"));
            d.set("RT", if group { "Group" } else { "R" });
        }
        let popup = n.child("popup").and_then(|p| Some((p, parse_numbers(p.attr("rect")?)))).filter(|p| p.1.len() == 4);
        if let Some((p, rect)) = popup {
            // Bringing a comment up to date must not leave a second pop-up behind.
            let old = tx.get_dictionary(id).ok().and_then(|d| x::reference(d, "Popup"));
            let slot = old.or_else(|| slots.take(tx, page, None));
            if let Some(slot) = slot {
                let open = p.attr("open").is_some_and(|o| o.eq_ignore_ascii_case("yes"));
                let rect: Vec<Object> = rect.into_iter().map(st::real).collect();
                let popup = dictionary! { "Subtype" => "Popup", "Parent" => id, "Rect" => rect, "Open" => open, "F" => 28 };
                slots.put(tx, page, slot, popup);
                d.set("Popup", slot);
            }
        }
        slots.put(tx, page, id, d);
    }
    slots.finish(tx)
}

fn read_annot(tx: &mut Tx, n: &Node, subtype: &str) -> Option<Dictionary> {
    let mut d = dictionary! { "Subtype" => subtype };
    let rect = n.attr("rect").map(parse_numbers).unwrap_or_default();
    let mut strings = |key: &str, v: Option<&str>| {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            d.set(key, text::string(v));
        }
    };
    for (key, name) in [
        ("NM", "name"),
        ("T", "title"),
        ("Subj", "subject"),
        ("M", "date"),
        ("CreationDate", "creationdate"),
        ("StateModel", "statemodel"),
        ("State", "state"),
        ("OverlayText", "overlay-text"),
    ] {
        strings(key, n.attr(name));
    }
    strings("DA", n.child("defaultappearance").map(|c| c.text.trim()));
    strings("DS", n.child("defaultstyle").map(|c| c.text.trim()));
    let rich = || n.child("contents-richtext").map(|r| r.all_text().trim().to_string());
    let contents = n.child("contents").map(Node::all_text).filter(|c| !c.is_empty()).or_else(rich);
    strings("Contents", contents.as_deref());

    for (key, name) in [("C", "color"), ("IC", "interior-color")] {
        if let Some(c) = n.attr(name).and_then(|c| feiye_core::Color::parse(c).ok()) {
            d.set(key, x::color_object(Some(c)));
        }
    }
    if let Some(f) = n.attr("flags") {
        let bits = f.split(',').filter_map(|f| FLAGS.iter().find(|n| n.1.eq_ignore_ascii_case(f.trim()))).map(|f| f.0);
        d.set("F", bits.fold(0, |a, b| a | b));
    }
    for (key, name) in [("IT", "IT"), ("Name", "icon")] {
        if let Some(v) = n.attr(name).or_else(|| (key == "IT").then(|| n.attr("intent")).flatten()) {
            d.set(key, v);
        }
    }
    for (key, name) in
        [("CA", "opacity"), ("Rotate", "rotation"), ("LL", "leaderLength"), ("LLE", "leaderExtend"), ("LLO", "leaderOffset")]
    {
        if let Some(v) = n.attr(name).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite()) {
            d.set(key, st::real(v));
        }
    }
    for (key, name) in [("RD", "fringe"), ("QuadPoints", "coords"), ("CL", "callout")] {
        if let Some(v) = n.attr(name) {
            d.set(key, array(v));
        }
    }
    if n.attr("symbol").is_some_and(|s| s.eq_ignore_ascii_case("paragraph")) {
        d.set("Sy", "P");
    }
    if n.attr("caption").is_some_and(|c| c.eq_ignore_ascii_case("yes")) {
        d.set("Cap", true);
    }
    match n.attr("justification") {
        Some("centered" | "center") => d.set("Q", 1),
        Some("right") => d.set("Q", 2),
        _ => {}
    }
    read_border(n, &mut d);

    if let (Some(a), Some(b)) = (n.attr("start"), n.attr("end")) {
        d.set("L", array(&format!("{a},{b}")));
    }
    if n.attr("head").is_some() || n.attr("tail").is_some() {
        let name = |a: &str| Object::Name(n.attr(a).unwrap_or("None").as_bytes().to_vec());
        d.set("LE", if subtype == "FreeText" { name("head") } else { Object::Array(vec![name("head"), name("tail")]) });
    }
    if let Some(v) = n.child("vertices").map(|v| v.text.as_str()).or(n.attr("vertices")) {
        d.set("Vertices", array(v));
    }
    if let Some(l) = n.child("inklist") {
        let strokes = l.children.iter().filter(|g| g.name.eq_ignore_ascii_case("gesture"));
        d.set("InkList", strokes.map(|g| array(&g.text)).collect::<Vec<_>>());
    }
    if let Some(m) = n.child("measure") {
        d.set("Measure", read_measure(m));
    }
    if let Some(a) = n.child("appearance") {
        let code: String = a.text.chars().filter(|c| !c.is_whitespace()).collect();
        let art = base64::engine::general_purpose::STANDARD.decode(code).ok();
        if let Some(ap) = art.and_then(|a| xml::parse(&decode(&a)).ok()) {
            let ap = xml::dict_from_xml(tx, &ap);
            if ap.has(b"N") {
                d.set("AP", ap);
            }
        }
    }
    if subtype == "FileAttachment" {
        let data = n.child("data")?;
        let mut bytes = xml::unhex(&data.text);
        if data.attr("filter").is_some_and(|f| f.eq_ignore_ascii_case("FlateDecode")) {
            let s = feiye_doc::lopdf::Stream::new(dictionary! { "Filter" => "FlateDecode" }, bytes);
            bytes = read::stream_data(&s).ok()?;
        }
        let fs = file_spec(tx, n.attr("file").unwrap_or("attachment"), bytes);
        d.set("FS", fs);
    }
    if rect.len() == 4 {
        d.set("Rect", rect.into_iter().map(st::real).collect::<Vec<_>>());
    } else {
        // Shapes with coordinates of their own get their rectangle when they are drawn.
        let own = ["QuadPoints", "L", "Vertices", "InkList"].iter().any(|k| d.has(k.as_bytes()));
        own.then(|| d.set("Rect", vec![Object::Integer(0); 4]))?;
    }
    Some(d)
}

fn read_border(n: &Node, d: &mut Dictionary) {
    let style = n.attr("style").map(str::to_ascii_lowercase);
    let width = n.attr("width").and_then(|w| w.trim().parse::<f64>().ok()).filter(|w| *w >= 0.0);
    if style.as_deref() == Some("cloudy") {
        let i = n.attr("intensity").and_then(|i| i.trim().parse::<f64>().ok()).unwrap_or(1.0);
        d.set("BE", dictionary! { "S" => "C", "I" => st::real(i) });
    }
    if style.is_none() && width.is_none() {
        return;
    }
    let dashes = n.attr("dashes").map(parse_numbers).filter(|d| !d.is_empty());
    let mut bs = dictionary! { "W" => st::real(width.unwrap_or(1.0)) };
    bs.set(
        "S",
        match style.as_deref() {
            Some("dash" | "dashed") => "D",
            Some("bevelled" | "beveled") => "B",
            Some("inset") => "I",
            Some("underline") => "U",
            _ if dashes.is_some() => "D",
            _ => "S",
        },
    );
    if let Some(v) = dashes {
        bs.set("D", v.into_iter().map(st::real).collect::<Vec<_>>());
    }
    d.set("BS", bs);
}

fn read_measure(n: &Node) -> Dictionary {
    let mut m = dictionary! { "Type" => "Measure", "Subtype" => "RL" };
    m.set("R", text::string(n.attr("rateValue").unwrap_or_default()));
    for (key, tag) in FORMATS {
        let formats = n.child(tag).map(|f| f.children.as_slice()).unwrap_or_default();
        let list: Vec<Object> = formats
            .iter()
            .map(|f| {
                let mut o = dictionary! { "Type" => "NumberFormat", "U" => text::string(f.attr("u").unwrap_or_default()) };
                o.set("C", Object::Real(f.attr("c").and_then(|c| c.parse().ok()).unwrap_or(1.0)));
                o.set("F", f.attr("f").unwrap_or("D"));
                o.set("D", f.attr("d").and_then(|c| c.parse::<i64>().ok()).unwrap_or(100));
                Object::Dictionary(o)
            })
            .collect();
        if !list.is_empty() {
            m.set(key, list);
        }
    }
    m
}
