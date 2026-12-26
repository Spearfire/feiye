//! Makes comments (and optionally form fields) part of the page.

use crate::appearance as ap;
use crate::dict as x;
use crate::edit::{ensure_drawn, raw_annots, set_annots};
use crate::model::Kind;
use feiye_content::{append_to_page, Canvas, Layer};
use feiye_core::{Matrix, PageGeometry, Rect, Result};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use feiye_doc::Tx;
use std::collections::HashSet;

/// Returns how many comments and fields were merged into their pages.
///
/// Left as they are: links, media, hidden comments (nothing to draw, and nobody should lose them
/// unnoticed), redaction marks (flattening one would look like redacting without doing it), and
/// fields that have a value but no appearance.
pub fn flatten(tx: &mut Tx, pages: Option<&[usize]>, forms: bool) -> Result<usize> {
    let all = st::pages(tx);
    let chosen: Vec<ObjectId> = match pages {
        Some(p) => p.iter().map(|i| all.get(*i).copied().map_or_else(|| st::page(tx, *i), Ok)).collect::<Result<_>>()?,
        None => all,
    };
    let mut count = 0;
    let mut fields = HashSet::new();
    let mut seen = HashSet::new();
    for page in chosen {
        if seen.insert(page) {
            count += flatten_page(tx, page, forms, &mut fields)?;
        }
    }
    if !fields.is_empty() {
        drop_fields(tx, &fields)?;
    }
    Ok(count)
}

fn flatten_page(tx: &mut Tx, page: ObjectId, forms: bool, fields: &mut HashSet<ObjectId>) -> Result<usize> {
    let mut list = raw_annots(tx, page);
    if list.is_empty() {
        return Ok(0);
    }
    let geo = st::geometry(tx, page);
    let mut canvas = Canvas::new();
    let mut gone: HashSet<ObjectId> = HashSet::new();
    let mut count = 0;
    for slot in &mut list {
        // Comments written straight into the array are treated like any other.
        if let Object::Dictionary(d) = slot {
            *slot = Object::Reference(tx.add(std::mem::take(d)));
        }
        let Ok(id) = slot.as_reference() else { continue };
        let Ok(d) = tx.get_dictionary(id).cloned() else { continue };
        let is_field = x::subtype(tx, &d) == "Widget";
        let wanted = if is_field { forms } else { !matches!(x::kind(tx, &d), None | Some(Kind::Other | Kind::Redact)) };
        if !wanted || x::flags(tx, &d) & (x::F_HIDDEN | x::F_NO_VIEW) != 0 {
            continue;
        }
        if ap::normal_appearance(tx, &d).is_none() {
            if is_field {
                let button = field_attribute(tx, &d, "FT").and_then(|o| o.as_name().ok()) == Some(b"Btn");
                let empty = field_attribute(tx, &d, "V").and_then(feiye_doc::text::of).is_none_or(|v| v.is_empty());
                if button || empty {
                    gone.insert(id);
                    fields.insert(id);
                    count += 1;
                }
                continue;
            }
            ensure_drawn(tx, id, &geo)?;
        }
        let d = tx.get_dictionary(id).map_err(feiye_core::Error::pdf)?.clone();
        if let Some((form, m)) = placement(tx, &d, &geo) {
            prepare_form(tx, form, &d, page)?;
            canvas.save().transform(&m).xobject(form).restore();
        }
        if is_field {
            fields.insert(id);
        }
        gone.insert(id);
        // A struck-out selection and its caret are one comment.
        count += !x::is_group_member(tx, &d) as usize;
    }
    // Replies, review marks and pop-ups have nothing left to belong to.
    loop {
        let before = gone.len();
        for id in list.iter().filter_map(|o| o.as_reference().ok()) {
            let Ok(d) = tx.get_dictionary(id) else { continue };
            let owner = x::reference(d, "IRT")
                .or_else(|| (x::subtype(tx, d) == "Popup").then(|| x::reference(d, "Parent")).flatten());
            if owner.is_some_and(|o| gone.contains(&o)) {
                gone.insert(id);
            }
        }
        if gone.len() == before {
            break;
        }
    }
    if gone.is_empty() {
        return Ok(0);
    }
    list.retain(|o| !o.as_reference().is_ok_and(|id| gone.contains(&id)));
    set_annots(tx, page, list)?;
    for id in gone {
        // Widgets go once the form no longer mentions them.
        if !fields.contains(&id) {
            tx.remove(id);
        }
    }
    if !canvas.is_empty() {
        append_to_page(tx, page, canvas, Layer::Over)?;
    }
    Ok(count)
}

fn field_attribute<'a>(doc: &'a Document, d: &'a Dictionary, key: &str) -> Option<&'a Object> {
    let mut node = d;
    for _ in 0..32 {
        if let Some(o) = st::get(doc, node, key) {
            return Some(o);
        }
        node = st::dict(doc, node, "Parent")?;
    }
    None
}

/// The matrix that puts an appearance where a viewer draws it (ISO 32000 §12.5.5): the
/// appearance's box, after its own matrix, is stretched onto the annotation's rectangle.
fn placement(doc: &Document, d: &Dictionary, geo: &PageGeometry) -> Option<(ObjectId, Matrix)> {
    let (form, f) = ap::normal_appearance(doc, d)?;
    let rect = st::rect(doc, d, "Rect")?;
    let own = match st::get(doc, f, "Matrix").map(|m| st::numbers(doc, m)).unwrap_or_default()[..] {
        [a, b, c, d, e, f] => Matrix([a, b, c, d, e, f]),
        _ => Matrix::IDENTITY,
    };
    let b: Rect = own.apply_rect(&st::rect(doc, f, "BBox")?);
    if b.is_empty() || rect.is_empty() {
        return None;
    }
    let mut m = Matrix::translate(-b.x0, -b.y0)
        .then(&Matrix::scale(rect.width() / b.width(), rect.height() / b.height()))
        .then(&Matrix::translate(rect.x0, rect.y0));
    if x::flags(doc, d) & x::F_NO_ROTATE != 0 && geo.rotate != 0 {
        // Such comments stay upright, turning around their top-left corner.
        m = m
            .then(&Matrix::translate(-rect.x0, -rect.y1))
            .then(&Matrix::rotate(geo.rotate as f64))
            .then(&Matrix::translate(rect.x0, rect.y1));
    }
    Some((form, m))
}

/// Appearance streams may omit entries a form on a page needs.
fn prepare_form(tx: &mut Tx, form: ObjectId, annot: &Dictionary, page: ObjectId) -> Result<()> {
    let f = tx.get_object(form).ok().and_then(st::as_dict);
    let Some((typed, resources, layered)) = f.map(|f| (f.has(b"Subtype"), f.has(b"Resources"), f.has(b"OC"))) else {
        return Ok(());
    };
    let inherited = if resources { None } else { st::inherited(tx, page, "Resources").cloned() };
    let layer = if layered { None } else { annot.get(b"OC").ok().cloned() };
    if typed && inherited.is_none() && layer.is_none() {
        return Ok(());
    }
    let f = tx.dict_mut(form)?;
    f.set("Type", "XObject");
    f.set("Subtype", "Form");
    if let Some(r) = inherited {
        f.set("Resources", r);
    }
    if let Some(l) = layer {
        // Comments on a layer keep following it.
        f.set("OC", l);
    }
    Ok(())
}

/// Takes flattened widgets out of the form, along with fields that have none left.
fn drop_fields(tx: &mut Tx, gone: &HashSet<ObjectId>) -> Result<()> {
    let catalog = tx.catalog_id()?;
    let has_form = tx.get_dictionary(catalog).ok().and_then(|c| st::dict(tx, c, "AcroForm")).is_some();
    if has_form {
        let form = tx.child(catalog, "AcroForm", dictionary! {})?;
        let roots = tx.get_dictionary(form).ok().and_then(|f| st::array(tx, f, "Fields")).cloned().unwrap_or_default();
        let mut kept = vec![];
        for o in roots {
            if keep_field(tx, &o, gone, 0)? {
                kept.push(o);
            }
        }
        if kept.is_empty() {
            tx.dict_mut(catalog)?.remove(b"AcroForm");
        } else {
            let order: Option<Vec<Object>> = tx.get_dictionary(form).ok().and_then(|f| st::array(tx, f, "CO")).map(|co| {
                co.iter().filter(|o| !o.as_reference().is_ok_and(|id| gone.contains(&id))).cloned().collect()
            });
            let f = tx.dict_mut(form)?;
            f.set("Fields", kept);
            if let Some(o) = order {
                f.set("CO", o);
            }
        }
    }
    for id in gone {
        tx.remove(*id);
    }
    Ok(())
}

fn keep_field(tx: &mut Tx, field: &Object, gone: &HashSet<ObjectId>, depth: usize) -> Result<bool> {
    let Ok(id) = field.as_reference() else { return Ok(true) };
    if gone.contains(&id) {
        return Ok(false);
    }
    let Some(kids) = tx.get_dictionary(id).ok().and_then(|d| st::array(tx, d, "Kids")).cloned() else { return Ok(true) };
    if depth > 32 {
        return Ok(true);
    }
    let mut kept = vec![];
    for k in &kids {
        if keep_field(tx, k, gone, depth + 1)? {
            kept.push(k.clone());
        }
    }
    if kept.len() == kids.len() {
        return Ok(true);
    }
    let any = !kept.is_empty();
    if any {
        tx.dict_mut(id)?.set("Kids", kept);
    } else {
        tx.remove(id);
    }
    Ok(any)
}
