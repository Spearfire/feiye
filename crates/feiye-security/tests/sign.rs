mod common;
use common::{dump, fixture, open};
use feiye_core::Rect;
use feiye_doc::lopdf::{dictionary, Object};
use feiye_doc::{structure as st, text, SaveStyle, WorkingDoc};
use feiye_security::identity::{create, FileIdentity, NewIdentity};
use feiye_security::protect::{self, Algorithm, Permissions, Request};
use feiye_security::trust::{NoStore, Trust, TrustStore};
use feiye_security::{clear, list, sign, Format, Options, Signature, Status, TimeSource};
use std::path::Path;

/// Trusts whatever the test root issued.
struct TestRoot;
impl TrustStore for TestRoot {
    fn evaluate(&self, c: &x509_cert::Certificate, _: &[x509_cert::Certificate], _: i64) -> Option<Trust> {
        c.tbs_certificate().issuer().to_string().contains("Song Test Root").then_some(Trust::Trusted)
    }
}

fn id(name: &str, password: &str) -> FileIdentity {
    FileIdentity::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name), password).unwrap()
}
fn rsa() -> FileIdentity {
    id("rsa-modern.p12", "tëst1")
}
fn ec() -> FileIdentity {
    id("ec.p12", "test1")
}
fn visible() -> Options {
    Options {
        rect: Some(Rect::new(300.0, 40.0, 540.0, 110.0)),
        reason: Some("I approve – 承認".into()),
        location: Some("Oslo".into()),
        ..Default::default()
    }
}
fn check(bytes: &[u8]) -> Vec<Signature> {
    list(bytes, None, &TestRoot).unwrap()
}
fn reopen(bytes: &[u8]) -> WorkingDoc {
    WorkingDoc::open(bytes.to_vec(), None).unwrap()
}
fn fill(w: &mut WorkingDoc, field: &str, value: &str) {
    w.edit("Fill", |tx| {
        let id = *tx
            .objects
            .iter()
            .find(|(_, o)| o.as_dict().is_ok_and(|d| st::text(tx, d, "T").as_deref() == Some(field)))
            .unwrap()
            .0;
        tx.dict_mut(id)?.set("V", text::string(value));
        Ok(())
    })
    .unwrap();
}
fn comment(w: &mut WorkingDoc) {
    w.edit("Comment", |tx| {
        let p = st::page(tx, 0)?;
        let a = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![1.into(), 1.into(), 20.into(), 20.into()] });
        let mut list = st::array(tx, tx.get_dictionary(p).unwrap(), "Annots").cloned().unwrap_or_default();
        list.push(a.into());
        tx.dict_mut(p)?.set("Annots", list);
        Ok(())
    })
    .unwrap();
}

#[test]
fn signs_with_every_key_type_and_format() {
    for (name, who, format) in [
        ("rsa", rsa(), Format::Cades),
        ("ec", ec(), Format::Cades),
        ("p384", id("p384-nopass.p12", ""), Format::Cades),
        ("pkcs7", rsa(), Format::Pkcs7),
    ] {
        let out = sign(&mut open("report.pdf"), &who, &Options { format, ..visible() }).unwrap();
        dump(&format!("signed-{name}.pdf"), &out);
        assert!(out.starts_with(&fixture("report.pdf")), "the original must stay untouched");
        let s = check(&out);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].status, s[0].trust, s[0].covers_whole_file), (Status::Valid, Trust::Trusted, true), "{}", s[0].message);
        assert_eq!((s[0].field.as_str(), s[0].page, s[0].time_source), ("Signature1", Some(0), TimeSource::Claimed));
        assert_eq!((s[0].reason.as_str(), s[0].location.as_str()), ("I approve – 承認", "Oslo"));
        assert_eq!(s[0].issuer, "Song Test Root");
        assert!(s[0].email.ends_with("@example.com") && s[0].changes.is_empty());
        // Without a trusted root the bytes are intact but the person is unconfirmed.
        let s = &list(&out, None, &NoStore).unwrap()[0];
        assert_eq!((s.status, s.trust), (Status::Unknown, Trust::Untrusted));
        assert_eq!(s.chain.len(), 2);
    }
}

#[test]
fn self_signed_is_never_called_valid() {
    let new = NewIdentity { name: "Me".into(), organization: None, unit: None, email: None, country: None, bits: 256, years: 1 };
    let me = FileIdentity::read(&create(&new, "password").unwrap(), "password").unwrap();
    let out = sign(&mut open("report.pdf"), &me, &Options::default()).unwrap();
    let s = &list(&out, None, &NoStore).unwrap()[0];
    assert_eq!((s.status, s.trust, s.page), (Status::Unknown, Trust::SelfSigned, None));
}

#[test]
fn a_second_signature_keeps_the_first_valid() {
    let first = sign(&mut open("rotated.pdf"), &rsa(), &Options { page: 1, ..visible() }).unwrap();
    let second = sign(&mut reopen(&first), &ec(), &Options { page: 2, ..visible() }).unwrap();
    dump("signed-twice.pdf", &second);
    assert!(second.starts_with(&first));
    let s = check(&second);
    assert_eq!(s.iter().map(|s| (s.status, s.covers_whole_file)).collect::<Vec<_>>(), [(Status::Valid, false), (Status::Valid, true)]);
    assert_eq!(s[0].changes, ["A signature was added: Signature2."]);
}

/// Flip single bytes all over the signed file: nothing may survive as valid.
#[test]
fn any_changed_byte_is_detected() {
    let out = sign(&mut open("form.pdf"), &ec(), &visible()).unwrap();
    let hole = out.windows(12).rposition(|w| w == b"/Contents<30").unwrap() + 9;
    let hole_end = hole + out[hole..].iter().position(|b| *b == b'>').unwrap() + 1;
    let step = (out.len() / 150).max(1);
    // Unsigned parts of the message (issuer certificates, version numbers) may differ harmlessly,
    // so inside the hole only its last part is tested: the signature value.
    let value_end = hole_end - out[hole..hole_end - 1].iter().rev().take_while(|b| **b == b'0').count() - 4;
    let outside = (0..out.len()).step_by(step).filter(|at| !(hole..hole_end).contains(at));
    for at in outside.chain(hole - 40..hole).chain(hole_end..hole_end + 40).chain(value_end - 100..value_end) {
        let mut bad = out.clone();
        bad[at] ^= 1;
        // The file may stop parsing altogether, which is fine too.
        for s in list(&bad, None, &TestRoot).unwrap_or_default() {
            assert_ne!(s.status, Status::Valid, "byte {at} of {}", out.len());
        }
    }
}

#[test]
fn forged_structures_fail_closed() {
    let out = sign(&mut open("report.pdf"), &rsa(), &visible()).unwrap();
    let swap = |from: &[u8], to: &[u8]| {
        assert_eq!(from.len(), to.len());
        let at = out.windows(from.len()).rposition(|w| w == from).unwrap();
        let mut v = out.clone();
        v[at..at + from.len()].copy_from_slice(to);
        v
    };
    for (what, bad) in [
        ("no byte range", swap(b"/ByteRange", b"/ByteRangX")),
        ("null contents", swap(b"/Contents<3", b"/ContentX<3")),
        ("no subfilter", swap(b"/SubFilter", b"/SubFiltex")),
        ("range start", swap(b"/ByteRange[0 ", b"/ByteRange[1 ")),
    ] {
        let s = list(&bad, None, &TestRoot).unwrap();
        assert_eq!((s.len(), s[0].status), (1, Status::Invalid), "{what}");
    }

    // Replacing the signature object in an update must not inherit the old one's validity.
    let mut w = reopen(&out);
    w.edit("forge", |tx| {
        let id = *tx.objects.iter().find(|(_, o)| o.as_dict().is_ok_and(|d| d.has(b"ByteRange"))).unwrap().0;
        tx.dict_mut(id)?.set("Reason", text::string("Something else"));
        Ok(())
    })
    .unwrap();
    assert_eq!(check(&w.bytes())[0].status, Status::Invalid);

    // Cut the hole wider so unsigned bytes hide inside it.
    let mut w = reopen(&out);
    w.edit("forge", |tx| {
        let id = *tx.objects.iter().find(|(_, o)| o.as_dict().is_ok_and(|d| d.has(b"ByteRange"))).unwrap().0;
        if let Object::Array(r) = tx.dict_mut(id)?.get_mut(b"ByteRange").unwrap() {
            let n = r[2].as_i64().unwrap();
            r[2] = (n + 5).into();
            r[3] = (r[3].as_i64().unwrap() - 5).into();
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(check(&w.bytes())[0].status, Status::Invalid);
}

#[test]
fn later_edits_are_judged_by_what_the_signature_allows() {
    let status = |certify: Option<u8>, lock: bool, change: &dyn Fn(&mut WorkingDoc)| {
        let out = sign(&mut open("form.pdf"), &rsa(), &Options { certify, lock, ..visible() }).unwrap();
        let mut w = reopen(&out);
        change(&mut w);
        let after = protect::seal(&mut w, SaveStyle::Incremental).unwrap();
        dump("changed.pdf", &after);
        assert!(after.starts_with(&out));
        let s = check(&after).remove(0);
        assert_eq!(s.certified, certify);
        assert_eq!(s.changes.len(), 1, "{:?}", s.changes);
        s.status
    };
    let fill: &dyn Fn(&mut WorkingDoc) = &|w| fill(w, "name", "Mallory");
    let content: &dyn Fn(&mut WorkingDoc) = &|w| {
        w.edit("x", |tx| {
            let p = st::page(tx, 0)?;
            tx.dict_mut(p)?.set("Rotate", 180);
            Ok(())
        })
        .unwrap()
    };
    use Status::*;
    for (certify, lock, change, expected) in [
        (None, false, fill, Valid),
        (Some(1), false, fill, Invalid),
        (Some(2), false, fill, Valid),
        (Some(3), false, fill, Valid),
        (None, true, fill, Invalid),
        (None, false, &comment as &dyn Fn(&mut WorkingDoc), Unknown),
        (Some(1), false, &comment, Invalid),
        (Some(2), false, &comment, Invalid),
        (Some(3), false, &comment, Valid),
        (None, false, content, Invalid),
        (Some(3), false, content, Invalid),
    ] {
        assert_eq!(status(certify, lock, change), expected, "certify {certify:?} lock {lock}");
    }
}

#[test]
fn certification_rules() {
    let p1 = sign(&mut open("report.pdf"), &rsa(), &Options { certify: Some(1), ..visible() }).unwrap();
    dump("certified.pdf", &p1);
    assert_eq!(check(&p1)[0].certified, Some(1));
    assert!(sign(&mut reopen(&p1), &ec(), &visible()).is_err(), "no changes allowed");
    let plain = sign(&mut open("report.pdf"), &rsa(), &visible()).unwrap();
    assert!(sign(&mut reopen(&plain), &ec(), &Options { certify: Some(2), ..visible() }).is_err(), "only the first may certify");
}

#[test]
fn protected_files_are_signed_without_losing_protection() {
    for algorithm in [Algorithm::Aes256, Algorithm::Aes128] {
        let mut w = open("form.pdf");
        let request = Request {
            open_password: Some("in".into()),
            owner_password: Some("own".into()),
            permissions: Permissions::ALL,
            algorithm,
            encrypt_metadata: true,
        };
        protect::set(&mut w, request).unwrap();
        let out = sign(&mut w, &rsa(), &visible()).unwrap();
        dump(&format!("signed-{algorithm:?}.pdf"), &out);
        assert!(!out.windows(4).any(|x| x == b"Oslo"));
        let s = |bytes: &[u8]| list(bytes, Some("in"), &TestRoot).unwrap();
        assert_eq!((s(&out).len(), s(&out)[0].status, s(&out)[0].location.as_str()), (1, Status::Valid, "Oslo"));

        // Saving and signing again, with only the open password, keeps everything valid.
        let mut w = WorkingDoc::open(out.clone(), Some("in")).unwrap();
        fill(&mut w, "name", "Later");
        let saved = protect::seal(&mut w, SaveStyle::Compact).unwrap();
        assert_ne!(s(&saved).first().map(|s| s.status), Some(Status::Valid), "a full rewrite cannot keep a signature");
        let twice = sign(&mut w, &ec(), &visible()).unwrap();
        assert!(twice.starts_with(&out));
        assert_eq!(s(&twice).iter().map(|s| s.status).collect::<Vec<_>>(), [Status::Valid, Status::Valid]);
        assert!(protect::remove(&mut w).is_err(), "would break the signature");
    }
}

#[test]
fn existing_fields_can_be_signed_cleared_and_signed_again() {
    let mut w = open("report.pdf");
    let field = |w: &mut WorkingDoc| {
        w.edit("Field", |tx| {
            let page = st::page(tx, 0)?;
            let f = tx.add(dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => text::string("Approver"), "P" => page,
                "Rect" => vec![50.into(), 30.into(), 250.into(), 90.into()] });
            tx.dict_mut(page)?.set("Annots", vec![Object::Reference(f)]);
            let form = tx.add(dictionary! { "Fields" => vec![Object::Reference(f)] });
            tx.catalog_mut()?.set("AcroForm", form);
            Ok(())
        })
        .unwrap()
    };
    field(&mut w);
    let o = Options { field: Some("Approver".into()), ..Default::default() };
    let out = sign(&mut w, &rsa(), &o).unwrap();
    assert_eq!((check(&out)[0].field.as_str(), check(&out)[0].status), ("Approver", Status::Valid));
    let mut w = reopen(&out);
    assert!(sign(&mut w, &rsa(), &o).is_err(), "already signed");
    w.edit("Clear", |tx| clear(tx, "Approver")).unwrap();
    assert!(check(&w.bytes()).is_empty());
    assert_eq!(check(&sign(&mut w, &ec(), &o).unwrap())[0].status, Status::Valid);
}

#[test]
fn unreachable_timestamp_server_stops_the_signature() {
    let o = Options { timestamp_url: Some("http://127.0.0.1:9/tsa".into()), ..visible() };
    let e = sign(&mut open("report.pdf"), &rsa(), &o).unwrap_err();
    assert!(e.to_string().contains("Nothing was signed"), "{e}");
    let o = Options { timestamp_url: Some("file:///etc/passwd".into()), ..visible() };
    assert_eq!(sign(&mut open("report.pdf"), &rsa(), &o).unwrap_err().code(), "invalid");
}

/// Set `FEIYE_TSA` to a real RFC 3161 server to regenerate `tests/data/timestamped.pdf`.
#[test]
fn timestamps_are_verified() {
    if let Ok(url) = std::env::var("FEIYE_TSA") {
        let o = Options { timestamp_url: Some(url), ..visible() };
        dump("timestamped.pdf", &sign(&mut open("report.pdf"), &rsa(), &o).unwrap());
    }
    let file = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/timestamped.pdf")).unwrap();
    let s = &check(&file)[0];
    assert_eq!((s.status, s.time_source), (Status::Valid, TimeSource::Timestamp), "{}", s.message);
    let s = &list(&file, None, &NoStore).unwrap()[0];
    assert!(s.message.contains("timestamp authority is not known"), "{}", s.message);
}
