mod check;
mod fix;
pub mod icc;
mod press;
mod xmp;

use crate::pdf_out;
use lopdf::{dictionary, Document, Object, Stream};
use core_engine::{Error, Result};
use atlas_engine::{structure as st, text};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

pub type Problems = BTreeSet<String>;

/// Makes a copy for an archive (PDF/A-2b) or, with the profile of a press, for a print shop (PDF/X-4).
pub fn convert(source: &Document, pages: &[usize], title: &str, profile: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut d = source.clone();
    let mut problems = Problems::new();
    if st::is_signed(&d) {
        problems.insert("It is digitally signed, and converting it would break the signature.".into());
    }
    pdf_out::keep_pages(&mut d, pages)?;
    fix::catalog(&mut d, &mut problems)?;
    if profile.is_some() {
        press::pages(&mut d, &mut problems);
    }
    d.trailer.remove(b"Encrypt");
    d.prune_objects();
    fix::objects(&mut d, &mut problems);
    fix::resources(&mut d);
    if let Some(p) = profile {
        press::colors(&mut d, p);
    }
    d.prune_objects();
    check::objects(&d, &mut problems);
    check::content(&d, &mut problems);
    if profile.is_some() {
        problems.remove(check::CMYK);
    }
    if !problems.is_empty() {
        let list: Vec<String> = problems.iter().map(|p| format!("• {p}")).collect();
        let message = format!("This document cannot be saved as PDF/A:\n{}", list.join("\n"));
        return Err(Error::Invalid(if profile.is_some() { message.replace("PDF/A", "PDF/X") } else { message }));
    }
    describe(&mut d, title, profile)?;
    d.version = if profile.is_some() { "1.6" } else { "1.7" }.into();
    pdf_out::save(&mut d)
}

fn describe(d: &mut Document, title: &str, press: Option<&[u8]>) -> Result<()> {
    let get = |k| pdf_out::info(d, k).map(|s| s.replace(char::is_control, " ")).filter(|s| !s.trim().is_empty());
    let date = |k| {
        let v = pdf_out::info(d, k)?;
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
        producer: get("Producer").unwrap_or_else(|| "Feiye".into()),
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
    if press.is_some() {
        info.set("Trapped", st::name_object("False"));
        info.set("GTS_PDFXVersion", text::string("PDF/X-4"));
    }
    let info = d.add_object(info);
    d.trailer.set("Info", info);
    let part = |n: u8| {
        let mut h = DefaultHasher::new();
        (n, &about.title, &about.modified, d.objects.len(), std::process::id()).hash(&mut h);
        h.finish().to_be_bytes()
    };
    let own = [part(1), part(2)].concat();
    let id = own.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let packet = Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, xmp::packet(&about, press.map(|_| format!("uuid:{id}")).as_deref()));
    let metadata = d.add_object(packet.with_compression(false));
    let (channels, profile) = press.map_or_else(|| (3, icc::srgb()), |p| (4, p.to_vec()));
    let name = icc::read(&profile).map(|p| p.name).filter(|n| !n.is_empty()).unwrap_or_else(|| "Custom".into());
    let mut profile = Stream::new(dictionary! { "N" => channels }, profile);
    let _ = profile.compress();
    let profile = d.add_object(profile);
    let mut intent = dictionary! {
    "Type" => "OutputIntent", "S" => "GTS_PDFA1", "OutputConditionIdentifier" => text::string(icc::NAME),
    "Info" => text::string(&name), "RegistryName" => text::string("http://www.color.org"),
    "DestOutputProfile" => profile };
    if press.is_some() {
        intent.set("S", st::name_object("GTS_PDFX"));
        intent.set("OutputConditionIdentifier", text::string("Custom"));
        intent.set("OutputCondition", text::string(&name));
        intent.remove(b"RegistryName");
    }
    let intent = d.add_object(intent);
    let root = d.catalog_mut().map_err(Error::pdf)?;
    root.set("Metadata", metadata);
    root.set("OutputIntents", vec![intent.into()]);
    if d.trailer.get(b"ID").and_then(Object::as_array).map_or(0, Vec::len) != 2 {
        let id = Object::String(own, lopdf::StringFormat::Hexadecimal);
        d.trailer.set("ID", vec![id.clone(), id]);
    }
    Ok(())
}
