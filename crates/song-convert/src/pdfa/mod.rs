//! PDF/A-2b, the archiving format.
//!
//! What can be changed without altering how pages look is changed. What cannot (fonts that
//! are not in the file, uncalibrated CMYK, attachments...) is reported, and then nothing is
//! written: a file must not claim to be PDF/A when it is not.

mod check;
mod fix;
mod icc;
mod xmp;

use crate::pdfout;
use lopdf::{dictionary, Document, Object, Stream};
use song_core::{Error, Result};
use song_doc::{structure as st, text};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What stands in the way, in words for the user.
pub type Problems = BTreeSet<String>;

pub fn convert(source: &Document, pages: &[usize], title: &str) -> Result<Vec<u8>> {
    let mut d = source.clone();
    let mut problems = Problems::new();
    if st::is_signed(&d) {
        problems.insert("It is digitally signed, and converting it would break the signature.".into());
    }
    pdfout::keep_pages(&mut d, pages)?;
    fix::catalog(&mut d, &mut problems)?;
    // Whatever the catalog no longer points at does not have to conform.
    d.trailer.remove(b"Encrypt");
    d.prune_objects();
    fix::objects(&mut d, &mut problems);
    fix::resources(&mut d);
    d.prune_objects();
    check::objects(&d, &mut problems);
    check::content(&d, &mut problems);
    if !problems.is_empty() {
        let list: Vec<String> = problems.iter().map(|p| format!("• {p}")).collect();
        return Err(Error::Invalid(format!("This document cannot be saved as PDF/A:\n{}", list.join("\n"))));
    }
    describe(&mut d, title)?;
    d.version = "1.7".into();
    pdfout::save(&mut d)
}

/// Metadata, output intent and file identifier.
fn describe(d: &mut Document, title: &str) -> Result<()> {
    let get = |k| pdfout::info(d, k).map(|s| s.replace(char::is_control, " ")).filter(|s| !s.trim().is_empty());
    let date = |k| {
        let v = pdfout::info(d, k)?;
        // Rewritten so the PDF date and the XMP date are certain to agree.
        let digits: String = v.trim_start_matches("D:").chars().take_while(char::is_ascii_digit).collect();
        (digits.len() == 14).then(|| {
            let iso = text::date_to_iso(&v);
            let zone = iso.get(19..).filter(|z| !z.is_empty()).unwrap_or("Z");
            format!(
                "D:{digits}{}",
                if zone == "Z" { "Z".to_string() } else { format!("{}'{}'", &zone[..3], &zone[4..6]) }
            )
        })
    };
    let now = text::now();
    let about = xmp::About {
        title: title.replace(char::is_control, " "),
        author: get("Author"),
        subject: get("Subject"),
        keywords: get("Keywords"),
        creator: get("Creator"),
        producer: get("Producer").unwrap_or_else(|| "Song PDF Viewer".into()),
        created: date("CreationDate").unwrap_or_else(|| now.clone()),
        modified: now,
    };
    let mut info = dictionary! {
    "Title" => text::string(&about.title), "Producer" => text::string(&about.producer),
    "CreationDate" => text::string(&about.created), "ModDate" => text::string(&about.modified) };
    for (k, v) in [
        ("Author", &about.author),
        ("Subject", &about.subject),
        ("Keywords", &about.keywords),
        ("Creator", &about.creator),
    ] {
        if let Some(v) = v {
            info.set(k, text::string(v));
        }
    }
    let info = d.add_object(info);
    d.trailer.set("Info", info);
    let packet = Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, xmp::packet(&about));
    let metadata = d.add_object(packet.with_compression(false));
    let mut profile = Stream::new(dictionary! { "N" => 3 }, icc::srgb());
    let _ = profile.compress();
    let profile = d.add_object(profile);
    let intent = d.add_object(dictionary! {
    "Type" => "OutputIntent", "S" => "GTS_PDFA1", "OutputConditionIdentifier" => text::string(icc::NAME),
    "Info" => text::string(icc::NAME), "RegistryName" => text::string("http://www.color.org"),
    "DestOutputProfile" => profile });
    let root = d.catalog_mut().map_err(Error::pdf)?;
    root.set("Metadata", metadata);
    root.set("OutputIntents", vec![intent.into()]);
    if d.trailer.get(b"ID").and_then(Object::as_array).map_or(0, Vec::len) != 2 {
        let part = |n: u8| {
            let mut h = DefaultHasher::new();
            (n, &about.title, &about.modified, d.objects.len(), std::process::id()).hash(&mut h);
            h.finish().to_be_bytes()
        };
        let id = Object::String([part(1), part(2)].concat(), lopdf::StringFormat::Hexadecimal);
        d.trailer.set("ID", vec![id.clone(), id]);
    }
    Ok(())
}
