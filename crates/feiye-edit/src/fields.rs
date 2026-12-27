//! Keeping the form's field tree in step with the pages its widgets live on.

use crate::util::annots;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use feiye_core::Result;
use feiye_doc::{structure as st, text, Tx};
use regex::{Captures, Regex};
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

/// Adds copied fields to the form. Roots whose name is taken get another: two fields with one
/// name would share a value. `all` are the copies including children, `order` those that
/// calculate, in order.
pub fn register(tx: &mut Tx, roots: &[ObjectId], all: &[ObjectId], order: Vec<Object>) -> Result<()> {
    if roots.is_empty() {
        return Ok(());
    }
    let mut renamed = vec![];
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
            renamed.push((name, unique.clone()));
        }
        names.insert(unique);
        fields.push(root.into());
    }
    let mut calculated = acro_form(tx).and_then(|f| st::array(tx, f, "CO")).cloned().unwrap_or_default();
    calculated.extend(order);
    let d = tx.dict_mut(form)?;
    d.set("Fields", fields);
    if !calculated.is_empty() {
        d.set("CO", calculated);
    }
    let renames: Vec<Rename> = renamed.iter().filter(|r| !r.0.is_empty()).map(|(old, new)| Rename::new(old, new)).collect();
    if !renames.is_empty() {
        all.iter().try_for_each(|id| follow(tx, *id, &renames))?;
    }
    Ok(())
}

/// Finds one field name, and those below it, in a calculation.
struct Rename {
    /// In quotes, as scripts name fields.
    quoted: Regex,
    /// In the simplified notation, which marks spaces and symbols with a backslash.
    plain: Regex,
    new: String,
}

impl Rename {
    fn new(old: &str, new: &str) -> Rename {
        let marked: String = old.chars().flat_map(|c| [(!is_plain(c)).then_some('\\'), Some(c)]).flatten().collect();
        let find = |p: String| Regex::new(&p).expect("the name is escaped");
        Rename {
            quoted: find(format!(r#"(["']){}(["'.])"#, regex::escape(old))),
            plain: find(format!(r"(^|[\s+\-*/(]){}($|[\s+\-*/).])", regex::escape(&marked))),
            new: new.into(),
        }
    }
}
fn is_plain(c: char) -> bool {
    !c.is_whitespace() && !"+-*/()\\,\"".contains(c)
}

fn renamed_in(js: &str, renames: &[Rename]) -> String {
    // One pass over all names at once is not needed: a new name never equals an old one that is left.
    let mut js = js.to_string();
    for r in renames {
        js = r.quoted.replace_all(&js, |c: &Captures| format!("{}{}{}", &c[1], r.new, &c[2])).into_owned();
        let Some((from, to)) = js.find("BVCALC").map(|i| i + 6).zip(js.find("EVCALC")).filter(|(a, b)| a <= b) else { continue };
        let marked: String = r.new.chars().flat_map(|c| [(!is_plain(c)).then_some('\\'), Some(c)]).flatten().collect();
        let mut sum = js[from..to].to_string();
        // Twice, as neighbours share the sign between them.
        for _ in 0..2 {
            sum = r.plain.replace_all(&sum, |c: &Captures| format!("{}{marked}{}", &c[1], &c[2])).into_owned();
        }
        js.replace_range(from..to, &sum);
    }
    js
}

/// Makes the calculation of a copied field use the copies.
fn follow(tx: &mut Tx, field: ObjectId, renames: &[Rename]) -> Result<()> {
    let Ok(d) = tx.get_dictionary(field) else { return Ok(()) };
    let Some(mut aa) = st::dict(tx, d, "AA").cloned() else { return Ok(()) };
    let Some(mut action) = st::dict(tx, &aa, "C").cloned() else { return Ok(()) };
    let js = match st::get(tx, &action, "JS") {
        Some(Object::Stream(s)) => text::decode(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())),
        Some(o) => text::of(o).unwrap_or_default(),
        None => return Ok(()),
    };
    let new = renamed_in(&js, renames);
    if new != js {
        action.set("JS", text::string(&new));
        aa.set("C", action);
        tx.dict_mut(field)?.set("AA", aa);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculations_follow_their_fields() {
        let r = [Rename::new("a", "a_2"), Rename::new("net price", "net price_2")];
        assert_eq!(
            renamed_in(r#"AFSimple_Calculate("SUM", new Array ("a", "a.x", "ab", 'net price'));"#, &r),
            r#"AFSimple_Calculate("SUM", new Array ("a_2", "a_2.x", "ab", 'net price_2'));"#
        );
        assert_eq!(
            renamed_in(r"/** BVCALC a*a+a.x - (net\ price/ab) EVCALC **/ event.value=1;", &r),
            r"/** BVCALC a_2*a_2+a_2.x - (net\ price_2/ab) EVCALC **/ event.value=1;"
        );
    }
}
