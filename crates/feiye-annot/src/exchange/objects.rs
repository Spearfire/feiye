//! Copying objects between documents.

use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use feiye_doc::structure as st;
use std::collections::{HashMap, VecDeque};

/// Follows references from the objects it is given, renumbering as it goes. Pages and the
/// catalog are never pulled in: a comment points at them, but they are not part of it.
pub struct Copier<'a> {
    src: &'a Document,
    pub map: HashMap<ObjectId, ObjectId>,
    pub queue: VecDeque<ObjectId>,
}

impl<'a> Copier<'a> {
    pub fn new(src: &'a Document) -> Self {
        Copier { src, map: HashMap::new(), queue: VecDeque::new() }
    }

    pub fn dict(&mut self, d: &Dictionary, next: &mut dyn FnMut() -> ObjectId) -> Dictionary {
        self.dict_at(d, next, 0)
    }
    fn dict_at(&mut self, d: &Dictionary, next: &mut dyn FnMut() -> ObjectId, depth: usize) -> Dictionary {
        let mut out = Dictionary::new();
        for (k, v) in d.iter() {
            match self.object(v, next, depth + 1) {
                Object::Null => {}
                o => out.set(k.clone(), o),
            }
        }
        out
    }
    pub fn object(&mut self, o: &Object, next: &mut dyn FnMut() -> ObjectId, depth: usize) -> Object {
        if depth > 48 {
            return Object::Null;
        }
        match o {
            Object::Reference(id) => {
                if let Some(new) = self.map.get(id) {
                    return Object::Reference(*new);
                }
                let Ok(target) = self.src.get_object(*id) else { return Object::Null };
                let kind = st::as_dict(target).and_then(|d| d.get(b"Type").ok()).and_then(|t| t.as_name().ok());
                if matches!(kind, Some(b"Page" | b"Pages" | b"Catalog" | b"StructElem" | b"StructTreeRoot")) {
                    return Object::Null;
                }
                let new = next();
                self.map.insert(*id, new);
                self.queue.push_back(*id);
                Object::Reference(new)
            }
            Object::Array(a) => Object::Array(a.iter().map(|o| self.object(o, next, depth + 1)).collect()),
            Object::Dictionary(d) => Object::Dictionary(self.dict_at(d, next, depth)),
            Object::Stream(s) => {
                let mut dict = self.dict_at(&s.dict, next, depth);
                dict.remove(b"Length");
                Object::Stream(Stream::new(dict, s.content.clone()).with_compression(false))
            }
            o => o.clone(),
        }
    }
    /// Copies everything reached so far, and what that reaches in turn.
    pub fn drain(&mut self, next: &mut dyn FnMut() -> ObjectId) -> Vec<(ObjectId, Object)> {
        let mut out = vec![];
        while let Some(old) = self.queue.pop_front() {
            if let Ok(o) = self.src.get_object(old) {
                let copy = self.object(&o.clone(), next, 0);
                out.push((self.map[&old], copy));
            }
        }
        out
    }
}
