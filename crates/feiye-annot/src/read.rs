//! Annotation dictionaries -> [`Annot`].

use crate::appearance::{direction, text_angle};
use crate::dict::{self as x, Entry, Handle};
use crate::model::{Annot, Kind};
use feiye_core::{Error, PageGeometry, Result};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use feiye_doc::structure as st;
use feiye_doc::text::date_to_iso;
use std::collections::{HashMap, HashSet};

/// All comments, or those of one page, in page and drawing order.
pub fn list(doc: &Document, page: Option<usize>) -> Result<Vec<Annot>> {
    if let Some(i) = page {
        return Ok(page_annots(doc, i, st::page(doc, i)?));
    }
    Ok(doc.page_iter().enumerate().flat_map(|(i, id)| page_annots(doc, i, id)).collect())
}

/// How the comments on one page relate to each other.
pub struct Relations<'a> {
    by_id: HashMap<ObjectId, &'a Dictionary>,
    /// Struck-out selection of each "replace text" caret.
    pub strikes: HashMap<ObjectId, ObjectId>,
    partners: HashSet<ObjectId>,
}

impl<'a> Relations<'a> {
    pub fn new(doc: &Document, entries: &[Entry<'a>]) -> Self {
        let by_id: HashMap<_, _> = entries.iter().filter_map(|e| Some((e.id?, e.dict))).collect();
        let strikes: HashMap<_, _> = entries
            .iter()
            .filter(|e| x::is_group_member(doc, e.dict) && x::subtype(doc, e.dict) == "StrikeOut")
            .filter_map(|e| {
                let caret = x::reference(e.dict, "IRT")?;
                (x::subtype(doc, by_id.get(&caret)?) == "Caret").then_some((caret, e.id?))
            })
            .collect();
        let partners = strikes.values().copied().collect();
        Relations { by_id, strikes, partners }
    }
    /// The comment a reply or review mark belongs to, skipping marks and group members in between.
    pub fn parent(&self, doc: &Document, d: &Dictionary) -> Option<ObjectId> {
        let mut target = x::reference(d, "IRT")?;
        for _ in 0..64 {
            let t = self.by_id.get(&target)?;
            if !(x::is_state(doc, t) || self.partners.contains(&target)) {
                return Some(target);
            }
            target = x::reference(t, "IRT")?;
        }
        None
    }
    pub fn kind(&self, doc: &Document, e: &Entry) -> Option<Kind> {
        match x::kind(doc, e.dict)? {
            Kind::Caret if e.id.is_some_and(|id| self.strikes.contains_key(&id)) => Some(Kind::Replace),
            k => Some(k),
        }
    }
    /// Whether the entry is a comment of its own rather than bookkeeping for another one.
    pub fn is_listed(&self, doc: &Document, e: &Entry) -> bool {
        x::kind(doc, e.dict).is_some()
            && !x::is_state(doc, e.dict)
            && !e.id.is_some_and(|id| self.partners.contains(&id))
    }
}

pub fn page_annots(doc: &Document, page: usize, page_id: ObjectId) -> Vec<Annot> {
    let entries = x::entries(doc, page_id);
    if entries.is_empty() {
        return vec![];
    }
    let rel = Relations::new(doc, &entries);
    let geo = st::geometry(doc, page_id);

    // The latest review mark wins, whoever made it.
    let mut status: HashMap<ObjectId, (String, String)> = HashMap::new();
    for e in entries.iter().filter(|e| x::is_state(doc, e.dict)) {
        if st::text(doc, e.dict, "StateModel").is_some_and(|m| m != "Review") {
            continue;
        }
        let Some(parent) = rel.parent(doc, e.dict) else { continue };
        let when = sortable(&st::text(doc, e.dict, "M").unwrap_or_default());
        let state = st::text(doc, e.dict, "State").unwrap_or_default();
        if status.get(&parent).is_none_or(|(w, _)| *w <= when) {
            status.insert(parent, (when, state));
        }
    }

    entries
        .iter()
        .filter(|e| rel.is_listed(doc, e))
        .filter_map(|e| {
            let mut a = read(doc, page, e, &rel, &geo)?;
            a.status = e.id.and_then(|id| status.get(&id)).map(|s| s.1.clone()).filter(|s| s != "None");
            Some(a)
        })
        .collect()
}

/// Dates compare as text once the time zone is taken out.
pub fn sortable(date: &str) -> String {
    let iso = date_to_iso(date);
    chrono::DateTime::parse_from_rfc3339(&iso).map_or(iso, |t| t.to_utc().format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

/// What these comments are called, to name a change of them.
pub fn what(doc: &Document, ids: &[String]) -> &'static str {
    let kind = |id: &String| {
        let Ok(Handle::Object(id)) = Handle::parse(id) else { return None };
        doc.get_dictionary(id).ok().and_then(|d| x::kind(doc, d))
    };
    name(&ids.iter().map(kind).collect::<Vec<_>>())
}
/// What comments of these kinds are called together.
pub fn name(kinds: &[Option<Kind>]) -> &'static str {
    match kinds {
        [one] => one.map_or("Comment", Kind::label),
        [_, ..] if kinds.iter().all(|k| *k == Some(Kind::Redact)) => "Redaction Marks",
        _ => "Comments",
    }
}

fn read(doc: &Document, page: usize, e: &Entry, rel: &Relations, geo: &PageGeometry) -> Option<Annot> {
    let d = e.dict;
    let kind = rel.kind(doc, e)?;
    let handle = e.id.map_or(Handle::Inline { page, index: e.index }, Handle::Object);
    let text = |k: &str| st::text(doc, d, k).unwrap_or_default();
    let flags = x::flags(doc, d);
    let (width, dash) = x::border(doc, d);
    let free = kind.is_free_text();
    let style = (free || kind.is_measurement() || kind == Kind::Redact).then(|| x::text_style(doc, d));
    let rect = st::rect(doc, d, "Rect").unwrap_or_default();

    let strike = e.id.and_then(|id| rel.strikes.get(&id)).and_then(|s| doc.get_dictionary(*s).ok());
    let quads = if kind.has_quads() {
        let q = x::quads(doc, strike.unwrap_or(d));
        // Marks without corner points cover their whole rectangle.
        Some(if q.is_empty() && kind != Kind::Replace { vec![rect.quad()] } else { q })
    } else {
        None
    };
    let points = (kind.is_two_point() || kind.has_vertices() || kind == Kind::Callout).then(|| x::points(doc, d, kind));
    let measure = kind.is_measurement().then(|| x::measure(doc, d)).flatten().map(|mut m| {
        m.label = Some(x::measure_label(&m, kind, points.as_deref().unwrap_or_default()));
        m.scale /= geo.unit;
        m
    });
    let angle = match kind {
        Kind::Stamp => Some(direction(doc, d, geo)),
        _ if free => Some(text_angle(doc, d).unwrap_or(0.0)),
        _ => None,
    };
    let rotation = angle.map(|a| (geo.rotate as f64 - a).rem_euclid(360.0)).filter(|r| (0.01..359.99).contains(r));
    let reply_to = if x::is_group_member(doc, d) { None } else { rel.parent(doc, d) };
    let name = || st::name(doc, d, "Name").or_else(|| st::text(doc, d, "Name"));

    Some(Annot {
        id: handle.to_string(),
        page,
        kind,
        rect: match kind {
            Kind::Callout => x::inset(doc, d).unwrap_or(rect),
            // Caret and struck-out selection are one comment to the reader.
            Kind::Replace => strike.and_then(|s| st::rect(doc, s, "Rect")).map_or(rect, |r| r.union(&rect)),
            _ => rect,
        },
        quads,
        strokes: (kind == Kind::Ink).then(|| x::strokes(doc, d)),
        color: if free { style.as_ref().and_then(|s| s.outline).filter(|_| width > 0.0) } else { x::color(doc, d, "C") },
        fill: if free { x::color(doc, d, "C") } else { x::color(doc, d, "IC") },
        text_color: style.as_ref().map(|s| s.color),
        opacity: st::num(doc, d, "CA").unwrap_or(1.0).clamp(0.0, 1.0),
        width,
        dash: x::dash_kind(width, &dash),
        line_ends: matches!(
            kind,
            Kind::Line | Kind::Arrow | Kind::Distance | Kind::Polyline | Kind::Perimeter | Kind::Callout
        )
        .then(|| x::line_ends(doc, d)),
        font: style.as_ref().map(|s| s.font),
        font_size: style.as_ref().map(|s| s.size),
        align: style.as_ref().filter(|_| !kind.is_measurement()).map(|s| s.align),
        rotation,
        contents: st::text(doc, d, "Contents")
            .filter(|c| !c.is_empty())
            .or_else(|| st::text(doc, d, "RC").map(|r| plain_text(&r)))
            .unwrap_or_default()
            .replace("\r\n", "\n")
            .replace('\r', "\n"),
        author: text("T"),
        subject: text("Subj"),
        created: st::text(doc, d, "CreationDate").map(|s| date_to_iso(&s)).unwrap_or_default(),
        modified: st::text(doc, d, "M").map(|s| date_to_iso(&s)).unwrap_or_default(),
        // Replies are stored hidden so they do not litter the page; that is not the reader's doing.
        hidden: reply_to.is_none() && flags & (x::F_HIDDEN | x::F_NO_VIEW) != 0,
        reply_to: reply_to.map(|id| Handle::Object(id).to_string()),
        status: None,
        locked: flags & x::F_LOCKED != 0,
        printable: flags & x::F_PRINT != 0,
        icon: match kind {
            Kind::Note => Some(name().unwrap_or_else(|| "Note".into())),
            Kind::File => Some(name().unwrap_or_else(|| "PushPin".into())),
            _ => None,
        },
        stamp: (kind == Kind::Stamp).then(|| name().unwrap_or_else(|| "Draft".into())),
        file_name: (kind == Kind::File).then(|| file_spec(doc, d).map(|f| f.0)).flatten(),
        overlay_text: (kind == Kind::Redact).then(|| st::text(doc, d, "OverlayText")).flatten(),
        points,
        measure,
        editable: kind != Kind::Other && flags & x::F_READ_ONLY == 0,
    })
}

/// Text of a rich-text string, one line per paragraph.
pub fn plain_text(xhtml: &str) -> String {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xhtml);
    let mut out = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Text(t)) => out.push_str(&t.decode().unwrap_or_default()),
            Ok(Event::GeneralRef(r)) => out.push_str(&crate::exchange::entity(&r)),
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"br" => out.push('\n'),
            Ok(Event::End(e)) if e.local_name().as_ref() == b"p" => out.push('\n'),
            Ok(Event::Eof) | Err(_) => return out.trim().to_string(),
            _ => {}
        }
    }
}

/// Name and embedded data of an attachment. The name never contains folders.
fn file_spec<'a>(doc: &'a Document, d: &'a Dictionary) -> Option<(String, Option<&'a Stream>)> {
    let fs = st::get(doc, d, "FS")?;
    let (path, data) = match fs {
        Object::Dictionary(f) => {
            let ef = st::dict(doc, f, "EF");
            let data = ef.and_then(|e| ["UF", "F"].iter().find_map(|k| st::get(doc, e, k)?.as_stream().ok()));
            (st::text(doc, f, "UF").or_else(|| st::text(doc, f, "F"))?, data)
        }
        o => (feiye_doc::text::of(o)?, None),
    };
    let name = path.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    let clean: String = name.chars().filter(|c| !c.is_control() && !"<>\"|?*".contains(*c)).collect();
    Some((if clean.trim_matches(['.', ' ']).is_empty() { "attachment".into() } else { clean }, data))
}

/// The attached file's name and contents.
pub fn attachment(doc: &Document, id: &str) -> Result<(String, Vec<u8>)> {
    let missing = || Error::NotFound("This comment has no file attached to it.".into());
    let d = match Handle::parse(id)? {
        Handle::Object(id) => doc.get_dictionary(id).map_err(|_| missing())?,
        Handle::Inline { page, index } => {
            let all = x::entries(doc, st::page(doc, page)?);
            all.into_iter().find(|e| e.index == index).ok_or_else(missing)?.dict
        }
    };
    let (name, data) = file_spec(doc, d).ok_or_else(missing)?;
    Ok((name, stream_data(data.ok_or_else(missing)?)?))
}

pub fn stream_data(s: &Stream) -> Result<Vec<u8>> {
    if !s.dict.has(b"Filter") {
        return Ok(s.content.clone());
    }
    s.decompressed_content().map_err(|_| Error::Pdf("The attached file is damaged.".into()))
}
