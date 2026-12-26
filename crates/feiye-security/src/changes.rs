//! What happened to a document after it was signed.
//!
//! A signature only proves the revision it covers. The signed revision and the current one
//! are compared as structures; everything not explicitly known to be harmless counts as a
//! modification.

use crate::fields::{self, Field};
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::structure as st;
use std::collections::{BTreeSet, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Permitted by the signer.
    Allowed,
    /// Nobody forbade it, but it can alter how the signed content reads.
    Questionable,
    Forbidden,
}

/// What the signature permits afterwards.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    /// Strictest certification level in force.
    pub level: Option<u8>,
    pub locks: Vec<Lock>,
}

/// Fields frozen by a FieldMDP transform.
#[derive(Debug, Clone)]
pub enum Lock {
    All,
    Include(Vec<String>),
    Exclude(Vec<String>),
}

impl Lock {
    fn covers(&self, field: &str) -> bool {
        let listed = |l: &Vec<String>| {
            l.iter().any(|n| field == n || field.strip_prefix(n.as_str()).is_some_and(|rest| rest.starts_with('.')))
        };
        match self {
            Lock::All => true,
            Lock::Include(l) => listed(l),
            Lock::Exclude(l) => !listed(l),
        }
    }
}

const MAX_LISTED: usize = 50;

pub fn compare(signed: &Document, now: &Document, policy: &Policy) -> Vec<(Severity, String)> {
    let mut c = Compare { a: signed, b: now, policy, apart: HashSet::new(), equal: HashSet::new(), found: vec![] };
    c.run();
    let mut seen = BTreeSet::new();
    c.found.retain(|f| seen.insert(f.1.clone()));
    // Keep the worst when the list is long.
    c.found.sort_by_key(|f| std::cmp::Reverse(f.0));
    c.found.truncate(MAX_LISTED);
    c.found
}

struct Compare<'a> {
    a: &'a Document,
    b: &'a Document,
    policy: &'a Policy,
    /// Pages and the catalog. They are compared on their own, not again through every link to them.
    apart: HashSet<ObjectId>,
    /// Pairs already proven identical, contents included.
    equal: HashSet<(ObjectId, ObjectId)>,
    found: Vec<(Severity, String)>,
}

fn keys<'d>(a: &'d Dictionary, b: &'d Dictionary) -> BTreeSet<&'d [u8]> {
    a.iter().chain(b.iter()).map(|(k, _)| k.as_slice()).collect()
}

impl<'a> Compare<'a> {
    fn note(&mut self, s: Severity, text: impl Into<String>) {
        self.found.push((s, text.into()));
    }

    fn run(&mut self) {
        let (Ok(a), Ok(b)) = (self.a.catalog(), self.b.catalog()) else {
            return self.note(Severity::Forbidden, "The document structure was changed.");
        };
        let (pa, pb) = (st::pages(self.a), st::pages(self.b));
        self.apart = pa.iter().copied().chain(self.a.trailer.get(b"Root").and_then(Object::as_reference).ok()).collect();
        for k in keys(a, b) {
            match k {
                b"Pages" | b"AcroForm" | b"DSS" | b"Extensions" | b"Version" => continue,
                _ if self.same(a.get(k).ok(), b.get(k).ok()) => continue,
                b"Metadata" => self.note(Severity::Allowed, "The document properties were updated."),
                b"Outlines" => self.note(Severity::Forbidden, "The bookmarks were changed."),
                b"OCProperties" => self.note(Severity::Forbidden, "The layers were changed."),
                b"Names" => self.note(Severity::Forbidden, "Attachments, scripts or named destinations were changed."),
                b"OpenAction" | b"AA" => self.note(Severity::Forbidden, "Automatic actions were changed."),
                b"Perms" => self.note(Severity::Forbidden, "The certification was changed."),
                b"StructTreeRoot" | b"MarkInfo" => self.note(Severity::Forbidden, "The accessibility tags were changed."),
                _ => self.note(Severity::Forbidden, "The document settings were changed."),
            }
        }
        if !self.same(self.a.trailer.get(b"Info").ok(), self.b.trailer.get(b"Info").ok()) {
            self.note(Severity::Allowed, "The document properties were updated.");
        }
        if pa != pb {
            self.note(Severity::Forbidden, "Pages were added, removed or moved.");
        }
        let widgets = self.fields();
        for (i, id) in pa.iter().enumerate().filter(|(_, p)| pb.contains(p)) {
            self.page(i + 1, *id, &widgets);
        }
    }

    fn page(&mut self, number: usize, id: ObjectId, widgets: &HashSet<ObjectId>) {
        let (Ok(a), Ok(b)) = (self.a.get_dictionary(id), self.b.get_dictionary(id)) else { return };
        let mut same = keys(a, b)
            .into_iter()
            .filter(|k| !matches!(*k, b"Annots" | b"Parent" | b"Tabs" | b"LastModified"))
            .all(|k| self.same(a.get(k).ok(), b.get(k).ok()));
        for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
            same = same && self.same(st::inherited(self.a, id, k), st::inherited(self.b, id, k));
        }
        if !same {
            self.note(Severity::Forbidden, format!("The content of page {number} was changed."));
        }

        let list = |d: &'a Document, p: &'a Dictionary| -> Vec<&'a Object> {
            st::array(d, p, "Annots").into_iter().flatten().collect()
        };
        let (la, lb) = (list(self.a, a), list(self.b, b));
        let severity = match self.policy.level {
            Some(3) => Severity::Allowed,
            Some(_) => Severity::Forbidden,
            None => Severity::Questionable,
        };
        let is_widget = |o: &Object| o.as_reference().is_ok_and(|r| widgets.contains(&r));
        for o in lb.iter().filter(|o| !is_widget(o)) {
            match la.iter().find(|x| x == &o) {
                None => self.note(severity, format!("A comment was added on page {number}.")),
                Some(x) if !self.same(Some(x), Some(o)) => {
                    self.note(severity, format!("A comment was changed on page {number}."))
                }
                Some(_) => {}
            }
        }
        if la.iter().any(|o| !is_widget(o) && !lb.contains(o)) {
            self.note(severity, format!("A comment was removed on page {number}."));
        }
    }

    /// Compares form fields and returns every widget that was accounted for.
    fn fields(&mut self) -> HashSet<ObjectId> {
        let (fa, fb) = (fields::all(self.a), fields::all(self.b));
        let certified = self.policy.level;
        // Not forbidden by anyone, yet not something a signer expects either.
        let odd = if certified.is_some() { Severity::Forbidden } else { Severity::Questionable };
        let filling = if certified == Some(1) { Severity::Forbidden } else { Severity::Allowed };
        let mut widgets = HashSet::new();
        for (name, f) in &fb {
            widgets.extend(f.kids.iter().chain([&f.id]));
            let signed_now = fields::signature(self.b, f).is_some();
            let Some(old) = fa.get(name) else {
                if signed_now {
                    self.note(filling, format!("A signature was added: {name}."));
                } else {
                    self.note(odd, format!("A form field was added: {name}."));
                }
                continue;
            };
            let Some(changed) = self.changed_keys(old, f) else {
                self.note(Severity::Forbidden, format!("The form field {name} was modified."));
                continue;
            };
            if changed.is_empty() {
                continue;
            }
            let was_signed = fields::signature(self.a, old).is_some();
            let only = |allowed: &[&[u8]]| changed.iter().all(|k| allowed.contains(&k.as_slice()));
            if was_signed && !signed_now {
                self.note(odd, format!("The signature {name} was removed."));
            } else if f.kind == "Sig" && !was_signed && only(&[b"V", b"AP", b"AS", b"Lock", b"M", b"MK"]) {
                self.note(filling, format!("The signature field {name} was signed."));
            } else if f.kind != "Sig" && only(&[b"V", b"AP", b"AS", b"I", b"RV", b"M"]) {
                let locked = self.policy.locks.iter().any(|l| l.covers(name));
                self.note(if locked { Severity::Forbidden } else { filling }, format!("The form field {name} was filled in."));
            } else {
                self.note(Severity::Forbidden, format!("The form field {name} was modified."));
            }
        }
        for (name, f) in &fa {
            widgets.extend(f.kids.iter().chain([&f.id]));
            if !fb.contains_key(name) {
                self.note(Severity::Forbidden, format!("The form field {name} was removed."));
            }
        }
        self.form_settings();
        widgets
    }

    fn form_settings(&mut self) {
        // A form that did not exist when signing can only hold new fields, which are listed already.
        let Some(a) = fields::form(self.a) else { return };
        let Some(b) = fields::form(self.b) else {
            return self.note(Severity::Forbidden, "The form was removed.");
        };
        for k in keys(a, b) {
            let ok = match k {
                b"Fields" | b"SigFlags" | b"NeedAppearances" => true,
                // Filling in a field may add fonts, but must not replace any.
                b"DR" => self.only_additions(a, b),
                _ => self.same(a.get(k).ok(), b.get(k).ok()),
            };
            if !ok {
                self.note(Severity::Forbidden, "The form was modified.");
            }
        }
    }

    fn only_additions(&mut self, a: &'a Dictionary, b: &'a Dictionary) -> bool {
        let Some(old) = st::dict(self.a, a, "DR") else { return true };
        let Some(new) = st::dict(self.b, b, "DR") else { return false };
        old.iter().all(|(kind, v)| {
            let (Some(x), y) = (st::as_dict(st::resolve(self.a, v)), new.get(kind).ok()) else {
                return self.same(Some(v), new.get(kind).ok());
            };
            let Some(y) = y.and_then(|y| st::as_dict(st::resolve(self.b, y))) else { return false };
            x.iter().all(|(n, v)| self.same(Some(v), y.get(n).ok()))
        })
    }

    /// Entries that differ on the field or any of its widgets; `None` if the widgets themselves differ.
    fn changed_keys(&mut self, old: &Field, new: &Field) -> Option<BTreeSet<Vec<u8>>> {
        if old.kids.len() != new.kids.len() || old.kind != new.kind {
            return None;
        }
        let mut out = BTreeSet::new();
        for (x, y) in old.kids.iter().zip(&new.kids).chain([(&old.id, &new.id)]) {
            let (a, b) = (self.a.get_dictionary(*x).ok()?, self.b.get_dictionary(*y).ok()?);
            for k in keys(a, b) {
                if k != b"Parent" && k != b"Kids" && !self.same(a.get(k).ok(), b.get(k).ok()) {
                    out.insert(k.to_vec());
                }
            }
        }
        Some(out)
    }

    /// Whether two values are the same, following references on both sides.
    fn same(&mut self, a: Option<&'a Object>, b: Option<&'a Object>) -> bool {
        let (a, b) = match (a, b) {
            (None, None) => return true,
            (Some(a), Some(b)) => (a, b),
            _ => return false,
        };
        let mut visited: HashSet<(ObjectId, ObjectId)> = HashSet::new();
        let mut work: Vec<(&'a Object, &'a Object)> = vec![(a, b)];
        while let Some((a, b)) = work.pop() {
            if let (Object::Reference(x), Object::Reference(y)) = (a, b) {
                if x == y && self.apart.contains(x) || self.equal.contains(&(*x, *y)) || !visited.insert((*x, *y)) {
                    continue;
                }
            }
            let push_dict = |x: &'a Dictionary, y: &'a Dictionary, work: &mut Vec<_>| -> bool {
                keys(x, y).into_iter().filter(|k| *k != b"Parent" && *k != b"Length").all(|k| match (x.get(k), y.get(k)) {
                    (Ok(p), Ok(q)) => {
                        work.push((p, q));
                        true
                    }
                    _ => false,
                })
            };
            let fine = match (st::resolve(self.a, a), st::resolve(self.b, b)) {
                (Object::Array(x), Object::Array(y)) => {
                    work.extend(x.iter().zip(y));
                    x.len() == y.len()
                }
                (Object::Dictionary(x), Object::Dictionary(y)) => push_dict(x, y, &mut work),
                (Object::Stream(x), Object::Stream(y)) => x.content == y.content && push_dict(&x.dict, &y.dict, &mut work),
                (Object::Reference(_), _) | (_, Object::Reference(_)) => false,
                (x, y) => crate::protect::same(x, y),
            };
            if !fine {
                return false;
            }
        }
        self.equal.extend(visited);
        true
    }
}
