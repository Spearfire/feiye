use crate::{App, Registry};
use atlas_engine::structure as st;
use core_engine::{Rect, Result};
use mercury_engine::parallel;
use platform_engine::OcrImage;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use veritas_engine::{in_data, links, without_text, PageCheck, Picture, Seen, Suspect};
use vulcan_engine::Target;

#[derive(Deserialize)]
struct Find {
    doc: u32,
    job: Option<String>,
}
#[derive(Deserialize)]
struct CheckLink {
    doc: u32,
    page: usize,
    rect: Rect,
    url: String,
}
#[derive(Serialize)]
struct Found {
    suspects: Vec<Suspect>,
    /// False when this PC could not read the pages, so that only half of the check was done.
    compared: bool,
}

pub fn register(r: &mut Registry) {
    r.json("hidden.find", find);
    r.json("link.check", |app, a: CheckLink| {
        let text = app.session(a.doc)?.view().text(a.page)?;
        Ok(links::disguise(&links::words_under(&text, &a.rect), &a.url))
    });
}

fn find(app: &Arc<App>, a: Find) -> Result<Found> {
    let s = app.session(a.doc)?;
    let (view, doc) = s.work(|w| Ok((s.view(), w.doc()?.clone())))?;
    let bare = app.engine.open(Arc::new(without_text(&doc)?), None)?;
    let job = a.job.as_deref().map(|id| app.job(id));
    let ocr = platform_engine::ocr();
    let read = |p: &Picture| {
        let image = OcrImage { width: p.width, height: p.height, gray: p.gray, dpi: p.dpi };
        let words = ocr.recognize(&image, None).ok()?.words;
        Some(words.into_iter().map(|w| Seen { text: w.text, rect: w.rect, line: w.line }).collect())
    };
    let pages = st::pages(&doc);
    let mut found = Found { suspects: in_data(&doc), compared: true };
    parallel::ordered(
        pages.len(),
        parallel::cores().min(4),
        |page| {
            let check = PageCheck { view: &view, bare: &bare, page, geometry: st::geometry(&doc, pages[page]), read: &read, max_side: ocr.max_side() };
            let (mut suspects, compared) = check.run()?;
            let to = |l: vulcan_engine::links::Link| if let Target::Url { url } = l.target { Some((l.rect, url)) } else { None };
            let there: Vec<_> = vulcan_engine::links::list(&doc, page)?.into_iter().filter_map(to).collect();
            if !there.is_empty() {
                suspects.extend(links::check(page, &*view.text(page)?, &there));
            }
            Ok((suspects, compared))
        },
        |page, (suspects, compared)| {
            found.suspects.extend(suspects);
            found.compared &= compared;
            job.as_ref().map_or(Ok(()), |j| j.step(page + 1, pages.len()))
        },
    )?;
    Ok(found)
}
