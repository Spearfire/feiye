//! Destinations and actions: where bookmarks and links lead, and what we refuse to do.

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, text, Tx};
use std::collections::HashMap;

/// What a link does when clicked. `blocked` explains, in words, why nothing will happen:
/// files can ask viewers to start programs, run scripts or contact servers, and we never do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Target {
    Page {
        page: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
    },
    Url {
        url: String,
    },
    File {
        file: String,
    },
    Action {
        action: String,
    },
    Blocked {
        blocked: String,
    },
}

/// Viewer actions that only move around in the document.
const NAMED: [&str; 7] = ["NextPage", "PrevPage", "FirstPage", "LastPage", "GoBack", "GoForward", "Print"];

fn blocked(why: impl Into<String>) -> Target {
    Target::Blocked { blocked: why.into() }
}

#[derive(Debug, Clone)]
pub struct Dest {
    pub page: usize,
    pub y: Option<f64>,
    /// The explicit destination array.
    pub array: Vec<Object>,
}

/// Resolves explicit and named destinations against one document.
pub struct Resolver<'a> {
    pub doc: &'a Document,
    index: HashMap<ObjectId, usize>,
    names: HashMap<Vec<u8>, &'a Object>,
}

impl<'a> Resolver<'a> {
    pub fn new(doc: &'a Document) -> Resolver<'a> {
        let index = st::pages(doc).into_iter().enumerate().map(|(i, p)| (p, i)).collect();
        let mut names = HashMap::new();
        if let Ok(cat) = doc.catalog() {
            for (k, v) in st::dict(doc, cat, "Dests").into_iter().flat_map(Dictionary::iter) {
                names.insert(k.clone(), v);
            }
            if let Some(tree) = st::dict(doc, cat, "Names").and_then(|n| st::dict(doc, n, "Dests")) {
                st::walk_tree(doc, tree, "Names", &mut |k, v| {
                    if let Ok(k) = k.as_str() {
                        names.insert(k.to_vec(), v);
                    }
                });
            }
        }
        Resolver { doc, index, names }
    }

    pub fn page_index(&self, id: ObjectId) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// `o` is an array, a name/string, or a `<< /D [...] >>` dictionary.
    pub fn dest(&self, o: &Object) -> Option<Dest> {
        let mut o = st::resolve(self.doc, o);
        for _ in 0..8 {
            o = match o {
                Object::Name(n) | Object::String(n, _) => st::resolve(self.doc, self.names.get(n)?),
                Object::Dictionary(d) => st::get(self.doc, d, "D")?,
                Object::Array(a) => return self.explicit(a),
                _ => return None,
            };
        }
        None
    }

    fn explicit(&self, a: &[Object]) -> Option<Dest> {
        let page = match a.first()? {
            Object::Reference(id) => self.page_index(*id)?,
            // Not allowed for local destinations, but common enough.
            Object::Integer(n) => usize::try_from(*n).ok().filter(|n| *n < self.index.len())?,
            _ => return None,
        };
        let number = |i: usize| a.get(i).and_then(|o| st::number(st::resolve(self.doc, o)));
        let kind = a.get(1).and_then(|o| st::resolve(self.doc, o).as_name().ok());
        let y = match kind {
            Some(b"XYZ") => number(3),
            Some(b"FitH" | b"FitBH") => number(2),
            Some(b"FitR") => number(5),
            _ => None,
        };
        Some(Dest { page, y, array: a.to_vec() })
    }

    /// Target of a link annotation or bookmark (`/Dest` or `/A`). `None` when it leads nowhere.
    pub fn target(&self, d: &Dictionary) -> Option<Target> {
        if let Some(o) = st::get(self.doc, d, "Dest") {
            return self.dest(o).map(|d| Target::Page { page: d.page, y: d.y });
        }
        self.action(st::dict(self.doc, d, "A")?)
    }

    /// The destination of `/Dest` or a GoTo action.
    pub fn local(&self, d: &Dictionary) -> Option<Dest> {
        if let Some(o) = st::get(self.doc, d, "Dest") {
            return self.dest(o);
        }
        let a = st::dict(self.doc, d, "A")?;
        (st::name(self.doc, a, "S")? == "GoTo").then(|| self.dest(st::get(self.doc, a, "D")?))?
    }

    fn action(&self, a: &Dictionary) -> Option<Target> {
        let doc = self.doc;
        Some(match st::name(doc, a, "S")?.as_str() {
            "GoTo" => {
                let d = self.dest(st::get(doc, a, "D")?)?;
                Target::Page { page: d.page, y: d.y }
            }
            "URI" => self.url(&st::text(doc, a, "URI")?),
            "GoToR" => file_target(&file_name(doc, st::get(doc, a, "F")?)?),
            "Launch" => {
                let f = st::get(doc, a, "F")
                    .and_then(|f| file_name(doc, f))
                    .or_else(|| st::text(doc, st::dict(doc, a, "Win")?, "F"));
                match f {
                    Some(f) if f.to_lowercase().ends_with(".pdf") => file_target(&f),
                    Some(f) => blocked(format!("This link tries to start “{f}” on your computer.")),
                    None => blocked("This link tries to start a program on your computer."),
                }
            }
            "JavaScript" => blocked("This link runs a script, which Feiye does not do."),
            "SubmitForm" => blocked("This link sends form data to a server."),
            "ImportData" => blocked("This link reads data from another file."),
            "GoToE" => blocked("This link opens a document inside an attachment. Save the attachment to open it."),
            "Named" => {
                let n = st::name(doc, a, "N")?;
                if NAMED.contains(&n.as_str()) {
                    Target::Action { action: n }
                } else {
                    blocked(format!("This link uses the viewer command “{n}”, which is not supported."))
                }
            }
            other => blocked(format!("This link uses the action “{other}”, which is not supported.")),
        })
    }

    fn url(&self, raw: &str) -> Target {
        let base = || {
            let b = st::text(self.doc, st::dict(self.doc, self.doc.catalog().ok()?, "URI")?, "Base")?;
            matches!(url_target(&b), Target::Url { .. }).then_some(b)
        };
        let clean = clean_url(raw);
        if scheme(&clean).is_none() && !clean.starts_with("www.") && !clean.starts_with("//") {
            if let Some(b) = base() {
                return Target::Url { url: format!("{}/{}", b.trim_end_matches('/'), clean.trim_start_matches('/')) };
            }
        }
        url_target(raw)
    }
}

/// Control characters and blanks are used to disguise schemes ("java\nscript:").
fn clean_url(raw: &str) -> String {
    raw.trim().chars().filter(|c| !c.is_control()).collect()
}
fn scheme(url: &str) -> Option<String> {
    let (s, _) = url.split_once(':')?;
    let ok = s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-".contains(c));
    ok.then(|| s.to_ascii_lowercase())
}

pub fn url_target(raw: &str) -> Target {
    let url = clean_url(raw);
    match scheme(&url).as_deref() {
        Some("http" | "https" | "mailto") => Target::Url { url },
        Some("file") => file_target(url.get(5..).unwrap_or_default()),
        Some("javascript" | "vbscript" | "data") => blocked("This link runs a script, which Feiye does not do."),
        Some(s) => blocked(format!("Feiye does not open “{s}:” links.")),
        None if url.starts_with("//") || url.starts_with("\\\\") => file_target(&url),
        None if url.split('/').next().is_some_and(|h| h.contains('.') && !h.contains(' ') && !h.starts_with('.')) => {
            Target::Url { url: format!("http://{url}") }
        }
        None => blocked("This link has an incomplete address."),
    }
}

fn file_target(f: &str) -> Target {
    let slashes = f.trim().replace('\\', "/");
    if slashes.starts_with("//") && !slashes.starts_with("///") {
        // Merely touching a network path makes Windows send the user's credentials.
        return blocked("This link points to a file on another computer, which could reveal your sign-in details.");
    }
    if scheme(&slashes).is_some_and(|s| s.len() > 1) {
        return url_target(f);
    }
    if !slashes.to_lowercase().ends_with(".pdf") {
        return blocked(format!("This link opens “{f}”, which is not a PDF."));
    }
    Target::File { file: if slashes.starts_with("///") { slashes[2..].to_string() } else { f.trim().to_string() } }
}

/// Path in a file specification (string or dictionary).
pub fn file_name(doc: &Document, spec: &Object) -> Option<String> {
    match st::resolve(doc, spec) {
        o @ Object::String(..) => text::of(o),
        Object::Dictionary(d) => ["UF", "F", "Unix", "DOS", "Mac"].iter().find_map(|k| st::text(doc, d, k)),
        _ => None,
    }
}

/// Writes `/Dest` or `/A` for a target the user chose.
pub fn write_target(tx: &Tx, d: &mut Dictionary, target: &Target) -> Result<()> {
    let action = |s: &str, k: &str, v: Object| {
        let mut a = dictionary! { "Type" => "Action", "S" => s };
        a.set(k, v);
        a
    };
    let (key, value): (&str, Object) = match target {
        Target::Page { page, y } => ("Dest", page_dest(tx, *page, *y)?.into()),
        Target::Url { url } => match url_target(url) {
            Target::Url { url } => {
                // URIs are 7-bit; everything else is percent-encoded.
                let mut ascii = Vec::with_capacity(url.len());
                for b in url.bytes() {
                    if b.is_ascii() && b != b' ' {
                        ascii.push(b);
                    } else {
                        ascii.extend_from_slice(format!("%{b:02X}").as_bytes());
                    }
                }
                ("A", action("URI", "URI", Object::string_literal(ascii)).into())
            }
            Target::Blocked { .. } => return Err(Error::Invalid("Enter a web address (http or https) or an e-mail address (mailto:).".into())),
            other => return write_target(tx, d, &other),
        },
        Target::File { file } => match file_target(file) {
            Target::File { file } => {
                let spec = dictionary! { "Type" => "Filespec", "F" => text::string(&file), "UF" => text::string(&file) };
                let mut a = action("GoToR", "F", spec.into());
                a.set("D", vec![Object::Integer(0), Object::Name(b"Fit".to_vec())]);
                ("A", a.into())
            }
            Target::Blocked { blocked } => return Err(Error::Invalid(blocked)),
            other => return write_target(tx, d, &other),
        },
        Target::Action { action: n } if NAMED.contains(&n.as_str()) => ("A", action("Named", "N", st::name_object(n)).into()),
        Target::Action { action } => return Err(Error::Unsupported(format!("Links cannot run “{action}”."))),
        Target::Blocked { .. } => return Err(Error::Invalid("Choose where the link should go.".into())),
    };
    d.remove(b"A");
    d.remove(b"Dest");
    d.set(key, value);
    Ok(())
}

pub fn page_dest(doc: &Document, page: usize, y: Option<f64>) -> Result<Vec<Object>> {
    let id = st::page(doc, page)?;
    let name = |s: &str| st::name_object(s);
    Ok(match y {
        Some(y) => vec![id.into(), name("XYZ"), Object::Null, st::real(y), Object::Null],
        None => vec![id.into(), name("Fit")],
    })
}
