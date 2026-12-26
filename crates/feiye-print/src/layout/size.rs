//! One page per sheet.

use super::*;

impl Maker<'_> {
    pub(super) fn size(&self, pages: &[usize], mode: SizeMode, custom_scale: f64, paper_from_pdf: bool) -> Result<Vec<Side>> {
        let paper = self.paper()?;
        let chosen = self.sheets(&paper)?;
        let mut sides: Vec<Side> = Vec::with_capacity(pages.len());
        for &page in pages {
            let size = self.cx.pages[page];
            let side = if paper_from_pdf {
                // A real printer needs a paper it knows; a file can have exactly the page's size.
                let file = self.s.printer == crate::PDF_PRINTER;
                let own = feiye_platform::paper_by_size(self.cx.papers, size.0, size.1).filter(|_| !file).cloned();
                self.single(page, &self.either_way(&own.unwrap_or_else(|| custom(size.0, size.1)))?, mode, custom_scale)
            } else {
                self.single(page, &chosen, mode, custom_scale)
            };
            // Front and back are the same piece of paper.
            let same = |a: &Media, b: &Media| a.paper == b.paper && a.width == b.width && a.height == b.height;
            if self.s.duplex != Duplex::Off && sides.len() % 2 == 1 && !same(&sides[sides.len() - 1].media, &side.media) {
                sides.push(Side::blank(&sides[sides.len() - 1]));
            }
            sides.push(side);
        }
        Ok(sides)
    }

    /// Puts one page on whichever of the allowed sheets shows it best.
    pub(super) fn single(&self, page: usize, sheets: &[Sheet], mode: SizeMode, custom_scale: f64) -> Side {
        let size = self.cx.pages[page];
        let turned = (size.1, size.0);
        let cover = |size: (f64, f64), sheet: &Sheet| (sheet.size.0 / size.0).max(sheet.size.1 / size.1);
        let wanted = |fit: f64| match mode {
            SizeMode::Fit | SizeMode::Fill => fit,
            SizeMode::Shrink => fit.min(1.0),
            SizeMode::Actual => 1.0,
            SizeMode::Custom => custom_scale,
        };
        // How much of the wanted scale is visible: cropping counts as badly as shrinking.
        let quality = |size: (f64, f64), sheet: &Sheet| {
            let f = fit(size, &sheet.area);
            wanted(f).min(f)
        };
        let better = |a: f64, b: f64| a > b * (1.0 + EPS);
        let sheet = match sheets {
            [portrait, landscape] => {
                let (p, l) = (quality(size, portrait), quality(size, landscape));
                if better(l, p) || (!better(p, l) && size.0 > size.1) { landscape } else { portrait }
            }
            _ => &sheets[0],
        };
        let turn = self.s.auto_rotate && better(quality(turned, sheet), quality(size, sheet));
        let size = if turn { turned } else { size };
        let fill = mode == SizeMode::Fill;
        let scale = if fill { cover(size, sheet) } else { wanted(fit(size, &sheet.area)) };
        let (w, h) = (size.0 * scale, size.1 * scale);
        let a = &sheet.area;
        let (x, y) = if fill {
            ((sheet.size.0 - w) / 2.0, (sheet.size.1 - h) / 2.0)
        } else if self.s.center {
            // The middle of the paper looks right; stay clear of the unprintable edge when there is room.
            let mid = |len: f64, full: f64, lo: f64, hi: f64| {
                let v = (full - len) / 2.0;
                if len <= hi - lo + EPS { v.min(hi - len).max(lo) } else { v }
            };
            (mid(w, sheet.size.0, a.x0, a.x1), mid(h, sheet.size.1, a.y0, a.y1))
        } else {
            (a.x0, a.y1 - h)
        };
        let item = Placed { page, turns: turn as u8, scale, rect: Rect::new(x, y, x + w, y + h), clip: *a };
        sheet.side(vec![item], vec![])
    }
}
