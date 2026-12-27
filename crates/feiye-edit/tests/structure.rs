mod common;
use common::*;
use lopdf::{dictionary, Object};
use feiye_core::Rect;
use feiye_doc::{structure as st, SaveStyle, WorkingDoc};
use feiye_edit::{attach, info, layers, links, new_doc, outline, outline::Item, Source, Target};

fn blocked(t: &Target) -> bool {
    matches!(t, Target::Blocked { .. })
}
fn text_object(s: &str) -> Object {
    Object::string_literal(s)
}

#[test]
fn outline_round_trips_and_keeps_what_it_cannot_show() {
    let mut w = fixture("report.pdf");
    // A bookmark into another file: neither page nor url.
    let first = read(&mut w, outline::get)[0].id.clone().unwrap();
    let id: u32 = first.split(' ').next().unwrap().parse().unwrap();
    edit(&mut w, |tx| {
        let d = tx.dict_mut((id, 0))?;
        d.remove(b"Dest");
        d.set("A", dictionary! { "S" => "GoToR", "F" => text_object("other.pdf"), "D" => vec![3.into(), "Fit".into()] });
        Ok(())
    });
    let mut items = read(&mut w, outline::get);
    items[0].title = "Renamed – ü".into();
    items.push(Item {
        title: "Added".into(), page: Some(4), y: Some(500.0), bold: true, open: true,
        color: Some(feiye_core::Color::parse("#cc0000").unwrap()),
        children: vec![Item { title: "Web".into(), url: Some("https://example.com/ä b".into()), italic: true, ..Default::default() }],
        ..Default::default()
    });
    edit(&mut w, |tx| outline::set(tx, &items));
    let now = read(&mut w, outline::get);
    assert_eq!(now[0].title, "Renamed – ü");
    read(&mut w, |d| {
        let a = st::dict(d, d.get_dictionary((id, 0)).unwrap(), "A").unwrap();
        assert_eq!(st::name(d, a, "S").as_deref(), Some("GoToR"));
    });
    let added = now.last().unwrap();
    assert_eq!((added.page, added.y, added.bold, added.open), (Some(4), Some(500.0), true, true));
    assert_eq!(added.children[0].url.as_deref(), Some("https://example.com/%C3%A4%20b"));
    // Writing back what was read changes nothing.
    let len = w.bytes().len();
    edit(&mut w, |tx| outline::set(tx, &now));
    assert_eq!(w.bytes().len(), len);
    edit(&mut w, |tx| outline::set(tx, &[]));
    assert!(read(&mut w, outline::get).is_empty());
}

#[test]
fn a_looping_outline_ends() {
    let mut w = fixture("report.pdf");
    let id: u32 = read(&mut w, outline::get)[0].id.clone().unwrap().split(' ').next().unwrap().parse().unwrap();
    edit(&mut w, |tx| {
        tx.dict_mut((id, 0))?.set("Next", (id, 0));
        tx.dict_mut((id, 0))?.set("First", (id, 0));
        Ok(())
    });
    assert_eq!(read(&mut w, outline::get).len(), 1);
}

#[test]
fn links_report_dangerous_targets_as_blocked() {
    let mut w = new_doc::blank(300.0, 300.0, 3).unwrap();
    let act = |s: &str, k: &str, v: Object| {
        let mut d = dictionary! { "S" => s };
        d.set(k, v);
        d
    };
    edit(&mut w, |tx| {
        let ids = st::pages(tx);
        let actions = vec![
            act("Launch", "F", text_object("calc.exe")),
            act("JavaScript", "JS", text_object("app.alert(1)")),
            act("GoToR", "F", text_object("\\\\evil\\share\\x.pdf")),
            act("GoToR", "F", text_object("file://evil/x.pdf")),
            act("URI", "URI", text_object("java\nscript:alert(1)")),
            act("URI", "URI", text_object("//evil/share")),
            act("SubmitForm", "F", text_object("http://x")),
            act("GoToR", "F", text_object("../run.cmd")),
            act("URI", "URI", text_object("HTTPS://example.com/a")),
            act("GoToR", "F", text_object("other/file.pdf")),
            act("Named", "N", "NextPage".into()),
            act("GoTo", "D", text_object("chapter")),
        ];
        let list: Vec<Object> = actions
            .into_iter()
            .map(|a| dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()], "A" => a }.into())
            .collect();
        tx.dict_mut(ids[0])?.set("Annots", list);
        let names = dictionary! { "Names" => vec![text_object("chapter"), dictionary! { "D" => vec![ids[2].into(), "FitH".into(), 120.into()] }.into()] };
        tx.catalog_mut()?.set("Names", dictionary! { "Dests" => names });
        Ok(())
    });
    let l = read(&mut w, |d| links::list(d, 0).unwrap());
    assert!(l[..8].iter().all(|l| blocked(&l.target)), "{l:#?}");
    assert_eq!(l[8].target, Target::Url { url: "HTTPS://example.com/a".into() });
    assert_eq!(l[9].target, Target::File { file: "other/file.pdf".into() });
    assert_eq!(l[10].target, Target::Action { action: "NextPage".into() });
    assert_eq!(l[11].target, Target::Page { page: 2, y: Some(120.0) });

    // Named destinations are spelled out when pages leave the document.
    let mut part = read(&mut w, |d| new_doc::extract(&Source::new(d), &[0, 2]).unwrap());
    let moved = read(&mut part, |d| links::list(d, 0).unwrap());
    assert!(moved.iter().any(|l| l.target == Target::Page { page: 1, y: Some(120.0) }), "{moved:?}");

    // Inline links can be changed and removed too.
    edit(&mut w, |tx| links::update(tx, &l[0].id, Some(Rect::new(1.0, 1.0, 50.0, 50.0)), Some(&Target::Page { page: 1, y: None })));
    let now = read(&mut w, |d| links::list(d, 0).unwrap());
    assert_eq!((now[0].rect.x1, &now[0].target), (50.0, &Target::Page { page: 1, y: None }));
    let ids: Vec<String> = now.iter().map(|l| l.id.clone()).collect();
    edit(&mut w, |tx| links::delete(tx, &ids));
    assert!(read(&mut w, |d| links::list(d, 0).unwrap()).is_empty());
    for bad in [Target::Url { url: "javascript:x".into() }, Target::File { file: "\\\\s\\x.pdf".into() }, Target::Page { page: 9, y: None }] {
        assert!(w.edit("x", |tx| links::add(tx, 0, Rect::new(0.0, 0.0, 9.0, 9.0), &bad)).is_err());
    }
}

#[test]
fn attachments_from_both_places() {
    let mut w = fixture("report.pdf");
    let id = edit(&mut w, |tx| attach::add(tx, "..\\..\\bad:name.txt", Some("Notes"), b"hello".to_vec(), Some(0)));
    edit(&mut w, |tx| attach::add(tx, "Ünï.bin", None, vec![0; 5000], None));
    edit(&mut w, |tx| {
        let page = st::page(tx, 0)?;
        let f = tx.add(lopdf::Stream::new(dictionary! {}, b"clip".to_vec()));
        let a = tx.add(dictionary! { "Type" => "Annot", "Subtype" => "FileAttachment", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()],
            "FS" => dictionary! { "Type" => "Filespec", "F" => text_object("clip.txt"), "EF" => dictionary! { "F" => f } } });
        tx.dict_mut(page)?.set("Annots", vec![a.into()]);
        Ok(())
    });
    let l = read(&mut w, attach::list);
    let names: Vec<_> = l.iter().map(|a| (a.name.as_str(), a.size)).collect();
    assert_eq!(names, [("bad_name.txt", 5), ("Ünï.bin", 5000), ("clip.txt", 4)]);
    assert_eq!((l[0].description.as_str(), l[0].modified.as_str()), ("Notes", "1970-01-01T00:00:00Z"));
    assert_eq!(read(&mut w, |d| attach::data(d, &id).unwrap()), b"hello");
    keep(&w, "attach");
    let mut both = read(&mut w, |d| {
        let part = |n: &str| new_doc::Part { source: Source::new(d), name: n.into(), pages: vec![1] };
        new_doc::merge(&[part("a"), part("b")], false).unwrap()
    });
    assert_eq!(read(&mut both, attach::list).len(), 4);
    for a in l {
        edit(&mut w, |tx| attach::delete(tx, &a.id));
    }
    assert!(read(&mut w, attach::list).is_empty());
}

#[test]
fn layers_toggle_respecting_locks_and_radio_groups() {
    let mut w = new_doc::blank(100.0, 100.0, 1).unwrap();
    edit(&mut w, |tx| {
        let g: Vec<_> = ["Red", "Blue", "Fixed"].iter().map(|n| tx.add(dictionary! { "Type" => "OCG", "Name" => text_object(n) })).collect();
        let r = |i: usize| Object::from(g[i]);
        let page = st::page(tx, 0)?;
        let c = tx.add(lopdf::Stream::new(dictionary! {}, b"/OC /A BDC 1 0 0 rg 0 0 100 100 re f EMC /OC /B BDC 0 0 1 rg 0 0 100 100 re f EMC".to_vec()));
        let d = tx.dict_mut(page)?;
        d.set("Contents", c);
        d.set("Resources", dictionary! { "Properties" => dictionary! { "A" => g[0], "B" => g[1] } });
        tx.catalog_mut()?.set("OCProperties", dictionary! {
            "OCGs" => vec![r(0), r(1), r(2)],
            "D" => dictionary! { "OFF" => vec![r(1)], "Locked" => vec![r(2)], "RBGroups" => vec![vec![r(0), r(1)].into()],
                "Order" => vec![vec![text_object("Colours"), r(0), r(1)].into(), r(2)] },
        });
        Ok(())
    });
    let state = |w: &mut WorkingDoc| read(w, layers::list).iter().map(|l| (l.name.clone(), l.visible, l.locked, l.group.is_some())).collect::<Vec<_>>();
    assert_eq!(state(&mut w), [("Red".into(), true, false, true), ("Blue".into(), false, false, true), ("Fixed".into(), true, true, false)]);
    assert_eq!(color_at(&render(&w, 0), 50, 50), [255, 0, 0]);
    let ids: Vec<String> = read(&mut w, layers::list).into_iter().map(|l| l.id).collect();
    edit(&mut w, |tx| layers::set(tx, &ids[1], true));
    assert!(!state(&mut w)[0].1 && state(&mut w)[1].1);
    assert_eq!(color_at(&render(&w, 0), 50, 50), [0, 0, 255]);
    assert!(w.edit("x", |tx| layers::set(tx, &ids[2], false)).is_err());
    // Hidden layers stay hidden in extracted pages.
    let mut part = read(&mut w, |d| new_doc::extract(&Source::new(d), &[0]).unwrap());
    assert_eq!(color_at(&render(&part, 0), 50, 50), [0, 0, 255]);
    assert_eq!(read(&mut part, layers::list).len(), 2);
}

#[test]
fn info_and_xmp_agree_and_other_metadata_survives() {
    let mut w = fixture("report.pdf");
    edit(&mut w, |tx| {
        let xmp = br#"<?xpacket begin=""?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="r"><rdf:Description rdf:about="" pdfaid:part="2" pdfaid:conformance="B" pdf:Keywords="old"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">Old</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#;
        let id = tx.add(lopdf::Stream::new(dictionary! { "Type" => "Metadata" }, xmp.to_vec()));
        tx.catalog_mut()?.set("Metadata", id);
        Ok(())
    });
    let change = info::Change { title: Some("A <b> & ü".into()), subject: Some(String::new()), open_page: Some(2), mode: Some("useoutlines".into()), ..Default::default() };
    edit(&mut w, |tx| info::set(tx, &change));
    let bytes = w.bytes();
    let i = read(&mut w, |d| info::get(d, &bytes));
    assert_eq!((i.title.as_str(), i.author.as_str(), i.subject.as_str()), ("A <b> & ü", "Feiye", ""));
    assert_eq!((i.conformance.as_deref(), i.open_page, i.mode.as_deref()), (Some("PDF/A-2b"), Some(2), Some("UseOutlines")));
    assert!(i.fonts.iter().any(|f| f.name == "Times-Roman" && !f.embedded) && !i.has_javascript && !i.signed && !i.linearized);
    assert_eq!((i.page_sizes.len(), i.page_sizes[0].count), (1, 6));
    read(&mut w, |d| {
        let x = st::get(d, d.catalog().unwrap(), "Metadata").unwrap().as_stream().unwrap();
        let x = String::from_utf8(x.get_plain_content().unwrap()).unwrap();
        assert!(x.contains("A &lt;b&gt; &amp; ü") && !x.contains("Old") && !x.contains("\"old\"") && x.matches("<dc:title>").count() == 1, "{x}");
    });
    assert!(w.edit("x", |tx| info::set(tx, &info::Change { layout: Some("Sideways".into()), ..Default::default() })).is_err());
    let c = w.export(SaveStyle::Compact).unwrap();
    assert_eq!(view(&WorkingDoc::open(c, None).unwrap()).page_count(), 6);
}
