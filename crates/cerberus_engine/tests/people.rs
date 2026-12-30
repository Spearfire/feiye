mod common;
use atlas_engine::lopdf::{Document, Object};
use atlas_engine::{structure as st, text, SaveStyle, WorkingDoc};
use cerberus_engine::identity::{create, read_certificates, FileIdentity, NewIdentity, Signer};
use cerberus_engine::people::{lock, Locked};
use cerberus_engine::protect::{self, Changing, Permissions, Printing};
use cerberus_engine::trust::NoStore;
use cerberus_engine::{list, sign, Options, Status};
use common::{dump, fixture, open};

const LIMITED: Permissions = Permissions { print: Printing::None, change: Changing::Comment, copy: false, accessibility: true };

fn person(name: &str, bits: usize) -> FileIdentity {
    let new = NewIdentity { name: name.into(), organization: None, unit: None, email: None, country: None, bits, years: 5 };
    let p12 = create(&new, "sesame").unwrap();
    dump(&format!("{name}.p12"), &p12);
    FileIdentity::read(&p12, "sesame").unwrap()
}
fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}
fn unlock(bytes: &[u8], who: &FileIdentity) -> WorkingDoc {
    let key = Locked::read(bytes).unwrap().unwrap().unlock(who).unwrap();
    WorkingDoc::open(bytes.to_vec(), Some(&key)).unwrap()
}
fn title(w: &mut WorkingDoc) -> String {
    let d = w.doc().unwrap();
    st::text(d, st::dict(d, &d.trailer, "Info").unwrap(), "Title").unwrap()
}

#[test]
fn only_the_chosen_people_can_open_a_locked_document() {
    let (ada, bo, eve) = (person("Ada", 2048), person("Bo", 3072), person("Eve", 2048));
    for file in ["report.pdf", "form.pdf"] {
        let mut w = open(file);
        let before = Document::load_mem(&fixture(file)).unwrap().get_pages().len();
        lock(&mut w, &[ada.certificate().clone()], &[bo.certificate().clone()], LIMITED).unwrap();
        let r = protect::report(&w);
        assert_eq!((r.protected, r.pending, r.people, r.algorithm), (true, true, Some(2), Some("aes256")));
        let out = protect::seal(&mut w, SaveStyle::Incremental).unwrap();
        dump(&format!("locked-{file}"), &out);
        assert!(contains(&out, "/Adobe.PubSec") && !contains(&out, "/Standard") && !contains(&out, "Quarterly report"));

        let l = Locked::read(&out).unwrap().unwrap();
        assert_eq!(l.count(), 2);
        assert!(l.opens_for(ada.certificate()) && l.opens_for(bo.certificate()) && !l.opens_for(eve.certificate()));
        assert_eq!(l.unlock(&eve).unwrap_err().code(), "not_found");
        assert!(WorkingDoc::open(out.clone(), None).is_err() && WorkingDoc::open(out.clone(), Some("sesame")).is_err());

        let (mut a, b) = (unlock(&out, &ada), unlock(&out, &bo));
        assert_eq!(a.doc().unwrap().get_pages().len(), before);
        assert!(a.security().unwrap().owner && !b.security().unwrap().owner);
        assert_eq!((protect::report(&a).permissions, protect::report(&b).permissions), (Permissions::ALL, LIMITED));
    }
    assert!(Locked::read(&fixture("report.pdf")).unwrap().is_none());
}

#[test]
fn a_locked_document_stays_locked_when_it_is_changed_and_signed() {
    let (ada, bo) = (person("Ada", 2048), person("Bo", 2048));
    let mut w = open("report.pdf");
    lock(&mut w, &[ada.certificate().clone()], &[bo.certificate().clone()], LIMITED).unwrap();
    let first = protect::seal(&mut w, SaveStyle::Incremental).unwrap();

    let mut a = unlock(&first, &ada);
    a.edit("Title", |tx| {
        let id = tx.trailer.get(b"Info").and_then(Object::as_reference).unwrap();
        tx.dict_mut(id)?.set("Title", text::string("A new secret"));
        Ok(())
    })
    .unwrap();
    for style in [SaveStyle::Incremental, SaveStyle::Compact] {
        let out = protect::seal(&mut a, style).unwrap();
        assert_eq!(out.starts_with(&first), style == SaveStyle::Incremental);
        assert!(!contains(&out, "A new secret") && contains(&out, "/Adobe.PubSec") && !contains(&out, "/Standard"));
        assert_eq!(title(&mut unlock(&out, &bo)), "A new secret");
    }

    let signed = sign(&mut a, &ada, &Options::default()).unwrap();
    let key = Locked::read(&signed).unwrap().unwrap().unlock(&bo).unwrap();
    let found = list(&signed, Some(&key), &NoStore).unwrap();
    assert!(found.len() == 1 && found[0].covers_whole_file && found[0].status == Status::Unknown, "{found:?}");
    assert!(lock(&mut unlock(&signed, &ada), &[ada.certificate().clone()], &[], LIMITED).is_err());

    let mut a = unlock(&first, &ada);
    protect::remove(&mut a).unwrap();
    let open = protect::seal(&mut a, SaveStyle::Incremental).unwrap();
    assert_eq!(title(&mut WorkingDoc::open(open, None).unwrap()), "Quarterly report");
}

#[test]
fn certificates_arrive_as_files_and_signing_keys_are_turned_away() {
    use x509_cert::der::Encode;
    let ada = person("Ada", 2048);
    let der = ada.certificate().to_der().unwrap();
    let one = read_certificates(&der).unwrap().remove(0);
    assert!(one.receives && one.name == "Ada" && one.certificate().as_ref() == Some(ada.certificate()));
    let block = format!("-----BEGIN CERTIFICATE-----\r\n{}\r\n-----END CERTIFICATE-----\r\n", one.certificate);
    let both = read_certificates(format!("Bag Attributes\n{block}{block}").as_bytes()).unwrap();
    assert_eq!(both.iter().map(|i| &i.id).collect::<Vec<_>>(), [&one.id, &one.id]);
    assert!(read_certificates(b"hello").is_err() && read_certificates(&der[..200]).is_err());

    let curve = person("Curve", 256);
    let e = lock(&mut open("report.pdf"), &[curve.certificate().clone()], &[], LIMITED).unwrap_err();
    assert!(e.to_string().contains("signing only"), "{e}");
    assert!(lock(&mut open("report.pdf"), &[], &[], LIMITED).is_err());
}
