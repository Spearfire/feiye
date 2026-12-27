//! Picture-level comparison for drawings and scans.

use super::{Change, Kind, Side};
use crate::encode;
use feiye_core::{Matrix, PageGeometry, Rect, Result};
use feiye_render::{RenderDoc, RenderOptions};

const THUMB: usize = 24;
/// Side of the squares differences are collected in, in pixels at [`scale`].
const CELL: usize = 6;
/// Difference in brightness that counts, out of 255.
const THRESHOLD: i32 = 40;

/// A tiny gray picture of the page for finding its counterpart.
pub fn thumbnail(view: &RenderDoc, page: usize) -> Result<Vec<u8>> {
    let (w, h) = view.page_size(page)?;
    let scale = (THUMB * 4) as f64 / w.max(h);
    let bmp = view.render(page, &RenderOptions { scale, ..Default::default() })?;
    let (w, h) = (bmp.width, bmp.height);
    let gray = encode::rgba_to_gray(bmp.data);
    let Some(img) = image::GrayImage::from_raw(w, h, gray) else { return Ok(vec![255; THUMB * THUMB]) };
    Ok(image::imageops::resize(&img, THUMB as u32, THUMB as u32, image::imageops::FilterType::Triangle).into_raw())
}

/// 1 for equal pages; weighted by how much ink there is, since most of any page is white.
pub fn likeness(a: &[u8], b: &[u8]) -> f64 {
    let (mut diff, mut ink) = (0u64, 0u64);
    for (x, y) in a.iter().zip(b) {
        diff += x.abs_diff(*y) as u64;
        ink += 255 - (*x).min(*y) as u64;
    }
    if ink == 0 {
        1.0
    } else {
        1.0 - diff as f64 / ink as f64
    }
}

/// About 110 dpi, less for posters.
fn scale(a: (f64, f64), b: (f64, f64)) -> f64 {
    let side = a.0.max(a.1).max(b.0).max(b.1);
    (3000.0 / side).min(1.5)
}

struct Page {
    w: usize,
    h: usize,
    /// RGB.
    data: Vec<u8>,
}

impl Page {
    fn load(view: &RenderDoc, page: usize, scale: f64) -> Result<Page> {
        let b = view.render(page, &RenderOptions { scale, ..Default::default() })?;
        Ok(Page { w: b.width as usize, h: b.height as usize, data: encode::rgba_to_rgb(b.data) })
    }
    /// White outside the page.
    fn at(&self, x: usize, y: usize) -> [i32; 3] {
        if x >= self.w || y >= self.h {
            return [255; 3];
        }
        let i = (y * self.w + x) * 3;
        [self.data[i] as i32, self.data[i + 1] as i32, self.data[i + 2] as i32]
    }
}

fn distance(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).max().unwrap_or(0)
}

/// `p` at (x, y) has no similar pixel within one pixel in `q`. Tolerates edges that are
/// smoothed differently because something moved by a fraction of a pixel.
fn differs(p: &Page, q: &Page, x: usize, y: usize) -> bool {
    let c = p.at(x, y);
    if distance(c, q.at(x, y)) <= THRESHOLD {
        return false;
    }
    let near =
        |dx: usize, dy: usize| distance(c, q.at((x + dx).wrapping_sub(1), (y + dy).wrapping_sub(1))) <= THRESHOLD;
    !(0..3).any(|dy| (0..3).any(|dx| near(dx, dy)))
}

pub fn diff(a: &Side, b: &Side, pa: usize, pb: usize) -> Result<Vec<Change>> {
    let s = scale(a.view.page_size(pa)?, b.view.page_size(pb)?);
    let (ia, ib) = (Page::load(a.view, pa, s)?, Page::load(b.view, pb, s)?);
    if ia.w == ib.w && ia.h == ib.h && ia.data == ib.data {
        return Ok(vec![]);
    }
    let (w, h) = (ia.w.max(ib.w), ia.h.max(ib.h));
    let (cw, ch) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut cells = vec![false; cw * ch];
    for y in 0..h {
        for x in 0..w {
            let c = y / CELL * cw + x / CELL;
            if !cells[c] && (differs(&ia, &ib, x, y) || differs(&ib, &ia, x, y)) {
                cells[c] = true;
            }
        }
    }
    let mut out = vec![];
    for r in regions(&cells, cw, ch) {
        let px = (r.0 * CELL, r.1 * CELL, ((r.2 + 1) * CELL).min(w), ((r.3 + 1) * CELL).min(h));
        let kind = match (is_blank(&ia, px), is_blank(&ib, px)) {
            (true, false) => Kind::Added,
            (false, true) => Kind::Removed,
            _ => Kind::Changed,
        };
        // Same place on both sides, so the reader can look at what is or is not there.
        let on = |i: &Page, g: &PageGeometry| to_page(i, g, s, px).into_iter().collect::<Vec<_>>();
        out.push(Change {
            kind,
            a_rects: on(&ia, &a.geometry[pa]),
            b_rects: on(&ib, &b.geometry[pb]),
            a_text: None,
            b_text: None,
        });
    }
    Ok(out)
}

fn is_blank(p: &Page, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> bool {
    let first = p.at(x0, y0);
    (y0..y1).all(|y| (x0..x1).all(|x| distance(first, p.at(x, y)) < 12))
}

fn to_page(p: &Page, g: &PageGeometry, scale: f64, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> Option<Rect> {
    let (x1, y1) = (x1.min(p.w), y1.min(p.h));
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let pixels = Matrix([1.0 / scale, 0.0, 0.0, -1.0 / scale, 0.0, g.height]).then(&g.from_display());
    Some(pixels.apply_rect(&Rect::new(x0 as f64, y0 as f64, x1 as f64, y1 as f64)))
}

/// Bounding boxes of marked cells that touch or almost touch, in reading order.
fn regions(cells: &[bool], w: usize, h: usize) -> Vec<(usize, usize, usize, usize)> {
    /// Cells this close belong together: letters of a word, words of a line.
    const REACH: isize = 2;
    let mut seen = vec![false; cells.len()];
    let mut out: Vec<(usize, usize, usize, usize)> = vec![];
    for start in 0..cells.len() {
        if !cells[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut r = (w, h, 0, 0);
        while let Some(c) = stack.pop() {
            let (x, y) = (c % w, c / w);
            r = (r.0.min(x), r.1.min(y), r.2.max(x), r.3.max(y));
            for dy in -1..=1isize {
                for dx in -REACH..=REACH {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                        continue;
                    }
                    let n = ny as usize * w + nx as usize;
                    if cells[n] && !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        out.push(r);
    }
    // Boxes of separate shapes can still overlap; one frame per spot is enough.
    let mut merged = true;
    while merged && out.len() < 2000 {
        merged = false;
        let mut i = 0;
        while i < out.len() {
            let hit = (i + 1..out.len()).find(|&j| {
                out[i].0 <= out[j].2 && out[j].0 <= out[i].2 && out[i].1 <= out[j].3 && out[j].1 <= out[i].3
            });
            if let Some(j) = hit {
                let o = out.remove(j);
                out[i] = (out[i].0.min(o.0), out[i].1.min(o.1), out[i].2.max(o.2), out[i].3.max(o.3));
                merged = true;
            } else {
                i += 1;
            }
        }
    }
    out.sort_by_key(|r| (r.1, r.0));
    out
}
