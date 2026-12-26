//! Keeping the form's field tree in step with the pages its widgets live on.

use crate::util::{annots, parse_id};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, text, Tx};
use std::collections::HashSet;

const MAX_DEPTH: usize = 32;

pub fn acro_form(doc: &Document) -> Option<&Dictionary> {
    st::dict(doc, doc.catalog().ok()?, "AcroForm")
}

/// The widget's field ancestors, widget first, root last. Empty when it is not a field.
pub fn chain(doc: &Document, widget: ObjectId) -> Vec<ObjectId> {
    let mut out = vec![];
    let mut at = Some(widget);
    let mut is_field = false;
    while let Some(id) = at {
        let Ok(d) = doc.get_dictionary(id) else { break };
        if out.contains(&id) || out.len() >= MAX_DEPTH {
            break;
        }
        is_field |= d.has(b"FT") || d.has(b"T");
        out.push(id);
        at = d.get(b"Parent").and_then(Object::as_reference).ok();
    }
    if is_field { out } else { vec![] }
}

pub fn widgets(doc: &Document, page: ObjectId) -> Vec<ObjectId> {
    annots(doc, page)
        .iter()
        .filter_map(|o| o.as_reference().ok())
        .filter(|id| {
            doc.get_dictionary(*id).is_ok_and(|d| st::name(doc, d, "Subtype").as_deref() == Some("Widget"))
        })
        .collect()
}

pub fn is_signature(doc: &Document, chain: &[ObjectId]) -> bool {
    chain.iter().find_map(|id| st::name(doc, doc.get_dictionary(*id).ok()?, "FT")).as_deref() == Some("Sig")
}

/// Removes fields whose last widget is in `gone`. Returns further objects to delete.
pub fn drop_widgets(tx: &mut Tx, gone: &HashSet<ObjectId>) -> Result<HashSet<ObjectId>> {
    let mut dead = HashSet::new();
    let Some(fields) = acro_form(tx).and_then(|f| st::array(tx, f, "Fields")).cloned() else { return Ok(dead) };
    fn visit(tx: &mut Tx, id: ObjectId, gone: &HashSet<ObjectId>, dead: &mut HashSet<ObjectId>, depth: usize) -> Result<bool> {
        if gone.contains(&id) {
            return Ok(false);
        }
        let Some(kids) = tx.get_dictionary(id).ok().and_then(|d| st::array(tx, d, "Kids")).cloned() else { return Ok(true) };
        if depth > MAX_DEPTH || kids.is_empty() {
            return Ok(true);
        }
        let mut left = vec![];
        for k in &kids {
            let keep = match k.as_reference() {
                Ok(k) => visit(tx, k, gone, dead, depth + 1)?,
                Err(_) => true,
            };
            if keep {
                left.push(k.clone());
            }
        }
        if left.is_empty() {
            dead.insert(id);
            return Ok(false);
        }
        if left.len() != kids.len() {
            tx.dict_mut(id)?.set("Kids", left);
        }
        Ok(true)
    }
    let mut left = vec![];
    for f in &fields {
        let keep = match f.as_reference() {
            Ok(id) => visit(tx, id, gone, &mut dead, 0)?,
            Err(_) => true,
        };
        if keep {
            left.push(f.clone());
        }
    }
    if left.len() != fields.len() {
        let order = acro_form(tx).and_then(|f| st::array(tx, f, "CO")).cloned();
        let form = form_id(tx)?;
        let form = tx.dict_mut(form)?;
        form.set("Fields", left);
        if let Some(mut order) = order {
            order.retain(|o| o.as_reference().is_ok_and(|id| !gone.contains(&id) && !dead.contains(&id)));
            form.set("CO", order);
        }
    }
    Ok(dead)
}

pub fn form_id(tx: &mut Tx) -> Result<ObjectId> {
    let catalog = tx.catalog_id()?;
    tx.child(catalog, "AcroForm", dictionary! { "Fields" => Vec::<Object>::new() })
}

/// Adds root fields to the form, renaming those whose name is taken: two fields with one
/// name would share a value.
pub fn register(tx: &mut Tx, roots: &[ObjectId]) -> Result<()> {
    if roots.is_empty() {
        return Ok(());
    }
    let form = form_id(tx)?;
    let mut fields = acro_form(tx).and_then(|f| st::array(tx, f, "Fields")).cloned().unwrap_or_default();
    let mut names: HashSet<String> = fields
        .iter()
        .filter_map(|f| st::text(tx, st::as_dict(st::resolve(tx, f))?, "T"))
        .collect();
    for &root in roots {
        let name = tx.get_dictionary(root).ok().and_then(|d| st::text(tx, d, "T")).unwrap_or_default();
        let unique = unique_name(&name, |n| names.contains(n));
        if unique != name {
            tx.dict_mut(root)?.set("T", text::string(&unique));
        }
        names.insert(unique);
        fields.push(root.into());
    }
    tx.dict_mut(form)?.set("Fields", fields);
    Ok(())
}

/// `name`, `name_2`, `name_3`… Periods are not allowed in partial names.
pub fn unique_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let name = if name.is_empty() { "field" } else { name };
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|n| format!("{name}_{n}")).find(|n| !taken(n)).unwrap_or_default()
}

/// Object behind an id string, or a plain sentence.
pub fn object(doc: &Document, id: &str, what: &str) -> Result<ObjectId> {
    parse_id(id)
        .filter(|id| doc.has_object(*id))
        .ok_or_else(|| Error::NotFound(format!("That {what} no longer exists.")))
}
