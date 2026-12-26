mod common;
use common::*;
use serde_json::json;
use feiye_annot::*;
use feiye_doc::WorkingDoc;

fn commented(file: &str) -> WorkingDoc {
    let mut w = fixture(file);
    let q = json!([[[60, 654], [180, 654], [60, 640], [180, 640]]]);
    let img = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAEUlEQVR4nGP4z8Dwn4HhfwUAD3IDdt1aFCYAAAAASUVORK5CYII=";
    let all = vec![
        json!({"page": 1, "kind": "highlight", "quads": q, "author": "Ann <a@b>", "contents": "Is \"this\" right & proper?\nLine two – 日本", "color": "#ffcc00"}),
        json!({"page": 1, "kind": "replace", "quads": [[[60, 554], [180, 554], [60, 540], [180, 540]]], "contents": "=1+1"}),
        json!({"page": 1, "kind": "callout", "rect": [260, 420, 370, 460], "contents": "Look", "points": [[215, 400], [240, 440], [260, 440]], "text_color": "#0000ff", "font_size": 15}),
        json!({"page": 1, "kind": "ink", "strokes": [[[210, 520], [225, 560], [240, 520]], [[210, 505], [270, 505]]], "width": 4}),
        json!({"page": 1, "kind": "arrow", "points": [[300, 540], [380, 500]], "width": 2, "dash": "dashed", "fill": "#00ff00"}),
        json!({"page": 1, "kind": "cloud", "points": [[240, 330], [240, 390], [330, 390], [330, 330]]}),
        json!({"page": 1, "kind": "area", "points": [[400, 160], [400, 215], [500, 215], [520, 160]], "measure": {"scale": 0.5, "unit": "m", "precision": 1}}),
        json!({"page": 0, "kind": "stamp", "stamp": "DynamicApproved", "author": "Ann", "rect": [100, 100, 280, 146]}),
        json!({"page": 0, "kind": "stamp", "image_data": img, "rect": [300, 100, 380, 140]}),
        json!({"page": 0, "kind": "file", "file_path": root().join("tests/fixtures/form.pdf"), "rect": [50, 50, 70, 70]}),
    ];
    let made = w.edit("Add", |tx| add(tx, all.into_iter().map(props).collect())).unwrap();
    let r = w.edit("Reply", |tx| reply(tx, &made[0].id, "Yes", "Bo")).unwrap();
    w.edit("Reply", |tx| reply(tx, &r.id, "Thanks", "Ann")).unwrap();
    w.edit("Status", |tx| set_status(tx, &made[0].id, Status::Accepted, "Bo")).unwrap();
    w
}

/// Everything that should survive, without object ids.
fn essence(l: &[Annot]) -> Vec<String> {
    l.iter()
        .map(|a| {
            let mut j = serde_json::to_value(a).unwrap();
            let parent = a.reply_to.as_ref().and_then(|p| l.iter().find(|b| b.id == *p)).map(|p| p.contents.clone());
            let o = j.as_object_mut().unwrap();
            o.remove("id");
            o.remove("modified");
            o.insert("reply_to".into(), json!(parent));
            j.to_string()
        })
        .collect()
}

#[test]
fn fdf_and_xfdf_carry_everything_over() {
    for file in ["report.pdf", "rotated.pdf"] {
        let mut a = commented(file);
        let source = list(a.doc().unwrap(), None).unwrap();
        assert_eq!(source.len(), 12);
        for format in [ExchangeFormat::Fdf, ExchangeFormat::Xfdf] {
            let (bytes, n) = export(a.doc().unwrap(), format, "réport.pdf").unwrap();
            assert_eq!(n, 12, "{format:?}");
            let ext = if format == ExchangeFormat::Fdf { "fdf" } else { "xfdf" };
            keep(&format!("{file}.{ext}"), &bytes);

            let mut b = fixture(file);
            assert_eq!(b.edit("Import", |tx| import(tx, &bytes)).unwrap(), 12);
            let got = reread(&b);
            for (x, y) in essence(&source).iter().zip(essence(&got)) {
                assert_eq!(*x, y, "{format:?}");
            }
            for page in 0..2 {
                let d = difference(&render(&a.bytes(), page, true), &render(&b.bytes(), page, true));
                assert!(d < 0.001, "{format:?} page {page}: {d}");
            }
            let file_id = &got.iter().find(|a| a.kind == Kind::File).unwrap().id;
            assert_eq!(attachment(b.doc().unwrap(), file_id).unwrap().1, std::fs::read(root().join("tests/fixtures/form.pdf")).unwrap());
            // Again: updates in place.
            b.edit("Import", |tx| import(tx, &bytes)).unwrap();
            assert_eq!(essence(&reread(&b)), essence(&got));
            keep(&format!("imported-{ext}-{file}"), &b.bytes());
        }
    }
}

#[test]
fn reads_files_written_by_acrobat() {
    let fdf = b"%FDF-1.2\r%\xe2\xe3\xcf\xd3\r\n1 0 obj\r<</FDF<</Annots[2 0 R 3 0 R 5 0 R]/F(x.pdf)/UF(x.pdf)>>/Type/Catalog>>\rendobj\r\
        2 0 obj\r<</C[1.0 0.8 0.0]/Contents(Note text)/F 28/M(D:20240102030405+01'00')/NM(aa-1)/Name/Comment/Page 1/Popup 3 0 R/Rect[100 600 120 620]/Subtype/Text/T(Ann)/Type/Annot/A<</S/JavaScript/JS(app.alert\\(1\\))>>>>\rendobj\r\
        3 0 obj\r<</F 28/Page 1/Parent 2 0 R/Rect[300 500 480 620]/Subtype/Popup/Type/Annot>>\rendobj\r\
        5 0 obj\r<</Page 99/Subtype/Text/Rect[0 0 9 9]>>\rendobj\rtrailer\r\n<</Root 1 0 R>>\r\n%%EOF\r\n";
    let mut w = fixture("report.pdf");
    let links = [0, 1].map(|p| annots_on(&mut w, p));
    for _ in 0..2 {
        assert_eq!(w.edit("Import", |tx| import(tx, fdf)).unwrap(), 1);
        let l = reread(&w);
        assert_eq!((l.len(), l[0].page, l[0].contents.as_str(), l[0].modified.as_str()), (1, 1, "Note text", "2024-01-02T03:04:05+01:00"));
        assert_eq!(annots_on(&mut w, 1), links[1] + 2, "one comment, one pop-up");
    }
    let text = String::from_utf8_lossy(&w.bytes()[..]).into_owned();
    assert!(!text.contains("app.alert"), "scripts are not imported");

    let xfdf = r##"<?xml version="1.0" encoding="UTF-8"?><xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve"><annots>
        <highlight color="#FFD100" coords="60,614,160,614,60,600,160,600" creationdate="D:20240101" date="D:20240101" flags="print" name="h1" page="0" rect="58,600,162,614" title="Ann">
          <contents-richtext><body xmlns="http://www.w3.org/1999/xhtml"><p>Rich &amp; plain&#x21;</p></body></contents-richtext>
          <popup open="no" page="0" rect="300,500,480,620"/></highlight>
        <text page="0" rect="58,600,78,620" name="r1" inreplyto="h1" title="Bo" flags="hidden,print,nozoom,norotate"><contents>Reply</contents></text>
        <square page="0" rect="100,100,200,200" width="3" style="dash" dashes="3,3" interior-color="#00FF00" color="#FF0000"/>
        <link page="0" rect="0,0,9,9"/></annots></xfdf>"##;
    let mut w = fixture("report.pdf");
    assert_eq!(w.edit("Import", |tx| import(tx, xfdf.as_bytes())).unwrap(), 3);
    let l = reread(&w);
    assert_eq!(l[0].contents, "Rich & plain!");
    assert_eq!(l[1].reply_to.as_deref(), Some(l[0].id.as_str()));
    assert_eq!((l[2].width, l[2].dash), (3.0, Dash::Dashed));
    // Deleting takes the pop-up and the reply along.
    w.edit("Delete", |tx| delete(tx, &[l[0].id.clone()])).unwrap();
    assert_eq!(annots_on(&mut w, 0), links[0] + 1);
}

#[test]
fn rejects_nonsense() {
    let mut w = fixture("report.pdf");
    for bad in [&b"hello"[..], b"<html></html>", b"<xfdf><annots><text", b"%FDF-1.2\n1 0 obj <<", b""] {
        assert_eq!(w.edit("Import", |tx| import(tx, bad)).unwrap_err().code(), "invalid");
    }
}

#[test]
fn summaries() {
    let mut w = commented("report.pdf");
    let long = "A long remark that goes on. ".repeat(400) + "\n\nLast words ✓";
    add_one(&mut w, json!({"page": 3, "kind": "note", "rect": [100, 600, 120, 620], "contents": long, "author": "Zed"}));
    let marked = |a: &Annot| (a.kind == Kind::Highlight).then(|| "marked <words>".to_string());
    for sort in [Sort::Page, Sort::Author, Sort::Date, Sort::Kind] {
        let o = SummaryOptions { name: "report & more.pdf", sort, marked: &marked };
        let mut run = |f| summary(w.doc().unwrap(), f, &o).unwrap();
        let txt = String::from_utf8(run(SummaryFormat::Txt)).unwrap();
        assert!(txt.contains("11 comments, 2 replies") && txt.contains("[Accepted]") && txt.contains("\"marked <words>\""));
        assert!(txt.find("Yes").unwrap() < txt.find("Thanks").unwrap());
        let csv = String::from_utf8(run(SummaryFormat::Csv)).unwrap();
        assert!(csv.contains("\"'=1+1\"") && csv.contains("\"Is \"\"this\"\" right & proper?\nLine two – 日本\""));
        let html = String::from_utf8(run(SummaryFormat::Html)).unwrap();
        assert!(html.contains("Ann &lt;a@b&gt;") && html.contains("marked &lt;words&gt;") && !html.contains("<a@b>"));
        let pdf = run(SummaryFormat::Pdf);
        let d = engine().open(std::sync::Arc::new(pdf.clone()), None).unwrap();
        assert!(d.page_count() >= 3);
        let all: String = (0..d.page_count()).map(|p| d.text(p).unwrap().string()).collect();
        assert!(all.contains("Last words ✓") && all.contains("Line two – 日本") && all.contains("marked <words>"));
        assert_eq!(all.matches("goes on").count(), 400, "no text is lost at page breaks");
        keep(&format!("summary-{sort:?}.pdf"), &pdf);
        if sort == Sort::Page {
            keep("summary.html", html.as_bytes());
            keep("summary.txt", txt.as_bytes());
        }
    }
}
