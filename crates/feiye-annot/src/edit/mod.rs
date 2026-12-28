//! Creating and changing comments. Every function runs inside one transaction, so each call
//! is one undo step no matter how many comments it touches.

mod geometry;
mod write;

use crate::appearance as ap;
use crate::dict::{self as x, Handle};
use crate::model::{Annot, Kind, Props, Status};
use crate::picture::{self, Picture};
use crate::read::{self, Relations};
use crate::stamps;
use feiye_core::{Color, Error, Matrix, PageGeometry, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use feiye_doc::structure as st;
use feiye_doc::{text, Tx};
use std::collections::{BTreeMap, HashSet};

/// A comment and the page it is on.
#[derive(Clone, Copy)]
pub struct Target {
    pub id: ObjectId,
    pub page: usize,
    pub page_id: ObjectId,
}

pub fn raw_annots(doc: &Document, page: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page).ok().and_then(|p| st::array(doc, p, "Annots")).cloned().unwrap_or_default()
}
/// The array may be shared with another page, so the page always gets its own.
pub fn set_annots(tx: &mut Tx, page: ObjectId, list: Vec<Object>) -> Result<()> {
    let d = tx.dict_mut(page)?;
    if list.is_empty() {
        d.remove(b"Annots");
    } else {
        d.set("Annots", list);
    }
    Ok(())
}
pub fn append_annots(tx: &mut Tx, page: ObjectId, ids: &[ObjectId]) -> Result<()> {
    let mut list = raw_annots(tx, page);
    list.extend(ids.iter().map(|id| Object::Reference(*id)));
    set_annots(tx, page, list)
}

/// Resolves ids to objects. Comments stored inside the page's array become objects first.
fn locate(tx: &mut Tx, ids: &[String]) -> Result<Vec<Target>> {
    let gone = || Error::NotFound("That comment no longer exists.".into());
    let handles = ids.iter().map(|s| Handle::parse(s)).collect::<Result<Vec<_>>>()?;
    let mut found: BTreeMap<ObjectId, Target> = BTreeMap::new();
    let wanted: HashSet<ObjectId> =
        handles.iter().filter_map(|h| if let Handle::Object(id) = h { Some(*id) } else { None }).collect();
    if !wanted.is_empty() {
        for (page, page_id) in tx.page_iter().enumerate() {
            let list = tx.get_dictionary(page_id).ok().and_then(|p| st::array(tx, p, "Annots"));
            for id in list.into_iter().flatten().filter_map(|o| o.as_reference().ok()) {
                if wanted.contains(&id) {
                    found.entry(id).or_insert(Target { id, page, page_id });
                }
            }
            if found.len() == wanted.len() {
                break;
            }
        }
    }
    let mut out = vec![];
    for h in handles {
        out.push(match h {
            Handle::Object(id) => *found.get(&id).ok_or_else(gone)?,
            Handle::Inline { page, index } => {
                let page_id = st::page(tx, page)?;
                let mut list = raw_annots(tx, page_id);
                let slot = list.get_mut(index).ok_or_else(gone)?;
                let id = match slot {
                    Object::Reference(id) => *id,
                    Object::Dictionary(d) => {
                        let id = tx.add(std::mem::take(d));
                        *slot = Object::Reference(id);
                        set_annots(tx, page_id, list)?;
                        id
                    }
                    _ => return Err(gone()),
                };
                Target { id, page, page_id }
            }
        });
    }
    Ok(out)
}

fn read_back(tx: &Tx, targets: &[Target]) -> Vec<Annot> {
    let mut pages: BTreeMap<usize, Vec<Annot>> = BTreeMap::new();
    for t in targets {
        pages.entry(t.page).or_insert_with(|| read::page_annots(tx, t.page, t.page_id));
    }
    targets
        .iter()
        .filter_map(|t| {
            let id = Handle::Object(t.id).to_string();
            pages.get(&t.page)?.iter().find(|a| a.id == id).cloned()
        })
        .collect()
}
fn read_one(tx: &Tx, t: Target) -> Result<Annot> {
    read_back(tx, &[t]).pop().ok_or_else(|| Error::NotFound("That comment no longer exists.".into()))
}

/// What the caller needs to know about a comment before touching it.
struct Context {
    kind: Kind,
    dict: Dictionary,
    geo: PageGeometry,
    /// Struck-out selection of a "replace text" comment.
    strike: Option<ObjectId>,
}

fn context(tx: &Tx, t: Target) -> Result<Context> {
    let entries = x::entries(tx, t.page_id);
    let rel = Relations::new(tx, &entries);
    let e = entries.iter().find(|e| e.id == Some(t.id)).filter(|e| rel.is_listed(tx, e));
    let e = e.ok_or_else(|| Error::NotFound("That comment no longer exists.".into()))?;
    Ok(Context {
        kind: rel.kind(tx, e).unwrap_or(Kind::Other),
        dict: e.dict.clone(),
        geo: st::geometry(tx, t.page_id),
        strike: rel.strikes.get(&t.id).copied(),
    })
}
fn refuse_locked(tx: &Tx, d: &Dictionary) -> Result<()> {
    let f = x::flags(tx, d);
    if f & (x::F_LOCKED | x::F_READ_ONLY) != 0 {
        return Err(Error::NotPermitted("this comment is locked.".into()));
    }
    Ok(())
}

/// Identifies a comment across exports, imports and copies of the file.
pub fn unique_name() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let part = || RandomState::new().build_hasher().finish();
    let (a, b) = (part(), part());
    format!("{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}", a >> 32, a >> 16 & 0xFFFF, a & 0xFFF, b >> 52, b & 0xFFFF_FFFF_FFFF)
}

// ---- add ------------------------------------------------------------------

pub fn add(tx: &mut Tx, annots: Vec<Props>) -> Result<Vec<Annot>> {
    let mut made = vec![];
    let mut per_page: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    let pages = st::pages(tx);
    for p in annots {
        let page = p.page.ok_or_else(|| Error::Invalid("A comment needs a page.".into()))?;
        let page_id = *pages.get(page).ok_or_else(|| Error::NotFound(format!("There is no page {}", page + 1)))?;
        let ids = create(tx, p, page_id)?;
        made.push(Target { id: ids[0], page, page_id });
        per_page.entry(page_id).or_default().extend(ids);
    }
    for (page, ids) in per_page {
        append_annots(tx, page, &ids)?;
    }
    Ok(read_back(tx, &made))
}

fn new_dict(subtype: &str, page: ObjectId, intent: Option<&str>) -> Dictionary {
    let now = Object::string_literal(text::now());
    let mut d = dictionary! {
        "Type" => "Annot", "Subtype" => subtype, "P" => page, "NM" => Object::string_literal(unique_name()),
        "M" => now.clone(), "CreationDate" => now, "F" => x::F_PRINT };
    if let Some(i) = intent {
        d.set("IT", i);
    }
    d
}

/// Returns the new comment's object followed by any partners.
fn create(tx: &mut Tx, mut p: Props, page: ObjectId) -> Result<Vec<ObjectId>> {
    let kind = p.kind.ok_or_else(|| Error::Invalid("A comment needs a kind.".into()))?;
    let (subtype, intent) = write::subtype(kind)
        .ok_or_else(|| Error::Unsupported("This kind of comment cannot be created.".into()))?;
    let geo = st::geometry(tx, page);
    write::defaults(kind, &mut p);

    let mut d = new_dict(subtype, page, intent);
    if kind == Kind::Cloud {
        d.set("BE", dictionary! { "S" => "C", "I" => 1 });
    }
    if let Some(parent) = &p.reply_to {
        if let Handle::Object(id) = Handle::parse(parent)? {
            d.set("IRT", id);
            d.set("RT", "R");
            d.set("F", x::F_HIDDEN | x::F_PRINT | x::F_NO_ZOOM | x::F_NO_ROTATE);
        }
    }
    if kind == Kind::Stamp {
        place_stamp(tx, &mut d, &mut p, &geo)?;
    }
    if kind == Kind::File {
        attach_file(tx, &mut d, &p)?;
    }
    geometry::place(kind, &mut p, &geo);
    write::apply(tx, &mut d, kind, &p, &geo);
    let strike = (kind == Kind::Replace).then(|| {
        let mut s = new_dict("StrikeOut", page, Some("StrikeOutTextEdit"));
        write::apply(tx, &mut s, Kind::Strikeout, &strike_props(&p), &geo);
        s
    });
    geometry::settle(tx, &mut d, kind, &geo);
    let id = tx.add(d);
    ap::refresh(tx, id, &geo)?;
    let mut made = vec![id];
    if let Some(mut s) = strike {
        s.set("IRT", id);
        s.set("RT", "Group");
        let s = tx.add(s);
        ap::refresh(tx, s, &geo)?;
        made.push(s);
    }
    Ok(made)
}

/// The part of a "replace text" change that concerns its struck-out selection.
fn strike_props(p: &Props) -> Props {
    Props {
        quads: p.quads.clone(),
        color: p.color,
        opacity: p.opacity,
        author: p.author.clone(),
        hidden: p.hidden,
        printable: p.printable,
        locked: p.locked,
        ..Default::default()
    }
}

fn picture_of(p: &Props) -> Result<Option<Picture>> {
    if let Some(data) = &p.image_data {
        return picture::from_base64(data).map(Some);
    }
    p.image_path.as_ref().map(|f| picture::decode(std::fs::read(f)?)).transpose()
}

fn place_stamp(tx: &mut Tx, d: &mut Dictionary, p: &mut Props, geo: &PageGeometry) -> Result<()> {
    let picture = picture_of(p)?;
    let angle = geo.rotate as f64 - p.rotation.unwrap_or(0.0);
    d.set("Rotate", st::real(angle.rem_euclid(360.0)));
    if let Some(pic) = picture {
        let (art, w, h) = ap::image_art(tx, pic);
        let s = (216.0 / w).min(216.0 / h).min(1.0);
        p.rect = Some(geometry::stamp_rect(p.rect, w * s, h * s, p.rotation, geo));
        p.stamp.get_or_insert_with(|| "CustomImage".into());
        ap::set_art(d, art, None);
        return Ok(());
    }
    let label = stamp_label(p.stamp.as_deref().unwrap_or("Approved"), p.author.as_deref().unwrap_or(""));
    let (w, h) = ap::natural_size(&label);
    let rect = geometry::stamp_rect(p.rect, w, h, p.rotation, geo);
    p.rect = Some(rect);
    let color = p.color.flatten().unwrap_or(Color::BLACK);
    // At quarter turns the artwork is drawn to fill the box, so it is never distorted.
    let (w, h) = if (angle.rem_euclid(90.0)) < 0.05 {
        let f = ap::Frame::new(&rect, angle);
        (f.w, f.h)
    } else {
        (w, h)
    };
    let art = ap::label_art(tx, &label, color, w, h);
    ap::set_art(d, art, Some(&label));
    Ok(())
}

fn stamp_label(id: &str, author: &str) -> ap::Label {
    match stamps::find(id) {
        Some(s) => ap::Label { id: s.id.into(), text: s.label.into(), sub: stamps::fill_tokens(s.sub, author) },
        // Anything else is the user's own wording; a second line becomes the small print.
        None => {
            let filled = stamps::fill_tokens(id, author);
            let (text, sub) = filled.split_once('\n').unwrap_or((&filled, ""));
            ap::Label { id: id.into(), text: text.into(), sub: sub.into() }
        }
    }
}

fn attach_file(tx: &mut Tx, d: &mut Dictionary, p: &Props) -> Result<()> {
    let path = p.file_path.as_ref().ok_or_else(|| Error::Invalid("Choose a file to attach.".into()))?;
    let data = std::fs::read(path)?;
    let own_name = || path.file_name().map(|n| n.to_string_lossy().into_owned());
    let name = p.file_name.clone().or_else(own_name).unwrap_or_else(|| "attachment".into());
    let fs = file_spec(tx, &name, data);
    d.set("FS", fs);
    Ok(())
}
pub fn file_spec(tx: &mut Tx, name: &str, data: Vec<u8>) -> ObjectId {
    let size = data.len() as i64;
    let mut stream: Stream = picture::deflated(dictionary! { "Type" => "EmbeddedFile" }, data);
    stream.dict.set("Params", dictionary! { "Size" => size, "ModDate" => Object::string_literal(text::now()) });
    let file = tx.add(stream);
    tx.add(dictionary! {
        "Type" => "Filespec", "F" => text::string(name), "UF" => text::string(name),
        "EF" => dictionary! { "F" => file, "UF" => file } })
}

/// Gives a comment that arrived without an appearance one of ours.
pub fn ensure_drawn(tx: &mut Tx, id: ObjectId, geo: &PageGeometry) -> Result<()> {
    let d = tx.get_dictionary(id).map_err(Error::pdf)?.clone();
    if ap::normal_appearance(tx, &d).is_some() {
        return Ok(());
    }
    if x::kind(tx, &d) == Some(Kind::Stamp) {
        let name = st::name(tx, &d, "Name").unwrap_or_else(|| "Draft".into());
        let label = stamp_label(&name, &st::text(tx, &d, "T").unwrap_or_default());
        let color = stamps::find(&name).and_then(|s| Color::parse(s.color).ok()).or(x::color(tx, &d, "C"));
        let rect = st::rect(tx, &d, "Rect").unwrap_or_default();
        let (w, h) = ap::natural_size(&label);
        let f = ap::Frame::new(&rect, ap::direction(tx, &d, geo));
        let (w, h) = if rect.is_empty() { (w, h) } else { (f.w, f.h) };
        let art = ap::label_art(tx, &label, color.unwrap_or(Color::BLACK), w, h);
        ap::set_art(tx.dict_mut(id)?, art, Some(&label));
    }
    ap::refresh(tx, id, geo)
}

// ---- change ---------------------------------------------------------------

pub fn update(tx: &mut Tx, ids: &[String], patch: &Props) -> Result<Vec<Annot>> {
    let targets = locate(tx, ids)?;
    for t in &targets {
        change(tx, *t, patch.clone())?;
    }
    Ok(read_back(tx, &targets))
}

fn change(tx: &mut Tx, t: Target, patch: Props) -> Result<()> {
    let Context { kind, dict: mut d, geo, strike } = context(tx, t)?;
    if kind == Kind::Other {
        return Err(Error::Unsupported("This kind of comment cannot be edited here.".into()));
    }
    let flags = x::flags(tx, &d);
    if flags & x::F_READ_ONLY != 0 {
        refuse_locked(tx, &d)?;
    }
    // A locked comment can still be unlocked, and its text may change, as in Acrobat.
    let only_text = !write::moves(&patch) && !write::restyles(&patch);
    if flags & x::F_LOCKED != 0 && patch.locked != Some(false) && !only_text {
        refuse_locked(tx, &d)?;
    }

    let mut p = patch;
    let mut redraw = write::restyles(&p) || (kind.is_free_text() && p.contents.is_some());
    if kind == Kind::Stamp {
        redraw |= change_stamp(tx, t.id, &mut p, &geo)?;
        d = tx.get_dictionary(t.id).map_err(Error::pdf)?.clone();
    }
    redraw |= geometry::change(tx, &mut d, kind, &mut p, &geo, strike)?;
    if p.file_name.is_some() && kind == Kind::File {
        rename_file(tx, &mut d, p.file_name.as_deref().unwrap_or_default());
    }
    write::apply(tx, &mut d, kind, &p, &geo);
    if redraw {
        geometry::settle(tx, &mut d, kind, &geo);
    }
    d.set("M", Object::string_literal(text::now()));
    tx.set(t.id, d);
    if redraw || tx.get_dictionary(t.id).is_ok_and(|d| ap::normal_appearance(tx, d).is_none()) {
        ap::refresh(tx, t.id, &geo)?;
    }
    if let Some(s) = strike {
        let mut sd = tx.get_dictionary(s).map_err(Error::pdf)?.clone();
        write::apply(tx, &mut sd, Kind::Strikeout, &strike_props(&p), &geo);
        tx.set(s, sd);
        if redraw {
            ap::refresh(tx, s, &geo)?;
        }
    }
    Ok(())
}

/// Prepares artwork for a restyled stamp. Returns whether it has to be drawn again.
fn change_stamp(tx: &mut Tx, id: ObjectId, p: &mut Props, geo: &PageGeometry) -> Result<bool> {
    ap::adopt(tx, id, geo)?;
    let d = tx.get_dictionary(id).map_err(Error::pdf)?.clone();
    let rect = st::rect(tx, &d, "Rect").unwrap_or_default();
    let old = ap::direction(tx, &d, geo);
    if let (Some(r), None) = (p.rotation, p.rect) {
        p.rect = Some(ap::turned_rect(tx, &d, &rect, old, geo.rotate as f64 - r));
    }
    let author = p.author.clone().or_else(|| st::text(tx, &d, "T")).unwrap_or_default();
    let mut art = None;
    if let Some(pic) = picture_of(p)? {
        art = Some((ap::image_art(tx, pic).0, None));
    } else {
        let label = match &p.stamp {
            Some(s) => Some(stamp_label(s, &author)),
            None if p.color.is_some() => ap::label_of(tx, &d),
            None => None,
        };
        if let Some(l) = label {
            let named = p.stamp.as_deref().and_then(stamps::find).and_then(|s| Color::parse(s.color).ok());
            let color = p.color.flatten().or(named).or(x::color(tx, &d, "C")).unwrap_or(Color::BLACK);
            p.color = Some(Some(color));
            let (mut w, mut h) = ap::natural_size(&l);
            if p.stamp.is_none() && old.rem_euclid(90.0) < 0.05 {
                let f = ap::Frame::new(&rect, old);
                (w, h) = (f.w, f.h);
            }
            art = Some((ap::label_art(tx, &l, color, w, h), Some(l)));
        }
    }
    let redraw = art.is_some() || p.rect.is_some_and(|r| r != rect) || p.rotation.is_some() || p.opacity.is_some();
    if let Some((form, label)) = art {
        let d = tx.dict_mut(id)?;
        d.set("Rotate", st::real(old));
        ap::set_art(d, form, label.as_ref());
    }
    Ok(redraw)
}

fn rename_file(tx: &mut Tx, d: &mut Dictionary, name: &str) {
    let Some(mut fs) = st::dict(tx, d, "FS").cloned() else { return };
    fs.set("F", text::string(name));
    fs.set("UF", text::string(name));
    d.set("FS", tx.add(fs));
}

pub fn shift(tx: &mut Tx, ids: &[String], dx: f64, dy: f64) -> Result<Vec<Annot>> {
    if !dx.is_finite() || !dy.is_finite() {
        return Err(Error::Invalid("Not a valid distance.".into()));
    }
    let targets = locate(tx, ids)?;
    let m = Matrix::translate(dx, dy);
    for t in &targets {
        let c = context(tx, *t)?;
        refuse_locked(tx, &c.dict)?;
        let mut d = c.dict;
        geometry::transform(tx, &mut d, &m);
        d.set("M", Object::string_literal(text::now()));
        let popup = x::reference(&d, "Popup");
        tx.set(t.id, d);
        // The recorded drawing follows its rectangle, so nothing needs to be redrawn.
        for partner in [c.strike, popup].into_iter().flatten() {
            if let Ok(mut d) = tx.get_dictionary(partner).cloned() {
                geometry::transform(tx, &mut d, &m);
                tx.set(partner, d);
            }
        }
    }
    Ok(read_back(tx, &targets))
}

// ---- duplicate ------------------------------------------------------------

/// Copies comments onto a page, looks included. Replies stay with the original.
pub fn duplicate(tx: &mut Tx, ids: &[String], page: usize, dx: f64, dy: f64) -> Result<Vec<Annot>> {
    let page_id = st::page(tx, page)?;
    let mut made = vec![];
    let mut all = vec![];
    for t in locate(tx, ids)? {
        let id = copy(tx, t.id, page_id, None)?;
        // The new page may count in another unit.
        let (from, to) = (st::geometry(tx, t.page_id).unit, st::geometry(tx, page_id).unit);
        if from != to {
            if let Some(mut m) = tx.get_dictionary(id).ok().and_then(|d| x::measure(tx, d)) {
                m.scale *= to / from;
                tx.dict_mut(id)?.set("Measure", x::measure_object(&m));
            }
        }
        all.push(id);
        // The struck-out words of a "replace text" comment belong to it.
        if let Some(strike) = context(tx, t).ok().and_then(|c| c.strike) {
            all.push(copy(tx, strike, page_id, Some(id))?);
        }
        made.push(Target { id, page, page_id });
    }
    append_annots(tx, page_id, &all)?;
    let new: Vec<String> = read_back(tx, &made).into_iter().map(|a| a.id).collect();
    shift(tx, &new, dx, dy)
}

/// One object copied onto `page`, as a partner of `leader` when there is one.
fn copy(tx: &mut Tx, id: ObjectId, page: ObjectId, leader: Option<ObjectId>) -> Result<ObjectId> {
    let mut d = tx.get_dictionary(id).map_err(Error::pdf)?.clone();
    for key in ["Popup", "IRT", "RT", "StructParent"] {
        d.remove(key.as_bytes());
    }
    // Each copy owns its drawing, so restyling one leaves the other alone.
    if let Some(mut looks) = st::dict(tx, &d, "AP").cloned() {
        if let Some(form) = x::reference(&looks, "N").and_then(|id| tx.get_object(id).ok()).cloned() {
            looks.set("N", tx.add(form));
        }
        d.set("AP", looks);
    }
    let now = Object::string_literal(text::now());
    d.set("NM", Object::string_literal(unique_name()));
    d.set("P", page);
    d.set("CreationDate", now.clone());
    d.set("M", now);
    d.set("F", x::flags(tx, &d) & !(1 << 7 | 1 << 9));
    if let Some(leader) = leader {
        d.set("IRT", leader);
        d.set("RT", "Group");
    }
    Ok(tx.add(d))
}

// ---- delete ---------------------------------------------------------------

/// Removes comments with everything that only exists because of them.
pub fn delete(tx: &mut Tx, ids: &[String]) -> Result<()> {
    let targets = locate(tx, ids)?;
    let mut pages: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    for t in &targets {
        refuse_locked(tx, tx.get_dictionary(t.id).map_err(Error::pdf)?)?;
        pages.entry(t.page_id).or_default().push(t.id);
    }
    for (page, roots) in pages {
        remove_with_dependents(tx, page, roots)?;
    }
    Ok(())
}

pub fn remove_with_dependents(tx: &mut Tx, page: ObjectId, roots: Vec<ObjectId>) -> Result<()> {
    let entries = x::entries(tx, page);
    let mut children: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    let mut link = |from: ObjectId, to: ObjectId| children.entry(from).or_default().push(to);
    for e in &entries {
        let Some(id) = e.id else { continue };
        if let Some(parent) = x::reference(e.dict, "IRT") {
            link(parent, id);
            if x::is_group_member(tx, e.dict) {
                link(id, parent);
            }
        }
        if let Some(popup) = x::reference(e.dict, "Popup") {
            link(id, popup);
        }
        if x::subtype(tx, e.dict) == "Popup" {
            if let Some(parent) = x::reference(e.dict, "Parent") {
                link(parent, id);
            }
        }
    }
    let mut doomed: HashSet<ObjectId> = HashSet::new();
    let mut queue = roots;
    while let Some(id) = queue.pop() {
        if doomed.insert(id) {
            queue.extend(children.get(&id).into_iter().flatten().copied());
        }
    }
    let mut list = raw_annots(tx, page);
    list.retain(|o| !o.as_reference().is_ok_and(|id| doomed.contains(&id)));
    set_annots(tx, page, list)?;
    for id in doomed {
        tx.remove(id);
    }
    Ok(())
}

// ---- review ---------------------------------------------------------------

fn hidden_note(tx: &Tx, parent: &Dictionary, page: ObjectId, irt: ObjectId, author: &str) -> Dictionary {
    let r = st::rect(tx, parent, "Rect").unwrap_or_default();
    let mut d = new_dict("Text", page, None);
    d.set("Rect", st::rect_object(&Rect::new(r.x0, r.y1 - 20.0, r.x0 + 20.0, r.y1)));
    d.set("F", x::F_HIDDEN | x::F_PRINT | x::F_NO_ZOOM | x::F_NO_ROTATE);
    d.set("IRT", irt);
    d.set("T", text::string(author));
    d.set("Name", "Comment");
    d.set("C", x::color_object(Some(Color { r: 255, g: 209, b: 0 })));
    d
}

pub fn reply(tx: &mut Tx, id: &str, contents: &str, author: &str) -> Result<Annot> {
    let t = locate(tx, &[id.to_string()])?[0];
    let c = context(tx, t)?;
    let mut d = hidden_note(tx, &c.dict, t.page_id, t.id, author);
    d.set("RT", "R");
    d.set("Contents", text::string(contents));
    d.set("Subj", text::string(&st::text(tx, &c.dict, "Subj").unwrap_or_else(|| Kind::Note.label().into())));
    let id = tx.add(d);
    ap::refresh(tx, id, &c.geo)?;
    append_annots(tx, t.page_id, &[id])?;
    read_one(tx, Target { id, ..t })
}

/// Records a review decision. The history of decisions stays in the file, as in Acrobat:
/// each person's new mark replies to that person's previous one.
pub fn set_status(tx: &mut Tx, id: &str, state: Status, author: &str) -> Result<()> {
    let t = locate(tx, &[id.to_string()])?[0];
    let c = context(tx, t)?;
    let entries = x::entries(tx, t.page_id);
    let rel = Relations::new(tx, &entries);
    let previous = entries
        .iter()
        .filter(|e| x::is_state(tx, e.dict) && rel.parent(tx, e.dict) == Some(t.id))
        .filter(|e| st::text(tx, e.dict, "T").unwrap_or_default() == author)
        .filter(|e| st::text(tx, e.dict, "StateModel").is_none_or(|m| m == "Review"))
        .filter_map(|e| e.id)
        .next_back();
    let name = format!("{state:?}");
    let mut d = hidden_note(tx, &c.dict, t.page_id, previous.unwrap_or(t.id), author);
    d.set("StateModel", Object::string_literal("Review"));
    d.set("State", Object::string_literal(name.as_str()));
    d.set("Contents", text::string(&if author.is_empty() { name.to_string() } else { format!("{name} set by {author}") }));
    let id = tx.add(d);
    ap::refresh(tx, id, &c.geo)?;
    append_annots(tx, t.page_id, &[id])
}
