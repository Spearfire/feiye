use crate::ink::Effects;
use crate::layout::{plan, Context, Placed, Plan};
use crate::settings::{Content, PrintSettings};
use crate::{annotation_filter, impose};
use core_engine::{Error, Rect, Result};
use document_engine::WorkingDoc;
use platform_engine::{Duplex, Media, PrintSource};
use render_engine::{Bitmap, Engine, RenderDoc, RenderOptions, Tile};
use std::sync::Arc;

const DETAIL_DPI: f64 = 150.0;
const BAND_PIXELS: usize = 16_000_000;
const MAX_PAGE_SIDE: f64 = 200_000.0;

#[derive(Clone)]
pub struct Document {
    pub engine: Arc<Engine>,
    pub view: Arc<RenderDoc>,
    pub bytes: Arc<Vec<u8>>,
}

impl Document {
    pub fn filtered(&self, mode: Content) -> Result<Document> {
        let bytes = Arc::new(annotation_filter::filter(&self.bytes, mode)?);
        let view = Arc::new(self.engine.open(bytes.clone(), None)?);
        Ok(Document { engine: self.engine.clone(), view, bytes })
    }
}

pub struct Preview {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub struct Job {
    pub plan: Plan,
    pub settings: PrintSettings,
    pub(crate) doc: Document,
    pub(crate) effects: Effects,
    marks: Option<RenderDoc>,
}

impl Job {
    pub fn new(doc: Document, settings: PrintSettings, cx: &Context) -> Result<Job> {
        let plan = plan(&settings, cx)?;
        let marks = if plan.sides.iter().any(|s| !s.marks.is_empty()) {
            Some(doc.engine.open(impose::marks_only(&plan)?, None)?)
        } else {
            None
        };
        Ok(Job { effects: Effects::new(&settings), plan, settings, doc, marks })
    }

    fn safe_dpi(&self, side: usize, dpi: f64) -> f64 {
        let s = &self.plan.sides[side];
        let (w, h) = s.size();
        let longest = s.items.iter().map(|i| i.rect.width().max(i.rect.height())).fold(w.max(h), f64::max);
        dpi.clamp(10.0, 4800.0).min(MAX_PAGE_SIDE * 72.0 / longest)
    }

    fn size_px(&self, side: usize, dpi: f64) -> (u32, u32) {
        let (w, h) = self.plan.sides[side].size();
        let px = |v: f64| (v * dpi / 72.0).round().max(1.0) as u32;
        (px(w), px(h))
    }

    fn check(&self, side: usize) -> Result<()> {
        if side < self.plan.sides.len() { Ok(()) } else { Err(Error::NotFound("This print job has no such sheet.".into())) }
    }

    fn draw(&self, side: usize, dpi: f64, y: u32, rows: u32) -> Result<Vec<u8>> {
        self.check(side)?;
        let safe = self.safe_dpi(side, dpi);
        if safe < dpi {
            return self.draw_enlarged(side, dpi, safe, y, rows);
        }
        let (width, height) = self.size_px(side, dpi);
        let halo = self.effects.halo(dpi);
        let (from, to) = (y.saturating_sub(halo), (y + rows + halo).min(height));
        if y >= height || from >= to {
            return Ok(vec![]);
        }
        let mut rgb = self.compose(side, dpi, (width, height), from, to)?;
        self.effects.apply(&mut rgb, width as usize, from, dpi);
        let row = width as usize * 3;
        let end = (y + rows).min(height);
        rgb.truncate((end - from) as usize * row);
        rgb.drain(..(y - from) as usize * row);
        Ok(rgb)
    }

    fn draw_enlarged(&self, side: usize, dpi: f64, safe: f64, y: u32, rows: u32) -> Result<Vec<u8>> {
        let ((w, h), (sw, sh)) = (self.size_px(side, dpi), self.size_px(side, safe));
        let end = (y + rows).min(h);
        if y >= end {
            return Ok(vec![]);
        }
        let map = |v: u32, from: u32, to: u32| ((v as u64 * to as u64 / from as u64) as u32).min(to - 1);
        let (sy, last) = (map(y, h, sh), map(end - 1, h, sh));
        let small = self.draw(side, safe, sy, last - sy + 1)?;
        let mut out = Vec::with_capacity((end - y) as usize * w as usize * 3);
        for row in y..end {
            let at = (map(row, h, sh) - sy) as usize * sw as usize * 3;
            for x in 0..w {
                out.extend_from_slice(&small[at + map(x, w, sw) as usize * 3..][..3]);
            }
        }
        Ok(out)
    }

    fn compose(&self, side: usize, dpi: f64, (width, height): (u32, u32), from: u32, to: u32) -> Result<Vec<u8>> {
        let mut out = vec![255u8; width as usize * (to - from) as usize * 3];
        let s = &self.plan.sides[side];
        for item in &s.items {
            self.page(item, dpi, s.size().1, (width, height), from, to, &mut out)?;
        }
        if let (Some(marks), false) = (&self.marks, s.marks.is_empty()) {
            let tile = Tile { x: 0, y: from as i32, width, height: to - from };
            let o = RenderOptions { scale: dpi / 72.0, tile: Some(tile), transparent: true, ..Default::default() };
            let top = marks.render(side, &o)?;
            for (p, m) in out.chunks_exact_mut(3).zip(top.data.chunks_exact(4)) {
                if m[3] != 0 {
                    let a = m[3] as u32;
                    for i in 0..3 {
                        p[i] = ((m[i] as u32 * a + p[i] as u32 * (255 - a) + 127) / 255) as u8;
                    }
                }
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&self, item: &Placed, dpi: f64, sheet_h: f64, size: (u32, u32), from: u32, to: u32, out: &mut [u8]) -> Result<()> {
        let k = dpi / 72.0;
        let px = |v: f64| (v * k).round() as i32;
        let (left, top) = (px(item.rect.x0), px(sheet_h - item.rect.y1));
        let o = RenderOptions {
            scale: item.scale * k,
            quarter_turns: item.turns,
            printing: true,
            ..Default::default()
        };
        let (pw, ph) = self.doc.view.output_size(item.page, &o)?;
        let x0 = left.max(px(item.clip.x0)).max(0);
        let x1 = (left + pw as i32).min(px(item.clip.x1)).min(size.0 as i32);
        let y0 = top.max(px(sheet_h - item.clip.y1)).max(from as i32);
        let y1 = (top + ph as i32).min(px(sheet_h - item.clip.y0)).min(to as i32);
        if x0 >= x1 || y0 >= y1 {
            return Ok(());
        }
        let tile = Tile { x: x0 - left, y: y0 - top, width: (x1 - x0) as u32, height: (y1 - y0) as u32 };
        let bmp = self.doc.view.render(item.page, &RenderOptions { tile: Some(tile), ..o })?;
        for (i, row) in bmp.data.chunks_exact(bmp.width as usize * 4).enumerate() {
            let at = ((y0 as usize + i - from as usize) * size.0 as usize + x0 as usize) * 3;
            for (d, p) in out[at..].chunks_exact_mut(3).zip(row.chunks_exact(4)) {
                d.copy_from_slice(&p[..3]);
            }
        }
        Ok(())
    }

    pub(crate) fn page_bitmap(&self, item: &Placed, dpi: f64) -> Result<Bitmap> {
        let area = |r: &Rect| r.width().max(1.0) * r.height().max(1.0);
        let k = dpi / 72.0;
        let shrink = ((render_engine::MAX_PIXELS / 2) as f64 / (area(&item.rect) * k * k)).sqrt().min(1.0);
        let o = RenderOptions { scale: item.scale * k * shrink, quarter_turns: item.turns, printing: true, ..Default::default() };
        self.doc.view.render(item.page, &o)
    }

    pub(crate) fn whole(&self, side: usize, dpi: f64, step: &dyn Fn() -> Result<()>) -> Result<(u32, u32, Vec<u8>)> {
        self.check(side)?;
        let (w, h) = self.size_px(side, dpi);
        let rows = (BAND_PIXELS / w as usize).clamp(64, h.max(64) as usize) as u32;
        let mut out = Vec::with_capacity(w as usize * h as usize * 3);
        for y in (0..h).step_by(rows as usize) {
            step()?;
            out.extend_from_slice(&self.draw(side, dpi, y, rows)?);
        }
        Ok((w, h, out))
    }

    pub fn preview(&self, side: usize, width: u32) -> Result<Preview> {
        self.check(side)?;
        let width = width.clamp(16, 4096);
        let (w, h) = self.plan.sides[side].size();
        let dpi = width as f64 * 72.0 / w;
        let k = if self.effects.needs_detail() { (DETAIL_DPI / dpi).ceil().clamp(1.0, 6.0) as u32 } else { 1 };
        let height = (h * dpi / 72.0).round().max(1.0) as u32;
        let (fw, fh, rgb) = self.whole(side, dpi * k as f64, &|| Ok(()))?;
        let mut data = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            for x in 0..width {
                let (mut sum, mut n) = ([0u32; 3], 0);
                for yy in y * k..((y + 1) * k).min(fh) {
                    for xx in x * k..((x + 1) * k).min(fw) {
                        let p = &rgb[(yy as usize * fw as usize + xx as usize) * 3..][..3];
                        (0..3).for_each(|i| sum[i] += p[i] as u32);
                        n += 1;
                    }
                }
                let n = n.max(1);
                data.extend(sum.map(|s| ((s + n / 2) / n) as u8));
                data.push(255);
            }
        }
        Ok(Preview { width, height, data })
    }

    pub fn to_pdf(&self, step: &dyn Fn(usize, usize) -> Result<()>) -> Result<WorkingDoc> {
        impose::build(self, step)
    }

    pub fn scale(&self) -> Option<f64> {
        let first = self.plan.sides.iter().find_map(|s| s.items.first())?;
        Some((first.scale * 1e4).round() / 100.0)
    }
    pub fn duplex(&self) -> Duplex {
        self.plan.duplex
    }
}

pub struct Running<'a> {
    pub job: &'a Job,
    pub progress: &'a (dyn Fn(usize, usize) -> Result<()> + Sync),
}

impl PrintSource for Running<'_> {
    fn sides(&self) -> usize {
        self.job.plan.sides.len()
    }
    fn media(&self, side: usize) -> Media {
        self.job.plan.sides[side].media.clone()
    }
    fn pixels(&self, side: usize, dpi: f64) -> (u32, u32) {
        self.job.size_px(side, dpi)
    }
    fn band(&self, side: usize, dpi: f64, y: u32, rows: u32) -> Result<Vec<u8>> {
        self.job.draw(side, dpi, y, rows)
    }
    fn document(&self) -> Result<Vec<u8>> {
        self.job.to_pdf(&|_, _| Ok(()))?.export(document_engine::SaveStyle::Compact)
    }
    fn progress(&self, done: usize, total: usize) -> Result<()> {
        (self.progress)(done, total)
    }
}
