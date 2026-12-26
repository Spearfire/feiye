//! "Comments and forms": which annotations end up on paper.

use crate::settings::Content;
use feiye_core::Result;
use feiye_doc::lopdf::{Dictionary, Document, Object, ObjectId};
use feiye_doc::{structure as st, WorkingDoc};
use std::sync::Arc;

const HIDDEN: i64 = 1 << 1;
const PRINT: i64 = 1 << 2;
const NO_VIEW: i64 = 1 << 5;

#[derive(PartialEq)]
enum Verdict {
    Keep,
    /// Printable but hidden on screen, which the renderer would skip.
    Reveal,
    Drop,
}

fn judge(doc: &Document, a: &Dictionary, mode: Content) -> Verdict {
    let kind = st::name(doc, a, "Subtype").unwrap_or_default();
    let wanted = match kind.as_str() {
        "Widget" => true,
        // Never drawn on paper, so not worth a rewrite.
        "Link" | "Popup" => return Verdict::Keep,
        "Stamp" => matches!(mode, Content::Markups | Content::Stamps),
        "Text" | "FreeText" | "Line" | "Square" | "Circle" | "Polygon" | "PolyLine" | "Highlight" | "Underline"
        | "Squiggly" | "StrikeOut" | "Caret" | "Ink" | "FileAttachment" | "Sound" | "Redact" => mode == Content::Markups,
        // Watermarks, printer's marks and posters of media belong to the page.
        _ => mode != Content::FormsOnly,
    };
    let flags = st::int(doc, a, "F").unwrap_or(0);
    if !wanted {
        return Verdict::Drop;
    }
    if kind == "Widget" {
        // The form engine ignores the print flag, so buttons marked "screen only" are removed here.
        if flags & HIDDEN != 0 || flags & PRINT == 0 {
            return Verdict::Drop;
        }
        if flags & NO_VIEW != 0 {
            return Verdict::Reveal;
        }
    }
    Verdict::Keep
}

fn annotations(doc: &Document, page: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page).ok().and_then(|p| st::array(doc, p, "Annots")).cloned().unwrap_or_default()
}

/// Whether printing this document as it is would show something it should not, or miss something.
pub fn needs_filter(doc: &Document, mode: Content) -> bool {
    mode == Content::FormsOnly
        || doc.page_iter().any(|p| {
            let annots = doc.get_dictionary(p).ok().and_then(|p| st::array(doc, p, "Annots"));
            annots.into_iter().flatten().any(|a| {
                st::as_dict(st::resolve(doc, a)).is_some_and(|a| judge(doc, a, mode) != Verdict::Keep)
            })
        })
}

/// A copy of the document holding only what should be printed.
pub fn filter(bytes: &Arc<Vec<u8>>, mode: Content) -> Result<Vec<u8>> {
    let mut w = WorkingDoc::open(bytes.as_ref().clone(), None)?;
    w.edit("Print", |tx| {
        for page in st::pages(tx) {
            let old = annotations(tx, page);
            let mut kept = Vec::with_capacity(old.len());
            for a in &old {
                let Some(d) = st::as_dict(st::resolve(tx, a)) else { continue };
                match judge(tx, d, mode) {
                    Verdict::Drop => {}
                    Verdict::Keep => kept.push(a.clone()),
                    Verdict::Reveal => {
                        let mut d = d.clone();
                        let flags = st::int(tx, &d, "F").unwrap_or(0);
                        d.set("F", flags & !NO_VIEW);
                        // The form still points at the old object, so change that one in place.
                        if let Object::Reference(id) = a {
                            tx.set(*id, d);
                            kept.push(a.clone());
                        } else {
                            kept.push(Object::Dictionary(d));
                        }
                    }
                }
            }
            if kept.len() != old.len() || mode == Content::FormsOnly {
                let page = tx.dict_mut(page)?;
                page.set("Annots", kept);
                if mode == Content::FormsOnly {
                    page.remove(b"Contents");
                }
            }
        }
        Ok(())
    })?;
    Ok(w.bytes().as_ref().clone())
}
