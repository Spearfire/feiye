use core_engine::Rect;

/// A gray picture of part of a page, one byte per pixel, the first row at the top.
pub struct Picture<'a> {
    pub width: usize,
    pub height: usize,
    pub gray: &'a [u8],
    /// Pixels per point.
    pub scale: f64,
}

/// A printed line to write on, in pixels: where it starts and ends, and its upper edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
}

const SMALLEST: f64 = 5.0;
/// Strong borders first, so that smudges in a scan are not taken for a border; faint gray ones after that.
const CONTRASTS: [u8; 2] = [90, 26];

struct Region {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
    count: usize,
}

impl Picture<'_> {
    fn at(&self, x: usize, y: usize) -> u8 {
        self.gray[y * self.width + x]
    }
    fn paper(&self) -> u8 {
        let mut seen = [0usize; 256];
        self.gray.iter().for_each(|v| seen[*v as usize] += 1);
        (0..=255u8).rev().max_by_key(|v| seen[*v as usize]).unwrap_or(255)
    }

    /// The inside of the printed box or circle around a pixel, in pixels.
    pub fn box_around(&self, x: f64, y: f64) -> Option<Rect> {
        let paper = self.paper();
        CONTRASTS.iter().find_map(|c| {
            let dark = paper.saturating_sub(*c);
            let seed = self.light_near(x, y, dark)?;
            let r = self.fill(seed, dark)?;
            let (w, h) = (r.x1 - r.x0 + 1, r.y1 - r.y0 + 1);
            let small = SMALLEST * self.scale;
            let round = || {
                let share = r.count as f64 / (w * h) as f64;
                (w as f64 / h as f64 - 1.0).abs() < 0.1 && (0.7..0.86).contains(&share)
            };
            if (w as f64) < small || (h as f64) < small || !(self.walled(&r, dark) || round()) {
                return None;
            }
            Some(self.exact(&r, paper))
        })
    }

    fn light_near(&self, x: f64, y: f64, dark: u8) -> Option<(usize, usize)> {
        let reach = (1.5 * self.scale) as i64;
        let near = (-reach..=reach).flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)));
        near.filter_map(|(dx, dy)| {
            let (px, py) = (x as i64 + dx, y as i64 + dy);
            let inside = px >= 0 && py >= 0 && (px as usize) < self.width && (py as usize) < self.height;
            (inside && self.at(px as usize, py as usize) > dark).then_some((dx * dx + dy * dy, (px as usize, py as usize)))
        })
        .min()
        .map(|n| n.1)
    }

    /// Spreads over the paper from one pixel. Nothing when it reaches the edge of the picture.
    fn fill(&self, seed: (usize, usize), dark: u8) -> Option<Region> {
        let mut seen = vec![false; self.gray.len()];
        let mut stack = vec![seed];
        seen[seed.1 * self.width + seed.0] = true;
        let mut r = Region { x0: seed.0, x1: seed.0, y0: seed.1, y1: seed.1, count: 0 };
        while let Some((x, y)) = stack.pop() {
            if x == 0 || y == 0 || x + 1 == self.width || y + 1 == self.height {
                return None;
            }
            r = Region { x0: r.x0.min(x), x1: r.x1.max(x), y0: r.y0.min(y), y1: r.y1.max(y), count: r.count + 1 };
            for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                let i = ny * self.width + nx;
                if !seen[i] && self.gray[i] > dark {
                    seen[i] = true;
                    stack.push((nx, ny));
                }
            }
        }
        Some(r)
    }

    /// Whether there is a straight border along all four sides. Corners may be rounded.
    fn walled(&self, r: &Region, dark: u8) -> bool {
        let thick = (self.scale / 2.0).ceil() as usize;
        let side = |from: usize, to: usize, hit: &dyn Fn(usize, usize) -> bool| {
            let skip = (to - from) / 8;
            let all = from + skip..=to - skip;
            let n = all.clone().count();
            all.filter(|i| (0..=thick).any(|d| hit(*i, d))).count() * 10 >= n * 9
        };
        side(r.y0, r.y1, &|y, d| r.x0 > d && self.at(r.x0 - 1 - d, y) <= dark)
            && side(r.y0, r.y1, &|y, d| r.x1 + 1 + d < self.width && self.at(r.x1 + 1 + d, y) <= dark)
            && side(r.x0, r.x1, &|x, d| r.y0 > d && self.at(x, r.y0 - 1 - d) <= dark)
            && side(r.x0, r.x1, &|x, d| r.y1 + 1 + d < self.height && self.at(x, r.y1 + 1 + d) <= dark)
    }

    /// Where the border begins to a fraction of a pixel, read from how much paper the pixels on the edge still show.
    fn exact(&self, r: &Region, paper: u8) -> Rect {
        let (mx, my) = ((r.x1 - r.x0) / 4, (r.y1 - r.y0) / 4);
        let rows = r.y0 + my..=r.y1 - my;
        let columns = r.x0 + mx..=r.x1 - mx;
        let left = middle(rows.clone().map(|y| self.paper_left(paper, |d| self.at(r.x0 + 1 - d.min(r.x0 + 1), y))));
        let right = middle(rows.map(|y| self.paper_left(paper, |d| self.at((r.x1 + d - 1).min(self.width - 1), y))));
        let top = middle(columns.clone().map(|x| self.paper_left(paper, |d| self.at(x, r.y0 + 1 - d.min(r.y0 + 1)))));
        let bottom = middle(columns.map(|x| self.paper_left(paper, |d| self.at(x, (r.y1 + d - 1).min(self.height - 1)))));
        Rect::new(
            r.x0 as f64 + 2.0 - left,
            r.y0 as f64 + 2.0 - top,
            r.x1 as f64 - 1.0 + right,
            r.y1 as f64 - 1.0 + bottom,
        )
    }
    /// How far the paper goes, walking outwards from the second pixel inside a border until the darkest one.
    fn paper_left(&self, paper: u8, pixel: impl Fn(usize) -> u8) -> f64 {
        let line: Vec<f64> = (0..5).map(|d| pixel(d) as f64).collect();
        let darkest = line[2..].iter().copied().fold(f64::MAX, f64::min);
        let end = line.iter().position(|v| *v <= darkest + 2.0).unwrap_or(2);
        let range = (paper as f64 - darkest).max(1.0);
        line[..end].iter().map(|v| ((v - darkest) / range).clamp(0.0, 1.0)).sum()
    }

    /// The closest line to write on below a pixel, solid or dotted.
    pub fn rule_below(&self, x: f64, y: f64, reach: f64) -> Option<Rule> {
        let paper = self.paper();
        let (x, up) = (x as usize, (2.0 * self.scale) as usize);
        let (from, to) = ((y as usize).saturating_sub(up), ((y + reach * self.scale) as usize).min(self.height.saturating_sub(1)));
        CONTRASTS.iter().find_map(|c| {
            let dark = paper.saturating_sub(*c);
            (from..to).find_map(|row| self.rule_at(x, row, dark, paper))
        })
    }
    fn rule_at(&self, x: usize, row: usize, dark: u8, paper: u8) -> Option<Rule> {
        let gap = (4.0 * self.scale) as usize;
        let reach = |step: &dyn Fn(usize) -> Option<usize>| {
            let (mut at, mut last, mut hits, mut blank) = (Some(x), None, 0, 0);
            while let Some(p) = at.filter(|_| blank <= gap) {
                if self.at(p, row) <= dark {
                    (last, hits, blank) = (Some(p), hits + 1, 0);
                } else {
                    blank += 1;
                }
                at = step(p);
            }
            (last, hits)
        };
        if x >= self.width {
            return None;
        }
        let (x0, before) = reach(&|p| p.checked_sub(1));
        let (x1, after) = reach(&|p| Some(p + 1).filter(|p| *p < self.width));
        let (x0, x1) = (x0.or(x1)?, x1.or(x0)?);
        let long = x1 - x0 + 1;
        let share = (before + after) as f64 / long as f64;
        if (long as f64) < 24.0 * self.scale || share < 0.12 {
            return None;
        }
        // Letters reach above and below any row they cross; a line has paper right next to it.
        let clear = |y: Option<usize>| {
            y.filter(|y| *y < self.height).is_none_or(|y| (x0..=x1).filter(|x| self.at(*x, y) <= dark).count() * 20 <= long)
        };
        let thick = (2.0 * self.scale) as usize;
        let next = (1..=thick + 1).find(|d| clear(Some(row + d)))?;
        if !clear(row.checked_sub(1)) || !clear(Some(row + next + 1)) || !clear(row.checked_sub(3)) {
            return None;
        }
        let edge = middle((x0..=x1).filter(|x| self.at(*x, row) <= dark).map(|x| {
            self.paper_left(paper, |d| self.at(x, (row + d).saturating_sub(2)))
        }));
        Some(Rule { x0: x0 as f64, x1: x1 as f64 + 1.0, y: row as f64 - 2.0 + edge })
    }
}

fn middle(v: impl Iterator<Item = f64>) -> f64 {
    let mut v: Vec<f64> = v.collect();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: f64 = 4.0;

    struct Sheet {
        w: usize,
        h: usize,
        ink: Vec<f64>,
    }
    impl Sheet {
        fn new(w: usize, h: usize) -> Sheet {
            Sheet { w, h, ink: vec![0.0; w * h] }
        }
        /// Inks a rectangle given in points, sharing out the pixels it only partly covers.
        fn bar(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
            for y in 0..self.h {
                for x in 0..self.w {
                    let over = |a: f64, b: f64, p: usize| ((b * S).min(p as f64 + 1.0) - (a * S).max(p as f64)).max(0.0);
                    let i = y * self.w + x;
                    self.ink[i] = (self.ink[i] + over(x0, x1, x) * over(y0, y1, y)).min(1.0);
                }
            }
        }
        fn frame(&mut self, r: [f64; 4], t: f64) {
            self.bar(r[0] - t, r[1] - t, r[2] + t, r[1]);
            self.bar(r[0] - t, r[3], r[2] + t, r[3] + t);
            self.bar(r[0] - t, r[1], r[0], r[3]);
            self.bar(r[2], r[1], r[2] + t, r[3]);
        }
        fn look<T>(&self, shade: f64, f: impl Fn(&Picture) -> T) -> T {
            let gray: Vec<u8> = self.ink.iter().map(|v| (255.0 - v * shade).round() as u8).collect();
            f(&Picture { width: self.w, height: self.h, gray: &gray, scale: S })
        }
    }

    #[test]
    fn boxes_are_found_to_a_hundredth_of_a_point() {
        for shade in [255.0, 40.0] {
            for shift in [0.0, 0.05, 0.13, 0.2, 0.31] {
                for thick in [0.5, 1.0, 1.7] {
                    let want = [20.0 + shift, 15.0 + shift * 2.0, 32.0 + shift, 26.0 + shift * 3.0];
                    let mut s = Sheet::new(240, 200);
                    s.frame(want, thick);
                    let got = s.look(shade, |p| p.box_around(24.0 * S, 22.0 * S)).expect("a box");
                    for (g, w) in [got.x0, got.y0, got.x1, got.y1].iter().zip(want) {
                        assert!((g / S - w).abs() < 0.02, "{thick} thick, {shift} off: {g} is not {w}");
                    }
                }
            }
        }
    }

    #[test]
    fn open_paper_gaps_and_letters_are_not_boxes() {
        let mut s = Sheet::new(240, 200);
        assert!(s.look(255.0, |p| p.box_around(100.0, 100.0)).is_none());
        s.frame([20.0, 15.0, 32.0, 26.0], 1.0);
        s.ink[20 * 4 * 240..].iter_mut().take(5 * 240).for_each(|v| *v = 0.0);
        assert!(s.look(255.0, |p| p.box_around(24.0 * S, 17.0 * S)).is_none());
        let mut s = Sheet::new(240, 200);
        s.frame([20.0, 15.0, 24.0, 19.5], 1.0);
        assert!(s.look(255.0, |p| p.box_around(22.0 * S, 17.0 * S)).is_none());
    }

    #[test]
    fn lines_to_write_on_are_found_and_text_is_not() {
        let mut s = Sheet::new(400, 200);
        s.bar(10.0, 30.1, 90.0, 30.6);
        let r = s.look(255.0, |p| p.rule_below(50.0 * S, 22.0 * S, 14.0)).expect("a line");
        assert!((r.y / S - 30.1).abs() < 0.03 && (r.x0 / S - 10.0).abs() < 0.3 && (r.x1 / S - 90.0).abs() < 0.3, "{r:?}");
        assert!(s.look(255.0, |p| p.rule_below(50.0 * S, 10.0 * S, 14.0)).is_none(), "out of reach");
        let mut s = Sheet::new(400, 200);
        (0..30).for_each(|i| s.bar(10.0 + f64::from(i) * 2.5, 30.0, 10.8 + f64::from(i) * 2.5, 30.8));
        assert!(s.look(255.0, |p| p.rule_below(50.0 * S, 22.0 * S, 14.0)).is_some(), "dots");
        let mut s = Sheet::new(400, 200);
        (0..16).for_each(|i| s.bar(10.0 + f64::from(i) * 5.0, 25.0, 11.0 + f64::from(i) * 5.0, 33.0));
        assert!(s.look(255.0, |p| p.rule_below(50.0 * S, 22.0 * S, 14.0)).is_none(), "letters");
    }
}
