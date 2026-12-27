mod common;
use common::*;
use lopdf::{dictionary, Object};
use feiye_core::Rect;
use feiye_doc::{structure as st, text, WorkingDoc};
use feiye_edit::{info, labels, links, new_doc, outline, pages, Source, Target};

/// Four pages under a nested tree: MediaBox, Rotate and Resources are inherited.
fn nested() -> WorkingDoc {
    let mut w = new_doc::blank(200.0, 300.0, 4).unwrap();
    edit(&mut w, |tx| {
        let ids = st::pages(tx);
        let root = tx.get_dictionary(ids[0]).unwrap().get(b"Parent").unwrap().as_reference().unwrap();
        let mut groups = vec![];
        for (g, pair) in ids.chunks(2).enumerate() {
            let node = tx.add(dictionary! {
                "Type" => "Pages", "Parent" => root, "Count" => 2, "Rotate" => 90 * g as i64,
                "Kids" => vec![pair[0].into(), pair[1].into()],
                "MediaBox" => vec![0.into(), 0.into(), (200 + 100 * g as i64).into(), 300.into()],
            });
            for p in pair {
                let d = tx.dict_mut(*p)?;
                d.set("Parent", node);
                d.remove(b"MediaBox");
                d.remove(b"Resources");
            }
            groups.push(Object::from(node));
        }
        tx.dict_mut(root)?.set("Kids", groups);
        Ok(())
    });
    w
}
fn sizes(w: &mut WorkingDoc) -> Vec<(i32, i32)> {
    read(w, |d| {
        st::pages(d).iter().map(|p| st::geometry(d, *p)).map(|g| (g.width as i32, g.height as i32)).collect()
    })
}

#[test]
fn moving_pages_keeps_inherited_attributes_and_counts() {
    let mut w = nested();
    assert_eq!(sizes(&mut w), [(200, 300), (200, 300), (300, 300), (300, 300)]);
    edit(&mut w, |tx| pages::rotate(tx, &[0], 90));
    edit(&mut w, |tx| pages::relocate(tx, &[0], 4));
    assert_eq!(sizes(&mut w), [(200, 300), (300, 300), (300, 300), (300, 200)]);
    edit(&mut w, |tx| pages::relocate(tx, &[3, 1], 0));
    assert_eq!(sizes(&mut w), [(300, 200), (300, 300), (200, 300), (300, 300)]);
    edit(&mut w, |tx| pages::delete(tx, &[0, 2]));
    edit(&mut w, |tx| pages::insert_blank(tx, 1, 50.0, 60.0, 2));
    assert_eq!(sizes(&mut w), [(300, 300), (50, 60), (50, 60), (300, 300)]);
    assert_eq!(view(&w).page_count(), 4);
    assert!(w.edit("x", |tx| pages::delete(tx, &[0, 1, 2, 3])).is_err());
    keep(&w, "tree");
}

#[test]
fn a_small_edit_of_a_large_document_stays_small() {
    let mut w = new_doc::blank(200.0, 300.0, 2000).unwrap();
    let before = w.bytes().len();
    edit(&mut w, |tx| pages::rotate(tx, &[7], 90));
    assert!(w.bytes().len() - before < 1000);
}

#[test]
fn deleting_a_page_cleans_what_pointed_at_it() {
    let mut w = fixture("report.pdf");
    assert_eq!(read(&mut w, |d| links::list(d, 0).unwrap().len()), 2);
    // Section 2 is nested below section 1; page 1 links to page 2.
    edit(&mut w, |tx| pages::delete(tx, &[1]));
    let items = read(&mut w, outline::get);
    let flat = |i: &[outline::Item]| {
        i.iter().flat_map(|i| std::iter::once(i.clone()).chain(i.children.clone())).map(|i| (i.title, i.page)).collect::<Vec<_>>()
    };
    let expect = [("Section 1", 0), ("Section 3", 1), ("Section 4", 2), ("Section 5", 3), ("Section 6", 4)];
    assert_eq!(flat(&items), expect.map(|(t, p)| (t.to_string(), Some(p))));
    let l = read(&mut w, |d| links::list(d, 0).unwrap());
    assert!(matches!(&l[..], [l] if matches!(l.target, Target::Url { .. })), "{l:?}");
    // Nothing of the page is left once the file is compacted.
    let bytes = w.export(feiye_doc::SaveStyle::Compact).unwrap();
    let mut c = WorkingDoc::open(bytes, None).unwrap();
    assert_eq!(read(&mut c, |d| d.objects.values().filter(|o| st::as_dict(o).is_some_and(|d| d.has_type(b"Page"))).count()), 5);
    keep(&c, "deleted");
}

#[test]
fn labels_follow_pages() {
    let mut w = new_doc::blank(100.0, 100.0, 6).unwrap();
    let list = |w: &mut WorkingDoc| read(w, labels::list).join(" ");
    let range = |from, style, prefix: Option<&str>, start| labels::Range { from, style, prefix: prefix.map(Into::into), start };
    edit(&mut w, |tx| {
        labels::set(tx, &[range(0, labels::Style::LowerRoman, None, None), range(3, labels::Style::Decimal, Some("A-"), Some(9))])
    });
    assert_eq!(list(&mut w), "i ii iii A-9 A-10 A-11");
    edit(&mut w, |tx| pages::delete(tx, &[1]));
    assert_eq!(list(&mut w), "i ii A-9 A-10 A-11");
    edit(&mut w, |tx| pages::insert_blank(tx, 0, 100.0, 100.0, 1));
    assert_eq!(list(&mut w), "i ii iii A-9 A-10 A-11");
    edit(&mut w, |tx| pages::relocate(tx, &[5], 1));
    assert_eq!(list(&mut w), "i A-9 ii iii A-10 A-11");
    let part = read(&mut w, |d| new_doc::extract(&Source::new(d), &[2, 5]).unwrap());
    let mut part = part;
    assert_eq!(list(&mut part), "ii A-11");
    let wide = labels::Range { from: 0, style: labels::Style::UpperAlpha, prefix: None, start: Some(26) };
    edit(&mut w, |tx| labels::set(tx, &[wide]));
    assert_eq!(list(&mut w), "Z AA BB CC DD EE");
}

#[test]
fn extracting_brings_only_what_is_needed() {
    let mut w = fixture("report.pdf");
    let mut one = read(&mut w, |d| new_doc::extract(&Source::new(d), &[2]).unwrap());
    assert!(!w.is_dirty() && one.is_dirty());
    assert!(text(&one, 0).contains("Section 3"));
    let pages = read(&mut one, |d| d.objects.values().filter(|o| st::as_dict(o).is_some_and(|d| d.has_type(b"Page"))).count());
    assert_eq!(pages, 1);
    // The link to page 4 cannot work any more; the web link can.
    assert_eq!(read(&mut one, |d| links::list(d, 0).unwrap().len()), 1);
    assert_eq!(read(&mut one, outline::get).len(), 1);
    assert_eq!(read(&mut one, |d| info::title(d)).as_deref(), Some("Quarterly report"));
    let mut two = read(&mut w, |d| new_doc::extract(&Source::new(d), &[2, 3]).unwrap());
    let l = read(&mut two, |d| links::list(d, 0).unwrap());
    assert!(l.iter().any(|l| matches!(l.target, Target::Page { page: 1, .. })), "{l:?}");
    assert_eq!(difference(&render(&w, 3), &render(&two, 1)), 0.0);
    keep(&two, "extract");
}

#[test]
fn splitting_modes() {
    let mut w = fixture("report.pdf");
    let mut run = |m: new_doc::SplitMode| {
        read(&mut w, |d| {
            let mut out = vec![];
            new_doc::split(&Source::new(d), &m, |p| {
                out.push((p.title.clone(), view(&p.doc).page_count(), p.doc.bytes().len()));
                Ok(())
            })
            .map(|_| out)
        })
    };
    let counts = |v: &[(Option<String>, usize, usize)]| v.iter().map(|p| p.1).collect::<Vec<_>>();
    assert_eq!(counts(&run(new_doc::SplitMode::Every(4)).unwrap()), [4, 2]);
    assert_eq!(counts(&run(new_doc::SplitMode::Ranges(vec![[5, 5], [0, 2]])).unwrap()), [1, 3]);
    let marks = run(new_doc::SplitMode::Bookmarks(true)).unwrap();
    assert_eq!(counts(&marks), [2, 2, 2]);
    assert_eq!(marks[1].0.as_deref(), Some("Section 3"));
    let all = run(new_doc::SplitMode::Every(6)).unwrap()[0].2;
    let one = run(new_doc::SplitMode::Every(1)).unwrap()[0].2;
    let limit = (all + one) / 2;
    let sized = run(new_doc::SplitMode::MaxMb(limit as f64 / 1048576.0)).unwrap();
    assert_eq!(counts(&sized).iter().sum::<usize>(), 6);
    assert!(sized.len() == 2 && sized.iter().all(|p| p.2 <= limit), "{sized:?} {limit}");
    assert_eq!(counts(&run(new_doc::SplitMode::MaxMb(0.0001)).unwrap()), [1; 6]);
    assert!(run(new_doc::SplitMode::Ranges(vec![[3, 9]])).is_err());
}

fn field_names(w: &mut WorkingDoc) -> Vec<String> {
    read(w, |d| {
        let f = st::dict(d, d.catalog().unwrap(), "AcroForm").unwrap();
        st::array(d, f, "Fields").unwrap().iter().map(|f| st::text(d, st::as_dict(st::resolve(d, f)).unwrap(), "T").unwrap()).collect()
    })
}

#[test]
fn merging_forms_renames_fields_and_keeps_them_working() {
    let mut form = fixture("form.pdf");
    let mut again = fixture("form.pdf");
    let mut report = fixture("report.pdf");
    let (a, b, c) = (form.doc().unwrap(), again.doc().unwrap(), report.doc().unwrap());
    let part = |d, name: &str, pages| new_doc::Part { source: Source::new(d), name: name.into(), pages };
    let mut w = new_doc::merge(&[part(a, "one", vec![0]), part(c, "report", vec![0, 1]), part(b, "two", vec![0])], true).unwrap();
    let names = field_names(&mut w);
    let unique: std::collections::HashSet<_> = names.iter().collect();
    assert_eq!(unique.len(), names.len());
    assert!(names.contains(&"plan".into()) && names.contains(&"plan_2".into()));
    let items = read(&mut w, outline::get);
    assert_eq!(items.iter().map(|i| (i.title.as_str(), i.page)).collect::<Vec<_>>(), [("one", Some(0)), ("report", Some(1)), ("two", Some(3))]);
    assert_eq!(items[1].children[0].children[0].page, Some(2));
    assert_eq!(difference(&render(&form, 0), &render(&w, 3)), 0.0);
    keep(&w, "merged");

    // Deleting the page takes its fields along.
    edit(&mut w, |tx| pages::delete(tx, &[3]));
    assert!(!field_names(&mut w).iter().any(|n| n.ends_with("_2")));
}

/// One page with fields `a` and `sum`, where `sum` adds up `a`.
fn adding_up() -> WorkingDoc {
    let mut w = new_doc::blank(200.0, 300.0, 1).unwrap();
    edit(&mut w, |tx| {
        let page = st::pages(tx)[0];
        let field = |name: &str| dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => text::string(name), "P" => page,
            "Rect" => vec![10.into(), 10.into(), 90.into(), 30.into()] };
        let a = tx.add(field("a"));
        let mut sum = field("sum");
        let js = "AFSimple_Calculate(\"SUM\", new Array (\"a\"));";
        sum.set("AA", dictionary! { "C" => dictionary! { "S" => "JavaScript", "JS" => text::string(js) } });
        let sum = tx.add(sum);
        tx.dict_mut(page)?.set("Annots", vec![a.into(), sum.into()]);
        let form = dictionary! { "Fields" => vec![a.into(), sum.into()], "CO" => vec![Object::from(sum)] };
        tx.catalog_mut()?.set("AcroForm", form);
        Ok(())
    });
    w
}
/// Names of the fields that calculate, each with its script.
fn sums(w: &mut WorkingDoc) -> Vec<(String, String)> {
    read(w, |d| {
        let form = st::dict(d, d.catalog().unwrap(), "AcroForm").unwrap();
        let fields = st::array(d, form, "CO").unwrap().iter().map(|o| st::as_dict(st::resolve(d, o)).unwrap());
        let script = |f| st::text(d, st::dict(d, st::dict(d, f, "AA").unwrap(), "C").unwrap(), "JS").unwrap();
        fields.map(|f| (st::text(d, f, "T").unwrap(), script(f))).collect()
    })
}

#[test]
fn copied_fields_calculate_with_the_copies() {
    let want = |name: &str, of: &str| (name.to_string(), format!("AFSimple_Calculate(\"SUM\", new Array (\"{of}\"));"));
    let mut w = adding_up();
    edit(&mut w, |tx| pages::duplicate(tx, &[0]));
    assert_eq!(sums(&mut w), [want("sum", "a"), want("sum_2", "a_2")]);

    let (mut one, mut two) = (adding_up(), adding_up());
    let (a, b) = (one.doc().unwrap(), two.doc().unwrap());
    let part = |d| new_doc::Part { source: Source::new(d), name: "x".into(), pages: vec![0] };
    let mut w = new_doc::merge(&[part(a), part(b)], false).unwrap();
    assert_eq!(sums(&mut w), [want("sum", "a"), want("sum_2", "a_2")]);
}

#[test]
fn additions_land_in_place_on_pages_that_do_not_tidy_up() {
    // One transformation is never undone, and one too many is.
    for own in ["q q 0.5 0 0 0.5 0 0 cm 0 0 10 10 re f", "Q 0 0 10 10 re f"] {
        let mut w = new_doc::blank(200.0, 300.0, 1).unwrap();
        edit(&mut w, |tx| {
            let content = tx.add(lopdf::Stream::new(Default::default(), own.into()));
            let page = st::pages(tx)[0];
            tx.dict_mut(page)?.set("Contents", content);
            let mut c = feiye_content::Canvas::new();
            c.fill_color(feiye_core::Color::parse("#ff0000")?).rect(&Rect::new(100.0, 100.0, 140.0, 140.0)).paint(feiye_content::Paint::Fill);
            feiye_content::append_to_page(tx, page, c, feiye_content::Layer::Over).map(|_| ())
        });
        assert_eq!(color_at(&render(&w, 0), 130, 300 - 130), [255, 0, 0], "{own}");
    }
}

#[test]
fn a_page_that_does_not_say_what_it_is_stays() {
    let mut w = fixture("report.pdf");
    let before = render(&w, 0);
    edit(&mut w, |tx| {
        let page = st::pages(tx)[0];
        tx.dict_mut(page)?.remove(b"Type");
        Ok(())
    });
    edit(&mut w, |tx| pages::rotate(tx, &[1], 90));
    edit(&mut w, |tx| pages::relocate(tx, &[1], 0));
    assert_eq!(difference(&before, &render(&w, 1)), 0.0);
}

#[test]
fn duplicates_are_independent() {
    let mut w = fixture("form.pdf");
    let before = w.bytes().len();
    edit(&mut w, |tx| pages::duplicate(tx, &[0]));
    assert!(w.bytes().len() < before * 3);
    assert_eq!(difference(&render(&w, 0), &render(&w, 1)), 0.0);
    let names = field_names(&mut w);
    assert!(names.contains(&"country_2".into()), "{names:?}");
    read(&mut w, |d| {
        let ids: Vec<Vec<Object>> =
            st::pages(d).iter().map(|p| st::array(d, d.get_dictionary(*p).unwrap(), "Annots").unwrap().clone()).collect();
        assert!(ids[0].len() == ids[1].len() && ids[0].iter().all(|a| !ids[1].contains(a)));
    });
    keep(&w, "duplicate");
}

#[test]
fn inserting_and_replacing_from_another_file() {
    let mut w = fixture("report.pdf");
    let mut other = fixture("rotated.pdf");
    let d = other.doc().unwrap();
    let source = Source::new(d);
    edit(&mut w, |tx| pages::insert(tx, 2, &source, &[1, 1, 3]));
    assert_eq!(view(&w).page_count(), 9);
    assert!(text(&w, 2).contains("Rotated 90") && text(&w, 4).contains("Rotated 270"));
    let items = read(&mut w, outline::get);
    assert_eq!(items[1].page, Some(5), "bookmarks keep following their page");
    let links = read(&mut w, |d| links::list(d, 0).unwrap());
    edit(&mut w, |tx| pages::replace(tx, &[0], &source, 0));
    assert!(text(&w, 0).contains("Rotated 0"));
    assert_eq!(read(&mut w, |d| links::list(d, 0).unwrap().len()), links.len());
    assert_eq!(read(&mut w, outline::get)[0].page, Some(0));
    assert!(w.edit("x", |tx| pages::replace(tx, &[0, 1], &source, 3)).is_err());
    edit(&mut w, |tx| pages::insert_image(tx, 0, &png(400, 200, 255)));
    assert_eq!(color_at(&render(&w, 0), 20, 20), [220, 30, 30]);
    keep(&w, "inserted");
}

#[test]
fn crop_margins_are_as_displayed() {
    let mut w = fixture("rotated.pdf");
    let before = read(&mut w, |d| st::pages(d).iter().map(|p| st::geometry(d, *p)).collect::<Vec<_>>());
    edit(&mut w, |tx| pages::crop(tx, &[0, 1, 2, 3], &pages::Crop::Margins([10.0, 20.0, 30.0, 40.0])));
    read(&mut w, |d| {
        for (i, p) in st::pages(d).iter().enumerate() {
            let (g, old) = (st::geometry(d, *p), &before[i]);
            assert_eq!((g.width, g.height), (old.width - 60.0, old.height - 40.0));
            // The visible corner bottom-left moved 40 right and 30 up as the reader sees it.
            let corner = old.to_display().apply(g.from_display().apply([0.0, 0.0]));
            assert_eq!(corner, [40.0, 30.0], "page {i}");
        }
    });
    edit(&mut w, |tx| pages::crop(tx, &[1], &pages::Crop::Reset));
    assert_eq!(read(&mut w, |d| st::geometry(d, st::pages(d)[1])), before[1]);
    assert!(w.edit("x", |tx| pages::crop(tx, &[0], &pages::Crop::To(Rect::new(5000.0, 0.0, 6000.0, 9.0)))).is_err());
}

#[test]
fn resizing_takes_comments_written_into_the_page_along() {
    let mut w = new_doc::blank(200.0, 300.0, 1).unwrap();
    edit(&mut w, |tx| {
        let page = st::pages(tx)[0];
        let note = dictionary! { "Type" => "Annot", "Subtype" => "Square", "Rect" => vec![20.into(), 40.into(), 60.into(), 80.into()] };
        tx.dict_mut(page)?.set("Annots", vec![Object::Dictionary(note)]);
        Ok(())
    });
    edit(&mut w, |tx| pages::resize(tx, &[0], 400.0, 600.0, true));
    read(&mut w, |d| {
        let list = st::array(d, d.get_dictionary(st::pages(d)[0]).unwrap(), "Annots").unwrap();
        assert_eq!(st::rect(d, st::as_dict(st::resolve(d, &list[0])).unwrap(), "Rect"), Some(Rect::new(40.0, 80.0, 120.0, 160.0)));
    });
}

#[test]
fn resizing_scales_content_links_and_destinations() {
    let mut w = fixture("report.pdf");
    let old = render(&w, 0);
    let links_before = read(&mut w, |d| links::list(d, 0).unwrap());
    edit(&mut w, |tx| pages::resize(tx, &[0, 1], 595.2756 / 2.0, 841.8898 / 2.0, true));
    let half = render(&w, 0);
    assert_eq!((half.width, half.height), (298, 421));
    let twice = view(&w).render(0, &feiye_render::RenderOptions { scale: 2.0, ..Default::default() }).unwrap();
    // Bars sit at the same relative spot.
    assert_eq!(color_at(&twice, 100, 841 - 180), color_at(&old, 100, 841 - 180));
    let links = read(&mut w, |d| links::list(d, 0).unwrap());
    assert!((links[0].rect.x0 - links_before[0].rect.x0 / 2.0).abs() < 0.1);
    edit(&mut w, |tx| pages::resize(tx, &[0], 800.0, 900.0, false));
    assert_eq!(view(&w).page_sizes()[0].0 as i32, 800);
    keep(&w, "resized");
}
