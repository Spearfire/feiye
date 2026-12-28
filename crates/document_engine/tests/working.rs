use document_engine::lopdf::{dictionary, Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream};
use document_engine::{structure as st, SaveStyle, WorkingDoc};

fn sample(pages: usize, modern: bool) -> Vec<u8> {
    let mut d = Document::new();
    let pages_id = d.new_object_id();
    let kids: Vec<Object> = (0..pages)
        .map(|i| {
            let c = d.add_object(Stream::new(dictionary! {}, format!("% page {i}\n").into_bytes()));
            d.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => c }).into()
        })
        .collect();
    d.objects.insert(
        pages_id,
        dictionary! { "Type" => "Pages", "Count" => pages as i64, "Kids" => kids,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()] }
        .into(),
    );
    let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    d.trailer.set("Root", cat);
    d.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"), Object::string_literal("0123456789abcdef")]);
    let mut out = vec![];
    if modern {
        d.save_modern(&mut out).unwrap();
    } else {
        d.reference_table.cross_reference_type = document_engine::lopdf::xref::XrefType::CrossReferenceTable;
        d.save_to(&mut out).unwrap();
    }
    out
}

fn rotation(bytes: &[u8]) -> i32 {
    let d = Document::load_mem(bytes).unwrap();
    assert!(d.xref_recovery.is_none(), "appended xref must be valid without repair");
    st::geometry(&d, st::page(&d, 1).unwrap()).rotate
}

#[test]
fn history_goes_to_any_step_and_back() {
    let mut w = WorkingDoc::open(sample(1, false), None).unwrap();
    let states: Vec<_> = (0..4)
        .map(|i| {
            if i > 0 {
                w.edit(&format!("Step {i}"), |tx: &mut document_engine::Tx| {
                    let id = st::page(tx, 0)?;
                    tx.dict_mut(id)?.set("Rotate", 90 * i);
                    Ok(())
                })
                .unwrap();
            }
            w.bytes()
        })
        .collect();
    for to in [1, 3, 0, 2, 2, 99, 0] {
        w.go_to(to).unwrap();
        let at = to.min(3);
        assert_eq!(w.history(), (vec!["Step 1", "Step 2", "Step 3"], at));
        assert!(w.bytes() == states[at] && w.is_dirty() == (at > 0));
    }
}

#[test]
fn edits_append_and_undo_restores_exact_bytes() {
    for modern in [false, true] {
        let base = sample(3, modern);
        let mut w = WorkingDoc::open(base.clone(), None).unwrap();
        assert!(!w.is_dirty());
        for angle in [90, 180] {
            w.edit("Rotate", |tx| {
                let p = st::page(tx, 1)?;
                tx.dict_mut(p)?.set("Rotate", angle as i64);
                tx.add(dictionary! { "Extra" => angle as i64 });
                Ok(())
            })
            .unwrap();
        }
        assert!(w.bytes().starts_with(&base));
        assert_eq!(rotation(&w.bytes()), 180);
        let two = w.bytes();
        w.undo().unwrap();
        assert_eq!(rotation(&w.bytes()), 90);
        assert_eq!(w.undo().unwrap().as_deref(), Some("Rotate"));
        assert_eq!(*w.bytes(), base);
        let d = w.doc().unwrap();
        assert_eq!(st::geometry(d, st::page(d, 1).unwrap()).rotate, 0);
        w.redo().unwrap();
        w.redo().unwrap();
        assert_eq!(w.bytes(), two);
    }
}

#[test]
fn failed_edit_rolls_back() {
    let base = sample(2, true);
    let mut w = WorkingDoc::open(base.clone(), None).unwrap();
    let r: core_engine::Result<()> = w.edit("x", |tx| {
        let p = st::page(tx, 0)?;
        tx.remove(p);
        tx.add(Object::Null);
        Err(core_engine::Error::Invalid("no".into()))
    });
    assert!(r.is_err() && !w.is_dirty() && w.undo_label().is_none());
    assert_eq!(st::pages(w.doc().unwrap()).len(), 2);
}

#[test]
fn deleted_objects_are_gone_after_reload() {
    let mut w = WorkingDoc::open(sample(2, false), None).unwrap();
    let id = w.edit("add", |tx| Ok(tx.add(dictionary! { "Secret" => 1 }))).unwrap();
    w.edit("del", |tx| {
        tx.remove(id);
        Ok(())
    })
    .unwrap();
    assert!(!Document::load_mem(&w.bytes()).unwrap().objects.contains_key(&id));
}

#[test]
fn purge_never_writes_old_revisions() {
    let mut w = WorkingDoc::open(sample(2, false), None).unwrap();
    w.edit("add", |tx| {
        let id = tx.add(Object::string_literal("TOPSECRET"));
        tx.catalog_mut()?.set("Feiye", id);
        Ok(())
    })
    .unwrap();
    w.rewrite("Redact", true, |d| {
        d.catalog_mut().map_err(core_engine::Error::pdf)?.remove(b"Feiye");
        Ok(())
    })
    .unwrap();
    w.edit("later", |tx| {
        tx.catalog_mut()?.set("Lang", Object::string_literal("en"));
        Ok(())
    })
    .unwrap();
    let out = w.export(SaveStyle::Incremental).unwrap();
    assert!(!out.windows(9).any(|x| x == b"TOPSECRET"));
}

#[test]
fn encrypted_files_report_password_state_and_rights() {
    let mut d = Document::load_mem(&sample(2, false)).unwrap();
    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &d,
        owner_password: "own",
        user_password: "usr",
        key_length: 128,
        permissions: Permissions::PRINTABLE,
    })
    .unwrap();
    d.encrypt(&state).unwrap();
    let mut enc = vec![];
    d.save_to(&mut enc).unwrap();

    let code = |p| WorkingDoc::open(enc.clone(), p).err().map(|e| e.code());
    assert_eq!(code(None), Some("password_required"));
    assert_eq!(code(Some("nope")), Some("bad_password"));
    for (pw, owner) in [("usr", false), ("own", true)] {
        let mut w = WorkingDoc::open(enc.clone(), Some(pw)).unwrap();
        assert_eq!(w.security().unwrap().owner, owner, "{pw}");
        assert_eq!(st::pages(w.doc().unwrap()).len(), 2);
        assert!(!w.bytes().windows(8).any(|b| b == b"/Encrypt"));
    }
}

#[test]
fn signatures_are_noticed_wherever_they_are_stored() {
    let sig = || dictionary! { "Type" => "Sig", "ByteRange" => vec![0.into(), 1.into()], "Contents" => Object::string_literal("x") };
    for inline in [false, true] {
        let mut w = WorkingDoc::open(sample(1, false), None).unwrap();
        assert!(!st::is_signed(w.doc().unwrap()));
        let mut d = Document::load_mem(&sample(1, false)).unwrap();
        let v: Object = if inline { sig().into() } else { d.add_object(sig()).into() };
        d.add_object(dictionary! { "FT" => "Sig", "V" => v });
        assert!(st::is_signed(&d), "inline: {inline}");
    }
}

#[test]
fn a_tree_that_leads_back_to_itself_ends() {
    let mut d = Document::new();
    let kid = d.new_object_id();
    let names = vec![Object::string_literal("a"), 1.into()];
    d.objects.insert(kid, dictionary! { "Names" => names, "Kids" => vec![kid.into(), kid.into()] }.into());
    let root = dictionary! { "Kids" => vec![kid.into(), kid.into()] };
    let mut found = 0;
    st::walk_tree(&d, &root, "Names", &mut |_, _| found += 1);
    assert_eq!(found, 1);
}