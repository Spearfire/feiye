//! Page operations on an open document. Page arguments are 0-based and already validated
//! with [`crate::selection`].

use crate::content::lexer;
use crate::dest::Resolver;
use crate::import::{self, Importer, Source};
use crate::labels;
use crate::outline;
use crate::picture;
use crate::tree::{materialise, Tree};
use crate::util::{annots, compressed, content_streams, refs, remove_objects, stream_data, walk_mut};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};
use feiye_core::{Error, Matrix, PageGeometry, Rect, Result};
use feiye_doc::{structure as st, Tx};
use std::collections::{HashMap, HashSet};

/// PDF's own limits for page sides, in points.
const SIDE: std::ops::RangeInclusive<f64> = 3.0..=14400.0;

fn check_size(w: f64, h: f64) -> Result<()> {
    if SIDE.contains(&w) && SIDE.contains(&h) {
        return Ok(());
    }
    Err(Error::Invalid("Page sides must be between 3 and 14400 points (1 mm to 5 m).".into()))
}
fn check_at(at: usize, count: usize) -> Result<()> {
    if at <= count {
        return Ok(());
    }
    Err(Error::NotFound(format!("The document only has {count} pages.")))
}

/// Turns pages clockwise by a multiple of 90 degrees.
pub fn rotate(tx: &mut Tx, pages: &[usize], degrees: i64) -> Result<()> {
    if degrees % 90 != 0 {
        return Err(Error::Invalid("Pages can only be turned by quarter turns.".into()));
    }
    if degrees % 360 == 0 {
        return Ok(());
    }
    let ids = st::pages(tx);
    for &i in pages {
        let now = st::geometry(tx, ids[i]).rotate as i64;
        tx.dict_mut(ids[i])?.set("Rotate", (now + degrees).rem_euclid(360));
    }
    Ok(())
}

pub fn delete(tx: &mut Tx, pages: &[usize]) -> Result<()> {
    let tree = Tree::load(tx)?;
    let before = tree.pages.clone();
    let gone: HashSet<ObjectId> = pages.iter().map(|&i| before[i]).collect();
    if gone.len() == before.len() {
        return Err(Error::Invalid("A document needs at least one page.".into()));
    }
    let left: Vec<ObjectId> = before.iter().filter(|p| !gone.contains(p)).copied().collect();
    let position: HashMap<usize, usize> =
        before.iter().enumerate().filter(|(_, p)| !gone.contains(p)).enumerate().map(|(new, (old, _))| (old, new)).collect();

    // Bookmarks: drop those that lead to deleted pages, while the old page numbers still hold.
    let items = outline::get(tx);
    let pruned = outline::remap(items.clone(), &|p| position.contains_key(&p).then_some(p));
    if pruned != items {
        outline::set(tx, &pruned)?;
    }
    drop_dead_links(tx, &left, &gone)?;
    let old_labels = labels::ranges(tx);

    let annotations: HashSet<ObjectId> =
        gone.iter().flat_map(|p| annots(tx, *p)).filter_map(|o| o.as_reference().ok()).collect();
    let mut dead = crate::fields::drop_widgets(tx, &annotations)?;
    tree.reorder(tx, &left, &HashSet::new())?;
    labels::follow(tx, &before, old_labels)?;
    dead.extend(annotations);
    dead.extend(gone);
    remove_objects(tx, &dead)
}

/// Removes links (and the opening view) that lead to pages about to go.
fn drop_dead_links(tx: &mut Tx, left: &[ObjectId], gone: &HashSet<ObjectId>) -> Result<()> {
    let mut changed: Vec<(ObjectId, Vec<Object>)> = vec![];
    let mut open_action = false;
    {
        let r = Resolver::new(tx);
        let dead = |d: &Dictionary| {
            r.local(d).is_some_and(|t| matches!(t.array.first(), Some(Object::Reference(p)) if gone.contains(p)))
        };
        for &page in left {
            let list = annots(tx, page);
            let keep: Vec<Object> = list
                .iter()
                .filter(|o| {
                    !st::as_dict(st::resolve(tx, o))
                        .is_some_and(|d| st::name(tx, d, "Subtype").as_deref() == Some("Link") && dead(d))
                })
                .cloned()
                .collect();
            if keep.len() != list.len() {
                changed.push((page, keep));
            }
        }
        if let Ok(o) = tx.catalog().map_err(Error::pdf)?.get(b"OpenAction") {
            open_action = dead(&dictionary! { "Dest" => o.clone() }) || dead(&dictionary! { "A" => o.clone() });
        }
    }
    for (page, keep) in changed {
        tx.dict_mut(page)?.set("Annots", keep);
    }
    if open_action {
        tx.catalog_mut()?.remove(b"OpenAction");
    }
    Ok(())
}

/// Moves pages, in the order given, to the gap before page `to` (counted before the move;
/// the page count means the end).
pub fn relocate(tx: &mut Tx, pages: &[usize], to: usize) -> Result<()> {
    let tree = Tree::load(tx)?;
    let before = tree.pages.clone();
    check_at(to, before.len())?;
    let moved: Vec<ObjectId> = pages.iter().map(|&i| before[i]).collect();
    let set: HashSet<ObjectId> = moved.iter().copied().collect();
    let keep = |r: &[ObjectId]| r.iter().filter(|p| !set.contains(p)).copied().collect::<Vec<_>>();
    let mut order = keep(&before[..to]);
    order.extend(&moved);
    order.extend(keep(&before[to..]));
    if order == before {
        return Ok(());
    }
    let old = labels::ranges(tx);
    tree.reorder(tx, &order, &set)?;
    labels::follow(tx, &before, old)
}

/// Copies pages; the copies follow the last selected page.
pub fn duplicate(tx: &mut Tx, pages: &[usize]) -> Result<()> {
    let tree = Tree::load(tx)?;
    let ids: Vec<ObjectId> = pages.iter().map(|&i| tree.pages[i]).collect();
    let at = pages.iter().max().map_or(0, |m| m + 1);
    let new = import::duplicate(tx, &ids)?;
    place(tx, tree, at, new)
}

/// Puts new pages at `at` and keeps labels in step.
fn place(tx: &mut Tx, tree: Tree, at: usize, new: Vec<ObjectId>) -> Result<()> {
    let before = tree.pages.clone();
    let old = labels::ranges(tx);
    let mut order = before.clone();
    order.splice(at..at, new);
    tree.reorder(tx, &order, &HashSet::new())?;
    labels::follow(tx, &before, old)
}

pub fn insert_blank(tx: &mut Tx, at: usize, width: f64, height: f64, count: usize) -> Result<()> {
    check_size(width, height)?;
    if !(1..=10_000).contains(&count) {
        return Err(Error::Invalid("Enter a number of pages between 1 and 10000.".into()));
    }
    let tree = Tree::load(tx)?;
    check_at(at, tree.pages.len())?;
    let new = (0..count)
        .map(|_| {
            tx.add(dictionary! {
                "Type" => "Page", "MediaBox" => st::rect_object(&Rect::new(0.0, 0.0, width, height)),
                "Resources" => Dictionary::new(),
            })
        })
        .collect();
    place(tx, tree, at, new)
}

/// Inserts pages of another document together with their bookmarks.
pub fn insert(tx: &mut Tx, at: usize, src: &Source, which: &[usize]) -> Result<usize> {
    let tree = Tree::load(tx)?;
    check_at(at, tree.pages.len())?;
    let new = Importer::new(src).pages(tx, which, true)?;
    let count = new.len();
    place(tx, tree, at, new)?;

    let mut position = HashMap::new();
    for (i, p) in which.iter().enumerate() {
        position.entry(*p).or_insert(at + i);
    }
    let mut theirs = outline::remap(outline::get(src.doc), &|p| position.get(&p).copied());
    if !theirs.is_empty() {
        outline::detach(&mut theirs);
        let mut ours = outline::get(tx);
        let slot = ours.iter().rposition(|i| outline::first_page(i).is_some_and(|p| p < at)).map_or(0, |i| i + 1);
        ours.splice(slot..slot, theirs);
        outline::set(tx, &ours)?;
    }
    Ok(count)
}

/// Inserts an image as a page of its own.
pub fn insert_image(tx: &mut Tx, at: usize, bytes: &[u8]) -> Result<()> {
    let tree = Tree::load(tx)?;
    check_at(at, tree.pages.len())?;
    let near = tree.pages.get(at.saturating_sub(1)).map(|p| st::geometry(tx, *p));
    let page = image_page(tx, bytes, near)?;
    place(tx, tree, at, vec![page])
}

/// Page showing one image: at its stated resolution, otherwise as large as its neighbour allows.
pub(crate) fn image_page(tx: &mut Tx, bytes: &[u8], near: Option<PageGeometry>) -> Result<ObjectId> {
    let pic = picture::embed(tx, bytes)?;
    let k = pic.dpi.map(|d| 72.0 / d).unwrap_or_else(|| {
        let (a, b) = near.map_or((595.0, 842.0), |g| (g.width, g.height));
        let (long, short) = (a.max(b), a.min(b));
        let (bw, bh) = if pic.width > pic.height { (long, short) } else { (short, long) };
        (bw / pic.width).min(bh / pic.height)
    });
    let k = k.min(14400.0 / pic.width.max(pic.height));
    let r = Rect::new(0.0, 0.0, (pic.width * k).max(3.0), (pic.height * k).max(3.0));
    let content = tx.add(Stream::new(Dictionary::new(), format!("q {:.4} 0 0 {:.4} 0 0 cm /Im Do Q", r.x1, r.y1).into_bytes()));
    Ok(tx.add(dictionary! {
        "Type" => "Page", "MediaBox" => st::rect_object(&r), "Contents" => content,
        "Resources" => dictionary! { "XObject" => dictionary! { "Im" => pic.id } },
    }))
}

/// Replaces what pages look like with pages `from..` of another document. Links, comments,
/// fields and bookmarks on the replaced pages stay, as in Acrobat.
pub fn replace(tx: &mut Tx, pages: &[usize], src: &Source, from: usize) -> Result<()> {
    if from + pages.len() > src.pages.len() {
        return Err(Error::Invalid(format!(
            "The other file has {} pages, which is not enough to replace {} pages starting at page {}.",
            src.pages.len(), pages.len(), from + 1
        )));
    }
    let which: Vec<usize> = (from..from + pages.len()).collect();
    let donors = Importer::new(src).pages(tx, &which, false)?;
    let ids = st::pages(tx);
    for (&i, donor) in pages.iter().zip(donors) {
        import::replace_content(tx, ids[i], donor)?;
    }
    Ok(())
}

pub enum Crop {
    /// Show the whole page again.
    Reset,
    /// User-space rectangle.
    To(Rect),
    /// Trim `[top, right, bottom, left]` points off what is visible now, as displayed.
    /// Negative values show more.
    Margins([f64; 4]),
}

/// Sets the visible area. Content outside is hidden, not removed.
pub fn crop(tx: &mut Tx, pages: &[usize], crop: &Crop) -> Result<()> {
    let ids = st::pages(tx);
    for &i in pages {
        let id = ids[i];
        let g = st::geometry(tx, id);
        let media = st::page_box(tx, id, "MediaBox").unwrap_or(g.crop);
        let new = match crop {
            Crop::Reset => media,
            Crop::To(r) => r.intersect(&media).unwrap_or_default(),
            Crop::Margins([t, r, b, l]) => {
                if l + r >= g.width || t + b >= g.height {
                    return Err(Error::Invalid(format!("These margins leave nothing of page {}.", i + 1)));
                }
                let shown = Rect::new(*l, *b, g.width - r, g.height - t);
                g.from_display().apply_rect(&shown).intersect(&media).unwrap_or_default()
            }
        };
        if new.width() < 1.0 || new.height() < 1.0 {
            return Err(Error::Invalid(format!("The crop area lies outside page {}.", i + 1)));
        }
        // Written out even when it equals the MediaBox, as an ancestor may define a CropBox.
        tx.dict_mut(id)?.set("CropBox", st::rect_object(&new));
    }
    Ok(())
}

/// Gives pages a new size, stated as displayed. Content is scaled to fit and centred, or
/// with `scale_content` off just centred.
pub fn resize(tx: &mut Tx, pages: &[usize], width: f64, height: f64, scale_content: bool) -> Result<()> {
    check_size(width, height)?;
    let ids = st::pages(tx);
    let mut moved: HashMap<ObjectId, Matrix> = HashMap::new();
    for &i in pages {
        let id = ids[i];
        materialise(tx, id)?;
        let g = st::geometry(tx, id);
        let (w, h) = if g.rotate % 180 == 0 { (width, height) } else { (height, width) };
        let (cx, cy) = ((g.crop.x0 + g.crop.x1) / 2.0, (g.crop.y0 + g.crop.y1) / 2.0);
        let new = if scale_content {
            let k = (w / g.crop.width()).min(h / g.crop.height());
            let m = Matrix::translate(-cx, -cy).then(&Matrix::scale(k, k)).then(&Matrix::translate(w / 2.0, h / 2.0));
            transform_page(tx, id, &m, &g.crop)?;
            moved.insert(id, m);
            Rect::new(0.0, 0.0, w, h)
        } else {
            Rect::new(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0)
        };
        let d = tx.dict_mut(id)?;
        d.set("MediaBox", st::rect_object(&new));
        d.set("CropBox", st::rect_object(&new));
        for k in ["TrimBox", "BleedBox", "ArtBox"] {
            d.remove(k.as_bytes());
        }
    }
    move_destinations(tx, &moved)
}

/// Applies `m` to a page's content and annotations. Content outside `clip` stays hidden.
fn transform_page(tx: &mut Tx, page: ObjectId, m: &Matrix, clip: &Rect) -> Result<()> {
    let old = content_streams(tx, page);
    let all: Vec<u8> = old.iter().flat_map(|id| [stream_data(tx, *id), vec![b'\n']].concat()).collect();
    let (missing, open) = lexer::balance(&all);
    let v = m.0;
    let mut head = format!(
        "q {:.6} {:.6} {:.6} {:.6} {:.4} {:.4} cm {:.4} {:.4} {:.4} {:.4} re W n\n",
        v[0], v[1], v[2], v[3], v[4], v[5], clip.x0, clip.y0, clip.width(), clip.height()
    );
    // Stray Q operators must not undo our matrix.
    head.push_str(&"q\n".repeat(missing));
    let head = tx.add(compressed(Dictionary::new(), head.into_bytes()));
    let tail = tx.add(Stream::new(Dictionary::new(), "\nQ".repeat(1 + open).into_bytes()));
    let mut contents = vec![head];
    contents.extend(old);
    contents.push(tail);
    tx.dict_mut(page)?.set("Contents", refs(&contents));

    let k = (v[0] * v[3] - v[1] * v[2]).abs().sqrt();
    for a in annots(tx, page) {
        let Ok(id) = a.as_reference() else { continue };
        let Ok(mut d) = tx.get_dictionary(id).cloned() else { continue };
        let points = |tx: &Tx, o: &Object| -> Object {
            let n = st::numbers(tx, o);
            n.chunks_exact(2).flat_map(|p| m.apply([p[0], p[1]])).map(st::real).collect::<Vec<_>>().into()
        };
        if let Some(r) = st::rect(tx, &d, "Rect") {
            d.set("Rect", st::rect_object(&m.apply_rect(&r)));
        }
        for key in ["QuadPoints", "Vertices", "L", "CL"] {
            if let Some(o) = st::get(tx, &d, key).cloned() {
                d.set(key, points(tx, &o));
            }
        }
        if let Some(lines) = st::array(tx, &d, "InkList").cloned() {
            d.set("InkList", lines.iter().map(|l| points(tx, l)).collect::<Vec<_>>());
        }
        if let Some(o) = st::get(tx, &d, "RD") {
            let n: Vec<Object> = st::numbers(tx, o).iter().map(|v| st::real(v * k)).collect();
            d.set("RD", n);
        }
        if let Some(mut bs) = st::dict(tx, &d, "BS").cloned() {
            if let Some(w) = st::num(tx, &bs, "W") {
                bs.set("W", st::real(w * k));
                d.set("BS", bs);
            }
        }
        tx.set(id, d);
    }
    Ok(())
}

/// Bookmarks and links store positions on the page they lead to.
fn move_destinations(tx: &mut Tx, moved: &HashMap<ObjectId, Matrix>) -> Result<()> {
    if moved.is_empty() {
        return Ok(());
    }
    let page_of = |o: &Object| match o {
        Object::Array(a) => match a.as_slice() {
            [Object::Reference(p), Object::Name(_), _, ..] => moved.get(p).copied(),
            _ => None,
        },
        _ => None,
    };
    let touched: Vec<ObjectId> =
        tx.objects.iter().filter(|(_, o)| crate::util::any(o, &|o| page_of(o).is_some())).map(|(id, _)| *id).collect();
    for id in touched {
        walk_mut(tx.get_mut(id)?, &mut |o| {
            let Some(m) = page_of(o) else { return };
            let Object::Array(a) = o else { return };
            let kind = a[1].as_name().map(<[u8]>::to_vec).unwrap_or_default();
            // Which entries are x and which are y coordinates.
            let axes: &[(usize, usize)] = match kind.as_slice() {
                b"XYZ" => &[(2, 0), (3, 1)],
                b"FitH" | b"FitBH" => &[(2, 1)],
                b"FitV" | b"FitBV" => &[(2, 0)],
                b"FitR" => &[(2, 0), (3, 1), (4, 0), (5, 1)],
                _ => &[],
            };
            for &(i, axis) in axes {
                if let Some(v) = a.get(i).and_then(st::number) {
                    let mut p = [0.0; 2];
                    p[axis] = v;
                    a[i] = st::real(m.apply(p)[axis]);
                }
            }
        });
    }
    Ok(())
}
