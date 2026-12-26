//! Where fields live: the field tree and the pages' annotation lists.

use super::{dict_copy, follow_rename, free_state, invalid, locate, refs, style::components};
use crate::model::Kind;
use crate::patch::Patch;
use crate::tree::{flag, state_text, Da, Form, Node};
use feiye_core::{Color, Error, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Object, ObjectId};
use feiye_doc::{structure as st, text, Tx};
use std::collections::BTreeSet;

/// Entries that belong to the field when a merged dictionary is split.
const FIELD_KEYS: [&str; 14] =
    ["FT", "T", "TU", "TM", "V", "DV", "Ff", "Opt", "MaxLen", "I", "TI", "RV", "Lock", "SV"];
/// Actions of the field, as opposed to the widget's mouse and focus actions.
const FIELD_ACTIONS: [&str; 4] = ["K", "F", "V", "C"];

/// The form dictionary, created and completed as needed.
pub fn acroform(tx: &mut Tx) -> Result<ObjectId> {
    let catalog = tx.catalog_id()?;
    let id = tx.child(catalog, "AcroForm", dictionary! { "Fields" => Object::Array(vec![]) })?;
    let mut dr = dict_copy(tx, id, "DR");
    let mut fonts = st::dict(tx, &dr, "Font").cloned().unwrap_or_default();
    let missing = !fonts.has(b"Helv") || !fonts.has(b"ZaDb");
    if !fonts.has(b"Helv") {
        fonts.set("Helv", dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    }
    if !fonts.has(b"ZaDb") {
        fonts.set("ZaDb", dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ZapfDingbats" });
    }
    if missing {
        dr.set("Font", fonts);
        tx.dict_mut(id)?.set("DR", dr);
    }
    if !tx.get_dictionary(id).is_ok_and(|d| d.has(b"DA")) {
        tx.dict_mut(id)?.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
    }
    Ok(id)
}

pub fn set_refs(tx: &mut Tx, id: ObjectId, key: &str, list: &[ObjectId]) -> Result<()> {
    let d = tx.dict_mut(id)?;
    if list.is_empty() && key != "Fields" {
        d.remove(key.as_bytes());
    } else {
        d.set(key, list.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>());
    }
    Ok(())
}

/// The dictionary and key whose array lists this field.
pub fn owner_of(tx: &mut Tx, field: ObjectId) -> Result<(ObjectId, &'static str)> {
    let parent = tx.get_dictionary(field).ok().and_then(|d| d.get(b"Parent").ok()).and_then(|p| p.as_reference().ok());
    match parent.filter(|p| tx.get_dictionary(*p).is_ok()) {
        Some(p) => Ok((p, "Kids")),
        None => Ok((acroform(tx)?, "Fields")),
    }
}

pub fn annots(tx: &Tx, page: ObjectId) -> Vec<Object> {
    tx.get_dictionary(page).ok().and_then(|d| st::array(tx, d, "Annots")).cloned().unwrap_or_default()
}

fn split_name(name: &str) -> Result<Vec<&str>> {
    let parts: Vec<&str> = name.split('.').collect();
    if parts.iter().any(|p| p.trim().is_empty()) {
        return invalid("Give the field a name. Dots separate groups, as in address.city.");
    }
    if parts.len() > 32 {
        return invalid("This field name has too many levels.");
    }
    Ok(parts)
}

/// Hangs a field dictionary into the tree under its full name, creating groups on the way.
fn insert(tx: &mut Tx, name: &str, field: ObjectId) -> Result<()> {
    let parts = split_name(name)?;
    let (last, groups) = parts.split_last().ok_or_else(|| Error::Invalid("Give the field a name.".into()))?;
    let (mut owner, mut key) = (acroform(tx)?, "Fields");
    let named = |tx: &Tx, owner: ObjectId, key: &str, part: &str| {
        refs(tx, owner, key).into_iter().find(|id| {
            tx.get_dictionary(*id).ok().and_then(|d| st::text(tx, d, "T")).as_deref() == Some(part)
        })
    };
    let is_group = |tx: &Tx, id: ObjectId| {
        let kids = refs(tx, id, "Kids");
        kids.iter().any(|k| tx.get_dictionary(*k).is_ok_and(|d| d.has(b"T")))
    };
    for part in groups {
        let next = match named(tx, owner, key, part) {
            Some(id) if is_group(tx, id) => id,
            Some(_) => return invalid(format!("“{part}” is already a field, so “{name}” cannot be placed below it.")),
            None => {
                let mut d = dictionary! { "T" => text::string(part) };
                if key == "Kids" {
                    d.set("Parent", owner);
                }
                let id = tx.add(d);
                push(tx, owner, key, id)?;
                id
            }
        };
        (owner, key) = (next, "Kids");
    }
    if named(tx, owner, key, last).is_some_and(|id| is_group(tx, id)) {
        return invalid(format!("“{name}” is already the name of a group of fields."));
    }
    push(tx, owner, key, field)?;
    let d = tx.dict_mut(field)?;
    d.set("T", text::string(last));
    if key == "Kids" {
        d.set("Parent", owner);
    } else {
        d.remove(b"Parent");
    }
    Ok(())
}

fn push(tx: &mut Tx, owner: ObjectId, key: &str, id: ObjectId) -> Result<()> {
    let mut list = refs(tx, owner, key);
    if !list.contains(&id) {
        list.push(id);
        set_refs(tx, owner, key, &list)?;
    }
    Ok(())
}

/// Takes a field out of the tree together with groups that become empty.
fn unhook(tx: &mut Tx, field: ObjectId) -> Result<()> {
    let mut id = field;
    for _ in 0..64 {
        let (owner, key) = owner_of(tx, id)?;
        let mut list = refs(tx, owner, key);
        let before = list.len();
        list.retain(|k| *k != id);
        if list.len() != before {
            set_refs(tx, owner, key, &list)?;
        }
        if key == "Fields" || !list.is_empty() {
            break;
        }
        id = owner;
    }
    Ok(())
}

fn drop_from_order(tx: &mut Tx, gone: &BTreeSet<ObjectId>) -> Result<()> {
    let form = acroform(tx)?;
    let mut order = refs(tx, form, "CO");
    let before = order.len();
    order.retain(|id| !gone.contains(id));
    if order.len() != before {
        set_refs(tx, form, "CO", &order)?;
    }
    Ok(())
}

/// Separates a combined field-and-widget dictionary. The widget keeps its id; the new field takes
/// its place in the tree and in the calculation order.
fn split(tx: &mut Tx, merged: ObjectId) -> Result<ObjectId> {
    let (owner, key) = owner_of(tx, merged)?;
    let mut field = Dictionary::new();
    let field_id = tx.reserve();
    let aa = dict_copy(tx, merged, "AA");
    let d = tx.dict_mut(merged)?;
    for k in FIELD_KEYS {
        if let Some(v) = d.remove(k.as_bytes()) {
            field.set(k, v);
        }
    }
    for k in ["DA", "Q"] {
        if let Ok(v) = d.get(k.as_bytes()) {
            field.set(k, v.clone());
        }
    }
    let (mut own, mut rest) = (Dictionary::new(), Dictionary::new());
    for (k, v) in aa.iter() {
        let to = if FIELD_ACTIONS.iter().any(|a| a.as_bytes() == k) { &mut own } else { &mut rest };
        to.set(k.clone(), v.clone());
    }
    for (target, actions) in [(&mut field, own), (d, rest)] {
        target.remove(b"AA");
        if !actions.is_empty() {
            target.set("AA", actions);
        }
    }
    tx.dict_mut(merged)?.set("Parent", field_id);
    field.set("Kids", vec![Object::Reference(merged)]);
    if key == "Kids" {
        field.set("Parent", owner);
    }
    tx.set(field_id, field);
    let form = acroform(tx)?;
    for (holder, key) in [(owner, key), (form, "CO")] {
        let mut list = refs(tx, holder, key);
        if let Some(slot) = list.iter_mut().find(|id| **id == merged) {
            *slot = field_id;
            set_refs(tx, holder, key, &list)?;
        } else if key != "CO" {
            // It was only reachable from the page.
            list.push(field_id);
            set_refs(tx, holder, key, &list)?;
        }
    }
    Ok(field_id)
}

/// Adds a widget to an existing field.
fn join(tx: &mut Tx, node: &Node, widget: ObjectId) -> Result<()> {
    let mut field = *node.dicts.first().ok_or_else(|| Error::Pdf("this field has no dictionary".into()))?;
    if node.widgets.iter().any(|w| w.id == field) {
        field = split(tx, field)?;
    }
    let d = tx.dict_mut(widget)?;
    for k in FIELD_KEYS {
        d.remove(k.as_bytes());
    }
    d.set("Parent", field);
    push(tx, field, "Kids", widget)
}

fn check_rect(r: Rect) -> Result<Rect> {
    let finite = [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite() && v.abs() < 1e6);
    if !finite || r.width() < 1.0 || r.height() < 1.0 {
        return invalid("The field is too small. Drag a larger box.");
    }
    Ok(r)
}

/// Creates the widget and, unless the name exists already, its field.
pub fn place(tx: &mut Tx, p: &Patch) -> Result<ObjectId> {
    let (Some(name), Some(kind), Some(page), Some(rect)) = (&p.name, p.kind, p.page, p.rect) else {
        return invalid("A new field needs a name, a type, a page and a position.");
    };
    split_name(name)?;
    let rect = check_rect(rect)?;
    let page_id = st::page(tx, page)?;
    let form = Form::read(tx);
    let existing = form.find(name).map(|i| &form.nodes[i]);
    if let Some(n) = existing {
        joinable(n, kind)?;
    }

    // Upright for the reader when the page itself is rotated.
    let mut mk = dictionary! { "R" => st::geometry(tx, page_id).rotate as i64 };
    let mut da = Da::parse("");
    let mut widget = dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "Rect" => st::rect_object(&rect), "P" => page_id, "F" => 4,
        "BS" => dictionary! { "W" => 1, "S" => "S" },
    };
    match kind {
        Kind::Checkbox | Kind::Radio => {
            mk.set("BC", components(Color::BLACK));
            mk.set("BG", components(Color::WHITE));
            mk.set("CA", Object::string_literal(if kind == Kind::Radio { "l" } else { "4" }));
            da.font = "ZaDb".into();
            let on = match &p.on_value {
                Some(v) if v.trim().is_empty() || v == "Off" => {
                    return invalid("Enter a value for the ticked state. It cannot be empty or “Off”.")
                }
                Some(v) => v.clone(),
                None if kind == Kind::Radio => free_state(existing),
                None => "Yes".into(),
            };
            widget.set("AS", "Off");
            // Names the state; the artwork replaces it below.
            let mut states = Dictionary::new();
            states.set(on.into_bytes(), Object::Null);
            widget.set("AP", dictionary! { "N" => states });
        }
        Kind::Button => {
            mk.set("BG", components(Color { r: 229, g: 231, b: 235 }));
            mk.set("CA", text::string(p.label.as_deref().unwrap_or(name)));
        }
        _ => {}
    }
    widget.set("MK", mk);
    widget.set("DA", da.write());
    let id = tx.add(widget);

    if let Some(node) = existing {
        let repeats = node.kind == Kind::Radio && node.widgets.iter().any(|w| Some(state_text(&w.on)) == p.on_value);
        join(tx, node, id)?;
        if repeats {
            // Buttons with one value cannot be told apart, so they act together.
            let field = refs_parent(tx, id)?;
            tx.dict_mut(field)?.set("Ff", node.flags | flag::UNISON);
        }
    } else {
        let (ft, bits) = match kind {
            Kind::Text => ("Tx", 0),
            Kind::Checkbox => ("Btn", 0),
            Kind::Radio => ("Btn", flag::RADIO | flag::NO_TOGGLE_TO_OFF),
            Kind::Button => ("Btn", flag::PUSH),
            Kind::Combo => ("Ch", flag::COMBO),
            Kind::List => ("Ch", 0),
            Kind::Signature => ("Sig", 0),
        };
        let field = if kind == Kind::Radio {
            let f = tx.add(dictionary! { "Kids" => vec![Object::Reference(id)] });
            tx.dict_mut(id)?.set("Parent", f);
            f
        } else {
            id
        };
        let d = tx.dict_mut(field)?;
        d.set("FT", ft);
        d.set("Ff", bits);
        insert(tx, name, field)?;
        if kind == Kind::Signature {
            let form = acroform(tx)?;
            let flags = tx.get_dictionary(form).ok().and_then(|d| st::int(tx, d, "SigFlags")).unwrap_or(0);
            tx.dict_mut(form)?.set("SigFlags", flags | 1);
        }
    }
    let mut list = annots(tx, page_id);
    list.push(Object::Reference(id));
    tx.dict_mut(page_id)?.set("Annots", list);
    // The new box needs artwork; `configure` draws whatever has none.
    if !kind.is_mark() {
        return Ok(id);
    }
    let form = Form::read(tx);
    let (n, w) = locate(&form, id)?;
    crate::appearance::draw(tx, &form.nodes[n], &form.nodes[n].widgets[w], None)?;
    Ok(id)
}

fn refs_parent(tx: &Tx, id: ObjectId) -> Result<ObjectId> {
    tx.get_dictionary(id).and_then(|d| d.get(b"Parent")).and_then(Object::as_reference).map_err(Error::pdf)
}

fn joinable(n: &Node, kind: Kind) -> Result<()> {
    if n.kind != kind {
        return invalid(format!("There already is a field of another type named “{}”. Choose another name.", n.name));
    }
    if kind == Kind::Signature {
        return invalid(format!("There already is a signature field named “{}”. Choose another name.", n.name));
    }
    Ok(())
}

pub fn rename(tx: &mut Tx, id: ObjectId, new: &str) -> Result<()> {
    let form = Form::read(tx);
    let (n, _) = locate(&form, id)?;
    let node = &form.nodes[n];
    if node.name == new {
        return Ok(());
    }
    split_name(new)?;
    let target = form.find(new).map(|i| &form.nodes[i]);
    if let Some(t) = target {
        joinable(t, node.kind)?;
    }
    let field = *node.dicts.first().ok_or_else(|| Error::Pdf("this field has no dictionary".into()))?;
    let alone = node.widgets.len() == 1 && node.dicts.len() == 1;

    if alone && target.is_none() {
        // Inherited settings would change with the group, so pin them down first.
        pin(tx, field, node)?;
        unhook(tx, field)?;
        insert(tx, new, field)?;
        return follow_rename(tx, &node.name, new);
    }

    // This box leaves its field; the others stay.
    let own = tx.get_dictionary(id).ok().and_then(|d| d.get(b"Parent").ok()).and_then(|p| p.as_reference().ok());
    if node.dicts.contains(&id) {
        unhook(tx, id)?;
        drop_from_order(tx, &BTreeSet::from([id]))?;
    } else if let Some(parent) = own {
        let mut kids = refs(tx, parent, "Kids");
        kids.retain(|k| *k != id);
        set_refs(tx, parent, "Kids", &kids)?;
        if kids.is_empty() {
            unhook(tx, parent)?;
            drop_from_order(tx, &BTreeSet::from([parent]))?;
        }
    }
    tx.dict_mut(id)?.remove(b"Parent");
    if let Some(t) = target {
        return join(tx, t, id);
    }
    let template = tx.get_dictionary(field).cloned().unwrap_or_default();
    let holder = if node.kind == Kind::Radio {
        let f = tx.add(dictionary! { "Kids" => vec![Object::Reference(id)] });
        tx.dict_mut(id)?.set("Parent", f);
        f
    } else {
        id
    };
    let d = tx.dict_mut(holder)?;
    for k in FIELD_KEYS.iter().chain(&["AA"]).filter(|k| **k != "Opt" || node.kind.is_choice()) {
        if let (Ok(v), false) = (template.get(k.as_bytes()), d.has(k.as_bytes())) {
            d.set(*k, v.clone());
        }
    }
    pin(tx, holder, node)?;
    insert(tx, new, holder)
}

/// Writes out what the field inherits.
fn pin(tx: &mut Tx, field: ObjectId, node: &Node) -> Result<()> {
    let ft = match node.kind {
        Kind::Text => "Tx",
        Kind::Checkbox | Kind::Radio | Kind::Button => "Btn",
        Kind::Combo | Kind::List => "Ch",
        Kind::Signature => "Sig",
    };
    let d = tx.dict_mut(field)?;
    d.set("FT", ft);
    d.set("Ff", node.flags);
    if !d.has(b"V") && node.value != Object::Null && !matches!(node.value, Object::Stream(_)) {
        d.set("V", node.value.clone());
    }
    Ok(())
}

/// Moves a widget: rectangle, page and tab position.
pub fn arrange(tx: &mut Tx, id: ObjectId, p: &Patch) -> Result<()> {
    if let Some(r) = p.rect {
        let r = check_rect(r)?;
        tx.dict_mut(id)?.set("Rect", st::rect_object(&r));
    }
    let form = Form::read(tx);
    let (n, w) = locate(&form, id)?;
    let current = form.nodes[n].widgets[w].page;
    if let Some(page) = p.page.filter(|p| Some(*p) != current) {
        let to = st::page(tx, page)?;
        if let Some(from) = current {
            let from = st::page(tx, from)?;
            let mut list = annots(tx, from);
            list.retain(|o| o.as_reference().ok() != Some(id));
            tx.dict_mut(from)?.set("Annots", list);
        }
        let mut list = annots(tx, to);
        list.push(Object::Reference(id));
        tx.dict_mut(to)?.set("Annots", list);
        tx.dict_mut(id)?.set("P", to);
    }
    let Some(target) = p.tab_index else { return Ok(()) };
    let all = Form::read(tx).fields(tx);
    let name = crate::tree::write_id(id);
    let Some(me) = all.iter().find(|f| f.id == name) else { return Ok(()) };
    if me.tab_index == target {
        return Ok(());
    }
    let first = all.iter().position(|f| f.page == me.page).unwrap_or(0);
    let mut order: Vec<&str> = all.iter().filter(|f| f.page == me.page && f.id != name).map(|f| f.id.as_str()).collect();
    order.insert(target.saturating_sub(first).min(order.len()), &name);
    let order: Vec<ObjectId> = order.into_iter().map(crate::tree::parse_id).collect::<Result<_>>()?;
    let page = st::page(tx, me.page)?;
    // Other annotations keep their places; the widgets' places are dealt out again in the new order.
    let mut next = order.iter();
    let list: Vec<Object> = annots(tx, page)
        .into_iter()
        .map(|o| match o.as_reference() {
            Ok(id) if order.contains(&id) => next.next().map_or(o, |id| Object::Reference(*id)),
            _ => o,
        })
        .collect();
    let d = tx.dict_mut(page)?;
    d.set("Annots", list);
    // Without /Tabs the order of the list is the tab order.
    d.remove(b"Tabs");
    Ok(())
}

pub fn remove_widgets(tx: &mut Tx, form: &Form, gone: &BTreeSet<ObjectId>) -> Result<()> {
    let pages: BTreeSet<usize> =
        form.nodes.iter().flat_map(|n| &n.widgets).filter(|w| gone.contains(&w.id)).filter_map(|w| w.page).collect();
    let ids = st::pages(tx);
    for page in pages.into_iter().filter_map(|p| ids.get(p).copied()) {
        let mut list = annots(tx, page);
        list.retain(|o| !o.as_reference().is_ok_and(|id| gone.contains(&id)));
        tx.dict_mut(page)?.set("Annots", list);
    }
    let mut dead = BTreeSet::new();
    for node in &form.nodes {
        if !node.widgets.iter().any(|w| gone.contains(&w.id)) {
            continue;
        }
        for &field in &node.dicts {
            let old = refs(tx, field, "Kids");
            let kids: Vec<ObjectId> = old.iter().copied().filter(|k| !gone.contains(k)).collect();
            if gone.contains(&field) || !old.is_empty() && kids.is_empty() {
                unhook(tx, field)?;
                dead.insert(field);
                continue;
            }
            if kids.len() == old.len() {
                continue;
            }
            set_refs(tx, field, "Kids", &kids)?;
            if node.kind.is_mark() {
                // Export values go by position.
                let opt = tx.get_dictionary(field).ok().and_then(|d| st::array(tx, d, "Opt")).cloned();
                let lost_selection = node.widgets.iter().any(|w| w.checked)
                    && !node.widgets.iter().any(|w| w.checked && !gone.contains(&w.id));
                let d = tx.dict_mut(field)?;
                if let Some(opt) = opt {
                    let kept = opt.into_iter().enumerate().filter(|(i, _)| !old.get(*i).is_some_and(|k| gone.contains(k)));
                    d.set("Opt", kept.map(|o| o.1).collect::<Vec<_>>());
                }
                if lost_selection {
                    d.set("V", "Off");
                }
            }
        }
    }
    drop_from_order(tx, &dead)?;
    for id in dead.iter().chain(gone) {
        tx.remove(*id);
    }
    Ok(())
}
