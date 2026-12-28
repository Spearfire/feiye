//! Document properties, kept identical in the `/Info` dictionary and the XMP packet.

use crate::dest::Resolver;
use crate::util::any;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use regex::Regex;
use serde::{Deserialize, Serialize};
use feiye_core::{Error, Result};
use feiye_doc::{structure as st, text, Tx};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize)]
pub struct PageSize {
    pub width: f64,
    pub height: f64,
    pub count: usize,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct FontInfo {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub embedded: bool,
    pub subset: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Info {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub creator: String,
    pub producer: String,
    /// ISO dates, empty when unknown.
    pub created: String,
    pub modified: String,
    pub version: String,
    pub file_size: usize,
    pub page_sizes: Vec<PageSize>,
    pub tagged: bool,
    pub linearized: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conformance: Option<String>,
    pub signed: bool,
    pub has_form: bool,
    pub has_javascript: bool,
    pub fonts: Vec<FontInfo>,
    pub custom: BTreeMap<String, String>,
    /// Initial view, in the same terms `set` takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_page: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

fn info_dict(doc: &Document) -> Dictionary {
    st::dict(doc, &doc.trailer, "Info").cloned().unwrap_or_default()
}

/// The document title, if it has one.
pub fn title(doc: &Document) -> Option<String> {
    st::text(doc, &info_dict(doc), "Title").filter(|t| !t.trim().is_empty())
}

pub fn get(doc: &Document, bytes: &[u8]) -> Info {
    let info = info_dict(doc);
    let xmp = xmp_text(doc).unwrap_or_default();
    let entry = |key: &str, xmp_key: &str| {
        st::text(doc, &info, key).filter(|s| !s.is_empty()).or_else(|| xmp_value(&xmp, xmp_key)).unwrap_or_default()
    };
    let date = |key: &str, xmp_key: &str| {
        st::text(doc, &info, key).map(|d| text::date_to_iso(&d)).or_else(|| xmp_value(&xmp, xmp_key)).unwrap_or_default()
    };
    let known = ["Title", "Author", "Subject", "Keywords", "Creator", "Producer", "CreationDate", "ModDate", "Trapped"];
    let custom = info
        .iter()
        .map(|(k, v)| (String::from_utf8_lossy(k).into_owned(), v))
        .filter(|(k, _)| !known.contains(&k.as_str()))
        .filter_map(|(k, v)| Some((k, text::of(st::resolve(doc, v))?)))
        .collect();
    let mut page_sizes: Vec<PageSize> = vec![];
    for p in st::pages(doc) {
        let g = st::geometry(doc, p);
        let (width, height) = (g.width * g.unit, g.height * g.unit);
        match page_sizes.iter_mut().find(|s| (s.width - width).abs() < 0.5 && (s.height - height).abs() < 0.5) {
            Some(s) => s.count += 1,
            None => page_sizes.push(PageSize { width, height, count: 1 }),
        }
    }
    page_sizes.sort_by_key(|s| std::cmp::Reverse(s.count));
    let cat = doc.catalog().cloned().unwrap_or_default();
    let version = st::name(doc, &cat, "Version").filter(|v| *v > doc.version).unwrap_or_else(|| doc.version.clone());
    let open = st::get(doc, &cat, "OpenAction").and_then(|o| {
        let r = Resolver::new(doc);
        match o {
            Object::Dictionary(a) => r.dest(st::get(doc, a, "D")?),
            o => r.dest(o),
        }
    });
    Info {
        title: entry("Title", "dc:title"),
        author: entry("Author", "dc:creator"),
        subject: entry("Subject", "dc:description"),
        keywords: entry("Keywords", "pdf:Keywords"),
        creator: entry("Creator", "xmp:CreatorTool"),
        producer: entry("Producer", "pdf:Producer"),
        created: date("CreationDate", "xmp:CreateDate"),
        modified: date("ModDate", "xmp:ModifyDate"),
        version,
        file_size: bytes.len(),
        page_sizes,
        tagged: st::dict(doc, &cat, "MarkInfo").and_then(|m| st::get(doc, m, "Marked")) == Some(&Object::Boolean(true)),
        linearized: is_linearized(bytes),
        conformance: conformance(&xmp),
        signed: st::is_signed(doc),
        has_form: crate::fields::acro_form(doc).and_then(|f| st::array(doc, f, "Fields")).is_some_and(|f| !f.is_empty()),
        has_javascript: has_javascript(doc),
        fonts: fonts(doc),
        custom,
        open_page: open.map(|d| d.page),
        layout: st::name(doc, &cat, "PageLayout"),
        mode: st::name(doc, &cat, "PageMode"),
    }
}

/// Linearized files start with a parameter dictionary whose `/L` is the exact file length;
/// after an appended change it no longer matches and the file counts as ordinary.
fn is_linearized(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).into_owned();
    let Some(at) = head.find("/Linearized") else { return false };
    let dict = head[at..].split(">>").next().unwrap_or_default();
    Regex::new(r"/L\s+(\d+)").unwrap().captures(dict).is_some_and(|c| c[1].parse() == Ok(bytes.len()))
}

fn has_javascript(doc: &Document) -> bool {
    doc.objects.values().any(|o| {
        any(o, &|o| {
            st::as_dict(o).is_some_and(|d| {
                d.has(b"JS") || d.get(b"S").and_then(Object::as_name).is_ok_and(|s| s == b"JavaScript")
            })
        })
    })
}

fn conformance(xmp: &str) -> Option<String> {
    let v = |k: &str| xmp_value(xmp, k);
    if let Some(part) = v("pdfaid:part") {
        return Some(format!("PDF/A-{part}{}", v("pdfaid:conformance").unwrap_or_default().to_lowercase()));
    }
    if let Some(x) = v("pdfxid:GTS_PDFXVersion").or_else(|| v("pdfx:GTS_PDFXVersion")) {
        return Some(x);
    }
    v("pdfuaid:part").map(|p| format!("PDF/UA-{p}"))
}

fn fonts(doc: &Document) -> Vec<FontInfo> {
    let mut out = BTreeSet::new();
    // Fonts are often written inline in resource dictionaries, so look inside objects too.
    for o in doc.objects.values() {
        collect_fonts(doc, o, &mut out, 0);
    }
    out.into_iter().collect()
}

fn collect_fonts(doc: &Document, o: &Object, out: &mut BTreeSet<FontInfo>, depth: u32) {
    if depth > 16 {
        return;
    }
    if let Object::Array(a) = o {
        a.iter().for_each(|o| collect_fonts(doc, o, out, depth + 1));
        return;
    }
    let Some(d) = st::as_dict(o) else { return };
    d.iter().for_each(|(_, o)| collect_fonts(doc, o, out, depth + 1));
    let kind = st::name(doc, d, "Subtype").unwrap_or_default();
    if !d.has_type(b"Font") || kind.starts_with("CIDFont") {
        return;
    }
    let base = st::name(doc, d, "BaseFont").unwrap_or_else(|| "Unnamed".into());
    let child = st::array(doc, d, "DescendantFonts").and_then(|a| st::as_dict(st::resolve(doc, a.first()?)));
    let descriptor = st::dict(doc, child.unwrap_or(d), "FontDescriptor");
    let embedded = kind == "Type3" || descriptor.is_some_and(|f| ["FontFile", "FontFile2", "FontFile3"].iter().any(|k| f.has(k.as_bytes())));
    let tag = base.split_once('+').filter(|(t, _)| t.len() == 6 && t.bytes().all(|b| b.is_ascii_uppercase()));
    let kind = match (kind.as_str(), child.and_then(|c| st::name(doc, c, "Subtype")).as_deref()) {
        ("Type0", Some("CIDFontType2")) => "TrueType (CID)".to_string(),
        ("Type0", _) => "Type 1 (CID)".to_string(),
        ("Type1" | "MMType1", _) => "Type 1".to_string(),
        ("Type3", _) => "Type 3".to_string(),
        (k, _) => k.to_string(),
    };
    out.insert(FontInfo { subset: tag.is_some(), name: tag.map_or(base.clone(), |(_, n)| n.to_string()), kind, embedded });
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Change {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub open_page: Option<usize>,
    pub layout: Option<String>,
    pub mode: Option<String>,
}

const LAYOUTS: [&str; 6] = ["SinglePage", "OneColumn", "TwoColumnLeft", "TwoColumnRight", "TwoPageLeft", "TwoPageRight"];
const MODES: [&str; 6] = ["UseNone", "UseOutlines", "UseThumbs", "FullScreen", "UseOC", "UseAttachments"];

/// Omitted entries stay as they are; an empty string clears one.
pub fn set(tx: &mut Tx, c: &Change) -> Result<()> {
    let now = text::now();
    let texts = [("Title", &c.title), ("Author", &c.author), ("Subject", &c.subject), ("Keywords", &c.keywords)];
    if texts.iter().any(|(_, v)| v.is_some()) {
        let mut info = info_dict(tx);
        // Fields left alone may exist in only one of the two places: bring both in line.
        let xmp = xmp_text(tx).unwrap_or_default();
        for ((key, v), xmp_key) in texts.iter().zip(["dc:title", "dc:creator", "dc:description", "pdf:Keywords"]) {
            let value = v.as_ref().cloned().or_else(|| st::text(tx, &info, key)).or_else(|| xmp_value(&xmp, xmp_key));
            match value.as_deref().map(str::trim) {
                Some("") | None => {
                    info.remove(key.as_bytes());
                }
                Some(s) => info.set(*key, text::string(s)),
            }
        }
        info.set("ModDate", Object::string_literal(now.clone()));
        write_info(tx, info.clone())?;
        let get = |k: &str| st::text(tx, &info, k).unwrap_or_default();
        let new = sync_xmp(xmp_text(tx), &get("Title"), &get("Author"), &get("Subject"), &get("Keywords"), &text::date_to_iso(&now));
        let mut stream = Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, new.into_bytes());
        stream.allows_compression = false;
        let id: Option<ObjectId> = tx.catalog().map_err(Error::pdf)?.get(b"Metadata").and_then(Object::as_reference).ok();
        match id {
            Some(id) => tx.set(id, stream),
            None => {
                let id = tx.add(stream);
                tx.catalog_mut()?.set("Metadata", id);
            }
        }
    }
    if let Some(p) = c.open_page {
        let page = st::page(tx, p)?;
        let dest = vec![page.into(), st::name_object("XYZ"), Object::Null, Object::Null, Object::Null];
        tx.catalog_mut()?.set("OpenAction", dest);
    }
    for (key, value, allowed) in [("PageLayout", &c.layout, LAYOUTS), ("PageMode", &c.mode, MODES)] {
        let Some(v) = value else { continue };
        if v.is_empty() {
            tx.catalog_mut()?.remove(key.as_bytes());
            continue;
        }
        let v = allowed
            .iter()
            .find(|a| a.eq_ignore_ascii_case(v))
            .ok_or_else(|| Error::Invalid(format!("“{v}” is not a known view. Use one of: {}.", allowed.join(", "))))?;
        tx.catalog_mut()?.set(key, st::name_object(v));
    }
    Ok(())
}

fn write_info(tx: &mut Tx, info: Dictionary) -> Result<()> {
    match tx.trailer.get(b"Info").and_then(Object::as_reference) {
        Ok(id) => tx.set(id, info),
        Err(_) => {
            let id = tx.add(info);
            tx.trailer_mut().set("Info", id);
        }
    }
    Ok(())
}

fn xmp_text(doc: &Document) -> Option<String> {
    let s = st::get(doc, doc.catalog().ok()?, "Metadata")?.as_stream().ok()?;
    let b = s.get_plain_content_with_limit(32 << 20).ok()?;
    match b.as_slice() {
        [0xFE, 0xFF, ..] | [0xFF, 0xFE, ..] => Some(text::decode(&b)),
        _ => String::from_utf8(b).ok().map(|s| s.trim_start_matches('\u{FEFF}').to_string()),
    }
}

/// First value of a property, written as an element (possibly holding a list) or an attribute.
fn xmp_value(xmp: &str, key: &str) -> Option<String> {
    let k = regex::escape(key);
    let element = Regex::new(&format!(r"(?s)<{k}(?:\s[^>]*[^/>]|\s*)>(.*?)</{k}>")).ok()?;
    let attribute = Regex::new(&format!(r#"(?s)\b{k}\s*=\s*(?:"([^"]*)"|'([^']*)')"#)).ok()?;
    let raw = match element.captures(xmp) {
        Some(c) => {
            let body = &c[1];
            let items = Regex::new(r"(?s)<rdf:li(?:\s[^>]*[^/>]|\s*)>(.*?)</rdf:li>").ok()?;
            let list: Vec<&str> = items.captures_iter(body).filter_map(|c| c.get(1)).map(|m| m.as_str()).collect();
            match list[..] {
                [] if body.contains('<') => return None,
                [] => body.to_string(),
                // Language alternatives: the first is the default. Creators are joined.
                _ if body.contains("rdf:Alt") => list[0].to_string(),
                _ => list.join(", "),
            }
        }
        None => {
            let c = attribute.captures(xmp)?;
            c.get(1).or_else(|| c.get(2))?.as_str().to_string()
        }
    };
    let v = raw.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_string())
}

fn escape(s: &str) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    clean.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Swaps our six properties inside an existing packet and leaves all others (such as the
/// PDF/A identification) alone; without a usable packet writes a new one.
fn sync_xmp(old: Option<String>, title: &str, author: &str, subject: &str, keywords: &str, now: &str) -> String {
    let mut body = String::new();
    for (key, list, v) in [("dc:title", "Alt", title), ("dc:creator", "Seq", author), ("dc:description", "Alt", subject)] {
        if !v.is_empty() {
            let lang = if list == "Alt" { " xml:lang=\"x-default\"" } else { "" };
            body += &format!("   <{key}><rdf:{list}><rdf:li{lang}>{}</rdf:li></rdf:{list}></{key}>\n", escape(v));
        }
    }
    if !keywords.is_empty() {
        body += &format!("   <pdf:Keywords>{}</pdf:Keywords>\n", escape(keywords));
    }
    body += &format!("   <xmp:ModifyDate>{now}</xmp:ModifyDate>\n   <xmp:MetadataDate>{now}</xmp:MetadataDate>\n");
    let block = format!(
        "  <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n{body}  </rdf:Description>\n "
    );
    if let Some(mut x) = old {
        let keys = ["dc:title", "dc:creator", "dc:description", "pdf:Keywords", "xmp:ModifyDate", "xmp:MetadataDate"];
        for k in keys {
            for pattern in [
                format!(r"(?s)\s*<{k}(?:\s[^>]*)?/>"),
                format!(r"(?s)\s*<{k}(?:\s[^>]*)?>.*?</{k}>"),
                format!(r#"(?s)\s+{k}\s*=\s*(?:"[^"]*"|'[^']*')"#),
            ] {
                x = Regex::new(&pattern).unwrap().replace_all(&x, "").into_owned();
            }
        }
        if let Some(at) = x.rfind("</rdf:RDF>") {
            x.insert_str(at, &block);
            return x;
        }
    }
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n \
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n{block}</rdf:RDF>\n</x:xmpmeta>\n{}<?xpacket end=\"w\"?>",
        format!("{}\n", " ".repeat(99)).repeat(10)
    )
}

/// Copies title, author, subject and keywords from another document.
pub(crate) fn copy_from(tx: &mut Tx, from: &Document) -> Result<()> {
    let info = info_dict(from);
    let get = |k: &str| st::text(from, &info, k);
    set(tx, &Change { title: get("Title"), author: get("Author"), subject: get("Subject"), keywords: get("Keywords"), ..Default::default() })
}
