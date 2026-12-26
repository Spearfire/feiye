//! Saves the pictures used on pages as files.

use crate::files::{self, Outputs};
use crate::interpret::{self, Context, Visitor};
use crate::parallel::{self, ordered};
use crate::{picture, Progress};
use lopdf::{Document, ObjectId, Stream};
use feiye_core::{Error, Result};
use feiye_doc::structure as st;
use feiye_render::Engine;
use std::collections::BTreeSet;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;

enum Source {
    Shared(ObjectId),
    Inline(Box<Stream>),
}

#[derive(Default)]
struct Collect {
    seen: BTreeSet<ObjectId>,
    found: Vec<(usize, Source)>,
    page: usize,
    min: u32,
}

impl Visitor for Collect {
    fn image(&mut self, c: &Context, id: Option<ObjectId>, image: &Stream) {
        let (w, h) = picture::size(c.doc, image);
        if w < self.min || h < self.min {
            return;
        }
        match id {
            Some(id) => {
                if self.seen.insert(id) {
                    self.found.push((self.page, Source::Shared(id)));
                }
            }
            None => self.found.push((self.page, Source::Inline(Box::new(image.clone())))),
        }
    }
}

/// Each image is written once, however often it appears. Images smaller than `min_size`
/// pixels on either side are skipped, as are pages that cannot be parsed.
pub fn extract_images(
    engine: &Arc<Engine>,
    doc: &Document,
    dir: &Path,
    name: &str,
    pages: &[usize],
    min_size: u32,
    progress: Progress,
) -> Result<Vec<PathBuf>> {
    let ids = st::pages(doc);
    let mut c = Collect { min: min_size.max(1), ..Default::default() };
    for (n, &p) in pages.iter().enumerate() {
        progress(n, pages.len() * 2)?;
        c.page = p;
        let id = *ids.get(p).ok_or_else(|| Error::NotFound(format!("There is no page {}", p + 1)))?;
        let _ = interpret::page(doc, id, &mut c);
    }
    if c.found.is_empty() {
        return Err(Error::NotFound("There are no images of that size on these pages.".into()));
    }
    files::check_dir(dir)?;
    let digits = ids.len().to_string().len();
    let mut last = (usize::MAX, 0);
    let jobs: Vec<(String, Source)> = c
        .found
        .into_iter()
        .map(|(page, source)| {
            last = if last.0 == page { (page, last.1 + 1) } else { (page, 1) };
            (files::sanitize(&format!("{name}-p{:0digits$}-{}", page + 1, last.1)), source)
        })
        .collect();
    let mut outputs = Outputs::default();
    let mut failures = 0;
    ordered(
        jobs.len(),
        parallel::cores().min(4),
        |i| {
            let (stem, source) = &jobs[i];
            let image = match source {
                Source::Inline(s) => s,
                Source::Shared(id) => doc.get_object(*id).and_then(|o| o.as_stream()).map_err(Error::pdf)?,
            };
            let ext = if picture::is_plain_jpeg(doc, image) { "jpg" } else { "png" };
            let (path, file) = files::create_new(dir, stem, ext)?;
            let mut guard = Outputs::default();
            guard.add(path);
            // One undecodable image should not cost the user all the others.
            match picture::write_file(engine, doc, image, BufWriter::new(file)) {
                Ok(()) => Ok(Some(guard)),
                Err(Error::Io(e)) => Err(Error::Io(e)),
                Err(_) => Ok(None),
            }
        },
        |i, made: Option<Outputs>| {
            match made {
                Some(g) => g.finish().into_iter().for_each(|p| outputs.add(p)),
                None => failures += 1,
            }
            progress(jobs.len() + i + 1, jobs.len() * 2)
        },
    )?;
    if failures == jobs.len() {
        return Err(Error::Pdf("The images in this document are damaged.".into()));
    }
    Ok(outputs.finish())
}
