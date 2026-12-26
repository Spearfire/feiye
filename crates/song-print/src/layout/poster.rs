//! One page across several sheets.

use super::*;

pub(super) struct Poster {
    pub scale: f64,
    pub overlap: f64,
    pub cut_marks: bool,
    pub labels: bool,
    pub only_large: bool,
}

/// Height kept free for the label.
const STRIP: f64 = 12.0;
const MARK_WIDTH: f64 = 0.25;
const MARK_ARM: f64 = 8.0;

/// Tiles needed to cover `len` with tiles of `tile` that share `overlap`.
fn tiles(len: f64, tile: f64, overlap: f64) -> usize {
    if len <= tile + EPS {
        return 1;
    }
    // The tolerance keeps exact fits (A3 on two A4) from needing an extra sheet.
    ((len - overlap) / (tile - overlap) - 1e-4).ceil().max(1.0) as usize
}

impl Maker<'_> {
    pub(super) fn poster(&self, pages: &[usize], p: &Poster) -> Result<Vec<Side>> {
        let paper = self.paper()?;
        let sheets = self.sheets(&paper)?;
        let mut sides = Vec::new();
        for &page in pages {
            let (w, h) = self.cx.pages[page];
            // Compared with the whole paper: A4 on A4 is not "large" just because of the margins.
            let large = w.min(h) > paper.width + 1.0 || w.max(h) > paper.height + 1.0;
            if p.only_large && !large {
                sides.push(self.single(page, &sheets, SizeMode::Shrink, 1.0));
                continue;
            }
            let grid = |s: &Sheet| {
                let mut tile = s.area;
                if p.labels {
                    tile.y0 += STRIP;
                }
                let overlap = p.overlap.min(tile.width().min(tile.height()) * 0.45);
                let n = (tiles(w * p.scale, tile.width(), overlap), tiles(h * p.scale, tile.height(), overlap));
                (tile, overlap, n)
            };
            let count = |s: &Sheet| {
                let (.., (c, r)) = grid(s);
                // Same number of sheets: turn the paper like the page.
                (c.saturating_mul(r), s.media.landscape != (w > h))
            };
            let sheet = sheets.iter().min_by_key(|s| count(s)).expect("at least one orientation");
            check_count(sides.len().saturating_add(count(sheet).0))?;
            self.tile(page, p, sheet, grid(sheet), &mut sides);
        }
        Ok(sides)
    }

    fn tile(&self, page: usize, p: &Poster, sheet: &Sheet, (tile, overlap, (cols, rows)): (Rect, f64, (usize, usize)), sides: &mut Vec<Side>) {
        let size = self.cx.pages[page];
        let (w, h) = (size.0 * p.scale, size.1 * p.scale);
        let step = (tile.width() - overlap, tile.height() - overlap);
        // Spare room is split evenly around the poster.
        let spare = |n: usize, step: f64, len: f64| if self.s.center { (n as f64 * step + overlap - len) / 2.0 } else { 0.0 };
        let (mx, my) = (spare(cols, step.0, w), spare(rows, step.1, h));
        for r in 0..rows {
            for c in 0..cols {
                let x0 = tile.x0 + mx - c as f64 * step.0;
                let y1 = tile.y1 - my + r as f64 * step.1;
                let item = Placed { page, turns: 0, scale: p.scale, rect: Rect::new(x0, y1 - h, x0 + w, y1), clip: tile };
                let mut marks = vec![];
                if p.cut_marks && cols * rows > 1 {
                    cut_marks(&tile, overlap / 2.0, (c, cols), (r, rows), &mut marks);
                }
                if p.labels {
                    let text = format!("{}   Page {} ({},{})   {}", self.cx.title, page + 1, r + 1, c + 1, self.cx.date);
                    marks.push(Mark::Label { at: [tile.x0, sheet.area.y0 + 3.0], size: 7.0, text });
                }
                sides.push(sheet.side(vec![item], marks));
            }
        }
    }
}

/// Small crosses where the cut lines of neighbouring sheets meet: halfway into the overlap.
fn cut_marks(t: &Rect, half: f64, (c, cols): (usize, usize), (r, rows): (usize, usize), out: &mut Vec<Mark>) {
    let inset = |shared: bool| if shared { half } else { 0.0 };
    let xs = [(t.x0 + inset(c > 0), 1.0), (t.x1 - inset(c + 1 < cols), -1.0)];
    let ys = [(t.y0 + inset(r + 1 < rows), 1.0), (t.y1 - inset(r > 0), -1.0)];
    for (x, dx) in xs {
        for (y, dy) in ys {
            let edge_x = if dx > 0.0 { t.x0 } else { t.x1 };
            let edge_y = if dy > 0.0 { t.y0 } else { t.y1 };
            out.push(Mark::Line { from: [edge_x, y], to: [x + dx * MARK_ARM, y], width: MARK_WIDTH });
            out.push(Mark::Line { from: [x, edge_y], to: [x, y + dy * MARK_ARM], width: MARK_WIDTH });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tile_counts() {
        assert_eq!(tiles(842.0, 595.0, 0.0), 2);
        assert_eq!(tiles(1190.0, 595.0, 0.0), 2, "exact fit");
        assert_eq!(tiles(1190.0, 595.0, 10.0), 3);
        assert_eq!(tiles(500.0, 595.0, 10.0), 1);
    }
}
