mod common;
use common::{dump, fixture, open};
use feiye_doc::lopdf::{Document, EncryptionState, EncryptionVersion, LoadOptions, Object, Permissions as Bits};
use feiye_doc::{structure as st, text, SaveStyle, WorkingDoc};
use feiye_security::protect::{self, Algorithm, Changing, Permissions, Printing, Request};

const LIMITED: Permissions =
    Permissions { print: Printing::Low, change: Changing::Fill, copy: false, accessibility: true };

fn request(open: &str, owner: &str, permissions: Permissions, algorithm: Algorithm) -> Request {
    let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
    Request { open_password: some(open), owner_password: some(owner), permissions, algorithm, encrypt_metadata: true }
}
fn title(w: &mut WorkingDoc) -> Option<String> {
    let d = w.doc().unwrap();
    st::text(d, st::dict(d, &d.trailer, "Info")?, "Title")
}
fn set_title(w: &mut WorkingDoc, t: &str) {
    w.edit("Title", |tx| {
        let id = tx.trailer.get(b"Info").and_then(Object::as_reference).unwrap();
        tx.dict_mut(id)?.set("Title", text::string(t));
        Ok(())
    })
    .unwrap();
}
fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn permission_bits_match_the_specification() {
    assert_eq!(Permissions::ALL.to_bits(), -4);
    let none = Permissions { print: Printing::None, change: Changing::None, copy: false, accessibility: false };
    assert_eq!(none.to_bits(), -3904);
    assert_eq!(LIMITED.to_bits(), -3904 + 4 + 256 + 512);
    for print in [Printing::None, Printing::Low, Printing::High] {
        for change in [Changing::None, Changing::Assemble, Changing::Fill, Changing::Comment, Changing::Any] {
            let p = Permissions { print, change, copy: false, accessibility: true };
            assert_eq!(Permissions::from_bits(p.to_bits(), 6), p);
        }
    }
}

#[test]
fn protects_with_both_algorithms_and_reports_it() {
    for (alg, name) in [(Algorithm::Aes256, "aes256"), (Algorithm::Aes128, "aes128")] {
        let mut w = open("report.pdf");
        protect::set(&mut w, request("öpen", "Owner 1", LIMITED, alg)).unwrap();
        assert!(w.is_dirty() && protect::report(&w).pending);
        let out = protect::seal(&mut w, SaveStyle::Incremental).unwrap();
        dump(&format!("{name}.pdf"), &out);
        assert!(!contains(&out, "Quarterly report"), "strings must be encrypted");
        assert_eq!(WorkingDoc::open(out.clone(), None).err().unwrap().code(), "password_required");
        assert_eq!(WorkingDoc::open(out.clone(), Some("x")).err().unwrap().code(), "bad_password");
        for (pw, owner) in [("öpen", false), ("Owner 1", true)] {
            let mut w = WorkingDoc::open(out.clone(), Some(pw)).unwrap();
            assert_eq!(w.security().unwrap().owner, owner);
            assert_eq!(title(&mut w).as_deref(), Some("Quarterly report"));
            let r = protect::report(&w);
            assert_eq!((r.algorithm, r.permissions, r.pending), (Some(name), LIMITED, false));
            assert!(r.has_open_password && r.has_owner_password);
        }
    }
}

#[test]
fn owner_only_protection_opens_for_anyone_without_owner_rights() {
    let mut w = open("form.pdf");
    protect::set(&mut w, request("", "boss", LIMITED, Algorithm::Aes256)).unwrap();
    let out = protect::seal(&mut w, SaveStyle::Compact).unwrap();
    dump("owner-only.pdf", &out);
    let w = WorkingDoc::open(out, None).unwrap();
    assert!(!w.security().unwrap().owner);
    let r = protect::report(&w);
    assert!(!r.has_open_password && r.has_owner_password);
}

#[test]
fn open_only_protection_gives_the_reader_all_rights_but_not_the_world() {
    let mut w = open("form.pdf");
    let r = protect::set(&mut w, request("in", "", LIMITED, Algorithm::Aes256));
    assert!(r.is_err(), "restrictions nobody could enforce");
    protect::set(&mut w, request("in", "", Permissions::ALL, Algorithm::Aes256)).unwrap();
    let out = protect::seal(&mut w, SaveStyle::Compact).unwrap();
    assert!(WorkingDoc::open(out.clone(), None).is_err());
    let w = WorkingDoc::open(out, Some("in")).unwrap();
    assert!(w.security().unwrap().owner);
    assert!(!protect::report(&w).has_owner_password);
}

/// Opening with just the open password and saving must not lock the owner out,
/// nor give the reader more rights.
#[test]
fn resaving_keeps_both_passwords_even_when_only_one_is_known() {
    let rc4 = |doc: &Document| {
        EncryptionState::try_from(EncryptionVersion::V2 {
            document: doc,
            owner_password: "own",
            user_password: "usr",
            key_length: 128,
            permissions: Bits::PRINTABLE,
        })
        .unwrap()
    };
    let mut old = Document::load_mem(&fixture("report.pdf")).unwrap();
    let state = rc4(&old);
    old.encrypt(&state).unwrap();
    let mut rc4_file = vec![];
    old.save_to(&mut rc4_file).unwrap();

    let mut files = vec![("rc4", rc4_file)];
    for (name, alg) in [("keep256", Algorithm::Aes256), ("keep128", Algorithm::Aes128)] {
        let mut w = open("report.pdf");
        protect::set(&mut w, request("usr", "own", LIMITED, alg)).unwrap();
        files.push((name, protect::seal(&mut w, SaveStyle::Compact).unwrap()));
    }
    for (name, file) in files {
        for style in [SaveStyle::Incremental, SaveStyle::Compact] {
            let mut w = WorkingDoc::open(file.clone(), Some("usr")).unwrap();
            let before = protect::report(&w);
            set_title(&mut w, "Changed title");
            let out = protect::seal(&mut w, style).unwrap();
            dump(&format!("{name}-{style:?}.pdf"), &out);
            assert!(!contains(&out, "Changed title"), "{name} leaked");
            assert_eq!(out.starts_with(&file), style == SaveStyle::Incremental, "{name}");
            for (pw, owner) in [("usr", false), ("own", true)] {
                let mut w = WorkingDoc::open(out.clone(), Some(pw)).unwrap();
                assert_eq!(w.security().unwrap().owner, owner, "{name} {pw}");
                assert_eq!(title(&mut w).as_deref(), Some("Changed title"));
                assert_eq!(protect::report(&w).permissions, before.permissions);
                assert_eq!(protect::report(&w).algorithm, before.algorithm);
            }
            let options = LoadOptions { password: Some("own".into()), ..Default::default() };
            assert!(Document::load_mem_with_options(&out, options).unwrap().xref_recovery.is_none());
        }
    }
}

#[test]
fn purged_content_does_not_survive_in_a_protected_save() {
    let mut w = open("report.pdf");
    protect::set(&mut w, request("usr", "own", LIMITED, Algorithm::Aes256)).unwrap();
    let file = protect::seal(&mut w, SaveStyle::Compact).unwrap();
    let mut w = WorkingDoc::open(file.clone(), Some("own")).unwrap();
    w.rewrite("Redact", true, |_| Ok(())).unwrap();
    assert!(!protect::seal(&mut w, SaveStyle::Incremental).unwrap().starts_with(&file));
}

#[test]
fn removing_protection_is_explicit() {
    let mut w = open("report.pdf");
    protect::set(&mut w, request("usr", "own", LIMITED, Algorithm::Aes256)).unwrap();
    let file = protect::seal(&mut w, SaveStyle::Compact).unwrap();
    let mut w = WorkingDoc::open(file, Some("own")).unwrap();
    protect::remove(&mut w).unwrap();
    assert!(w.is_dirty() && !protect::report(&w).protected && protect::report(&w).pending);
    let out = protect::seal(&mut w, SaveStyle::Incremental).unwrap();
    assert!(WorkingDoc::open(out, None).unwrap().security().is_none());
    w.mark_saved();
    assert!(w.security().is_none() && !protect::report(&w).pending);
}

#[test]
fn weak_or_ambiguous_passwords_are_refused() {
    let mut w = open("report.pdf");
    for (o, p, alg) in [
        ("", "", Algorithm::Aes256),
        ("same", "same", Algorithm::Aes256),
        ("日本", "x", Algorithm::Aes128),
        ("a", "0123456789012345678901234567890123456789", Algorithm::Aes128),
    ] {
        assert!(protect::set(&mut w, request(o, p, Permissions::ALL, alg)).is_err(), "{o} {p}");
    }
    assert!(w.security().is_none() && !w.is_dirty());
}
