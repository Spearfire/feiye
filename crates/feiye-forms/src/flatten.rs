//! Turns fields into ordinary page content.

use crate::appearance::{self, form_bounds};
use crate::author::{annots, remove_widgets, unsigned};
use crate::fill::{fillable, settle};
use crate::tree::{Form, Widget};
use feiye_content::{append_to_page, Canvas, Layer};
use feiye_core::{Error, Matrix, Rect, Result};
use feiye_doc::lopdf::{Object, ObjectId};
use feiye_doc::{structure as st, Tx};
use std::collections::{BTreeMap, BTreeSet};

/// Draws the fields of the given pages (all by default) into the page and removes them.
/// Returns how many widgets were flattened.
pub fn flatten(tx: &mut Tx, pages: Option<&[usize]>) -> Result<usize> {
    let form = Form::read(tx);
    fillable(&form)?;
    unsigned(&form)?;
    if form.nodes.is_empty() {
        return Ok(0);
    }
    settle(tx, &form, &BTreeSet::new())?;

    let ids = st::pages(tx);
    if let Some(&bad) = pages.into_iter().flatten().find(|p| **p >= ids.len()) {
        return Err(Error::NotFound(format!("There is no page {}", bad + 1)));
    }
    let mut by_page: BTreeMap<usize, Vec<Widget>> = BTreeMap::new();
    for node in &form.nodes {
        for w in &node.widgets {
            let Some(p) = w.page.filter(|p| pages.is_none_or(|l| l.contains(p))) else { continue };
            if !w.hidden && !w.rect.is_empty() && !tx.get_dictionary(w.id).is_ok_and(|d| d.has(b"AP")) {
                appearance::draw(tx, node, w, None)?;
            }
            by_page.entry(p).or_default().push(w.clone());
        }
    }
    let mut gone = BTreeSet::new();
    let mut count = 0;
    for (p, mut widgets) in by_page {
        widgets.sort_by_key(|w| w.order);
        let mut c = Canvas::new();
        for w in &widgets {
            gone.insert(w.id);
            if w.hidden || w.rect.is_empty() {
                continue;
            }
            count += 1;
            let Some(ap) = current_appearance(tx, w.id) else { continue };
            let Some(from) = form_bounds(tx, ap) else { continue };
            complete(tx, ap)?;
            c.save().transform(&onto(&from, &w.rect)).xobject(ap).restore();
        }
        if !c.is_empty() {
            append_to_page(tx, ids[p], c, Layer::Over)?;
        }
    }
    if pages.is_none() {
        // Fields without a place on any page go as well.
        gone.extend(form.nodes.iter().flat_map(|n| n.widgets.iter().map(|w| w.id).chain(n.dicts.iter().copied())));
        for page in ids {
            let old = annots(tx, page);
            let kept: Vec<Object> =
                old.iter().filter(|o| !o.as_reference().is_ok_and(|id| gone.contains(&id))).cloned().collect();
            if kept.len() != old.len() {
                tx.dict_mut(page)?.set("Annots", kept);
            }
        }
        for id in gone {
            tx.remove(id);
        }
        tx.catalog_mut()?.remove(b"AcroForm");
    } else {
        remove_widgets(tx, &form, &gone)?;
    }
    Ok(count)
}

/// The normal appearance in its current state.
fn current_appearance(tx: &Tx, widget: ObjectId) -> Option<ObjectId> {
    let d = tx.get_dictionary(widget).ok()?;
    let n = st::dict(tx, d, "AP")?.get(b"N").ok()?;
    let pick = |o: &Object| o.as_reference().ok().filter(|id| matches!(tx.get_object(*id), Ok(Object::Stream(_))));
    if let Some(id) = pick(n) {
        return Some(id);
    }
    let states = st::resolve(tx, n).as_dict().ok()?;
    pick(states.get(st::get(tx, d, "AS")?.as_name().ok()?).ok()?)
}

/// Appearance streams get away with missing entries that a drawn XObject needs.
fn complete(tx: &mut Tx, ap: ObjectId) -> Result<()> {
    let (has_type, has_resources) = {
        let Ok(Object::Stream(s)) = tx.get_object(ap) else { return Ok(()) };
        let d = &s.dict;
        (d.has(b"Subtype"), d.has(b"Resources"))
    };
    if !has_type {
        tx.dict_mut(ap)?.set("Subtype", st::name_object("Form"));
    }
    if !has_resources {
        let shared = tx
            .catalog()
            .ok()
            .and_then(|c| st::dict(tx, st::dict(tx, c, "AcroForm")?, "DR"))
            .cloned();
        if let Some(dr) = shared {
            tx.dict_mut(ap)?.set("Resources", dr);
        }
    }
    Ok(())
}

/// Maps the appearance's bounds onto the widget rectangle (ISO 32000 §12.5.5).
fn onto(from: &Rect, to: &Rect) -> Matrix {
    let (sx, sy) = (to.width() / from.width(), to.height() / from.height());
    Matrix([sx, 0.0, 0.0, sy, to.x0 - from.x0 * sx, to.y0 - from.y0 * sy])
}
