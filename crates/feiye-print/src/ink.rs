//! Colour effects on finished pixels: save ink, grayscale, pure black and white.
//!
//! All of them give the same result whether a sheet is processed in one piece or in bands,
//! as long as the bands carry [`Effects::halo`] extra rows.

use crate::settings::{ColorMode, PrintSettings, SaveInk};

/// Strokes up to this thickness (points) count as text or line art. Covers headings of about 36 pt bold.
const STROKE: f64 = 5.0;
/// How far (points) a dark area is followed into narrow gaps, such as those between white letters.
const FOLLOW: f64 = 20.0;
/// Radius (points) of the surroundings that decide whether a lone dark spot belongs to a dark area.
const REACH: f64 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkSaver {
    /// Share of the ink that is kept.
    pub keep: f64,
    pub keep_text_dark: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effects {
    pub color: ColorMode,
    pub ink: Option<InkSaver>,
}

fn smooth(lo: f64, hi: f64, v: f64) -> f64 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn luma(p: &[u8]) -> u8 {
    ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114 + 500) / 1000) as u8
}

impl InkSaver {
    pub fn new(level: SaveInk, keep_text_dark: bool) -> Option<InkSaver> {
        let keep = match level {
            SaveInk::Off => return None,
            SaveInk::Low => 0.8,
            SaveInk::Medium => 0.6,
            SaveInk::High => 0.4,
        };
        Some(InkSaver { keep, keep_text_dark })
    }

    /// New value of a colour channel. Barely visible tints vanish completely.
    fn curve(&self) -> [u8; 256] {
        std::array::from_fn(|v| {
            let ink = 1.0 - v as f64 / 255.0;
            (255.0 * (1.0 - self.keep * ink * smooth(0.0, 0.08, ink))).round() as u8
        })
    }

    fn apply(&self, rgb: &mut [u8], width: usize, top: u32, dpi: f64) {
        let curve = self.curve();
        if !self.keep_text_dark {
            rgb.iter_mut().for_each(|c| *c = curve[*c as usize]);
            return;
        }
        // 255 = fully dark text, 0 = lighten completely.
        let keep = text_mask(rgb, width, top, dpi);
        let nearly_black: [f64; 256] = std::array::from_fn(|l| 1.0 - smooth(64.0, 112.0, l as f64));
        for (p, k) in rgb.chunks_exact_mut(3).zip(&keep) {
            let share = *k as f64 / 255.0 * nearly_black[luma(p) as usize];
            for c in p {
                let light = curve[*c as usize] as f64;
                *c = (light + (*c as f64 - light) * share).round() as u8;
            }
        }
    }
}

/// 255 where a pixel may be text or line art, 0 inside dark areas.
///
/// Dark areas are found by thickness and then followed along connected dark pixels, so the black
/// between white letters on a black bar counts as part of the bar. The holes of those letters are
/// not connected; they are recognised by being surrounded by dark area.
fn text_mask(rgb: &[u8], width: usize, top: u32, dpi: f64) -> Vec<u8> {
    let height = rgb.len() / 3 / width.max(1);
    let dark: Vec<u8> = rgb.chunks_exact(3).map(|p| (luma(p) < 112) as u8).collect();
    let mut mask = thick(&dark, width, height, stroke(dpi));

    // The neighbourhood work happens on a grid of about half a point, tied to the sheet so that
    // bands agree with each other.
    let g = Grid::new(dpi);
    let offset = top as usize % g.cell;
    let (cols, rows) = (width.div_ceil(g.cell), (offset + height).div_ceil(g.cell));
    let cell = |x: usize, y: usize| (y + offset) / g.cell * cols + x / g.cell;
    let mut count = vec![0u16; cols * rows];
    let mut area = vec![0u8; cols * rows];
    for y in 0..height {
        for x in 0..width {
            let (at, c) = (y * width + x, cell(x, y));
            count[c] += dark[at] as u16;
            area[c] |= mask[at];
        }
    }
    let half = (g.cell * g.cell).div_ceil(2) as u16;
    for _ in 0..g.follow {
        area = grow(&area, &count, half, cols);
    }
    let share = surroundings(&area, cols, g.reach);
    for y in 0..height {
        for x in 0..width {
            let (m, c) = (&mut mask[y * width + x], cell(x, y));
            *m = if *m != 0 || area[c] != 0 { 0 } else { share[c] };
        }
    }
    mask
}

struct Grid {
    /// Pixels per grid cell side.
    cell: usize,
    /// Cells to follow a dark area along its connections.
    follow: usize,
    /// Radius in cells of the surroundings.
    reach: usize,
}

impl Grid {
    fn new(dpi: f64) -> Grid {
        let cell = ((dpi / 144.0).round() as usize).max(1);
        let cells = |points: f64| (points * dpi / 72.0 / cell as f64).ceil() as usize;
        Grid { cell, follow: cells(FOLLOW), reach: cells(REACH) }
    }
}

/// One step into neighbouring dark cells.
fn grow(area: &[u8], count: &[u16], half: u16, cols: usize) -> Vec<u8> {
    let rows = area.len() / cols;
    let mut out = area.to_vec();
    for y in 0..rows {
        for x in 0..cols {
            let at = y * cols + x;
            if area[at] == 0 && count[at] >= half {
                let near = (x > 0 && area[at - 1] != 0)
                    || (x + 1 < cols && area[at + 1] != 0)
                    || (y > 0 && area[at - cols] != 0)
                    || (y + 1 < rows && area[at + cols] != 0);
                out[at] = near as u8;
            }
        }
    }
    out
}

/// 255 on open paper, falling to 0 where most of the window around a cell is dark area.
fn surroundings(area: &[u8], cols: usize, r: usize) -> Vec<u8> {
    let rows = area.len() / cols;
    let side = 2 * r + 1;
    let weight: Vec<u8> =
        (0..=side * side).map(|n| (255.0 * (1.0 - smooth(0.5, 0.7, n as f64 / (side * side) as f64))) as u8).collect();
    let mut out = vec![0u8; area.len()];
    // Running sums: per column, then along the row.
    let mut column = vec![0usize; cols];
    for y in 0..rows + r {
        if y < rows {
            column.iter_mut().zip(&area[y * cols..]).for_each(|(c, a)| *c += *a as usize);
        }
        if y >= side {
            column.iter_mut().zip(&area[(y - side) * cols..]).for_each(|(c, a)| *c -= *a as usize);
        }
        if y < r {
            continue;
        }
        let line = &mut out[(y - r) * cols..][..cols];
        let mut sum: usize = column[..r.min(cols)].iter().sum();
        for (x, o) in line.iter_mut().enumerate() {
            sum += column.get(x + r).copied().unwrap_or(0);
            if x > r {
                sum -= column[x - r - 1];
            }
            *o = weight[sum];
        }
    }
    out
}

/// Pixels lying in some completely dark square of `size` pixels (a morphological opening).
fn thick(dark: &[u8], width: usize, height: usize, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; dark.len()];
    // 1: bottom-right corners of dark squares, from horizontal then vertical run lengths.
    let mut down = vec![0usize; width];
    for y in 0..height {
        let mut run = 0;
        for x in 0..width {
            run = if dark[y * width + x] != 0 { run + 1 } else { 0 };
            down[x] = if run >= size { down[x] + 1 } else { 0 };
            out[y * width + x] = (down[x] >= size) as u8;
        }
    }
    // 2: grow every corner back into its square.
    let mut up = vec![0usize; width];
    for y in (0..height).rev() {
        let mut run = 0;
        for x in (0..width).rev() {
            let at = y * width + x;
            run = if out[at] != 0 { size } else { run.saturating_sub(1) };
            up[x] = if run > 0 { size } else { up[x].saturating_sub(1) };
            out[at] = (up[x] > 0) as u8;
        }
    }
    out
}

fn stroke(dpi: f64) -> usize {
    ((STROKE * dpi / 72.0).round() as usize).max(2)
}

/// Threshold matrix for black-and-white output: turns shades into regular dots.
const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

impl Effects {
    pub fn new(s: &PrintSettings) -> Effects {
        Effects { color: s.color, ink: InkSaver::new(s.save_ink, s.keep_text_dark) }
    }
    pub fn is_none(&self) -> bool {
        self.color == ColorMode::Color && self.ink.is_none()
    }
    /// Whether the result depends on fine detail, so previews need more pixels than they show.
    pub fn needs_detail(&self) -> bool {
        self.color == ColorMode::Mono || self.ink.is_some_and(|i| i.keep_text_dark)
    }
    /// Rows of context needed above and below a band.
    pub fn halo(&self, dpi: f64) -> u32 {
        if !self.ink.is_some_and(|i| i.keep_text_dark) {
            return 0;
        }
        let g = Grid::new(dpi);
        ((g.follow + g.reach + 3) * g.cell + 2 * stroke(dpi)) as u32
    }
    /// One colour of a drawing. `detail` marks text and thin lines, which may have to stay dark.
    /// `None` for black and white, which needs dots instead of colours.
    pub fn color(&self, rgb: [u8; 3], detail: bool) -> Option<[u8; 3]> {
        let mut out = rgb;
        if let Some(i) = self.ink {
            let curve = i.curve();
            let share = if i.keep_text_dark && detail { 1.0 - smooth(64.0, 112.0, luma(&rgb) as f64) } else { 0.0 };
            out = rgb.map(|c| {
                let light = curve[c as usize] as f64;
                (light + (c as f64 - light) * share).round() as u8
            });
        }
        match self.color {
            ColorMode::Color => Some(out),
            ColorMode::Gray => Some([luma(&out); 3]),
            ColorMode::Mono => None,
        }
    }
    /// `top` is the sheet row of the first pixel row.
    pub fn apply(&self, rgb: &mut [u8], width: usize, top: u32, dpi: f64) {
        if width == 0 {
            return;
        }
        if let Some(i) = self.ink {
            i.apply(rgb, width, top, dpi);
        }
        match self.color {
            ColorMode::Color => {}
            ColorMode::Gray => rgb.chunks_exact_mut(3).for_each(|p| p.fill(luma(p))),
            ColorMode::Mono => {
                for (y, row) in rgb.chunks_exact_mut(width * 3).enumerate() {
                    let line = &BAYER[(y + top as usize) % 8];
                    for (x, p) in row.chunks_exact_mut(3).enumerate() {
                        let limit = line[x % 8] as u32 * 4 + 2;
                        p.fill(if luma(p) as u32 > limit { 255 } else { 0 });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 dpi: a 2 px line, and a 60 px black box with a 3 px white-ringed dark dot inside.
    fn picture() -> (Vec<u8>, usize) {
        let w = 200;
        let mut v = vec![255u8; w * 120 * 3];
        let mut set = |x: usize, y: usize, c: u8| v[(y * w + x) * 3..][..3].fill(c);
        for y in 10..110 {
            set(20, y, 0);
            set(21, y, 0);
            for x in 100..160 {
                set(x, y, 0);
            }
        }
        for y in 50..56 {
            for x in 125..131 {
                set(x, y, 255);
            }
        }
        for y in 52..54 {
            set(127, y, 0);
            set(128, y, 0);
        }
        (v, w)
    }

    #[test]
    fn lines_stay_black_and_areas_get_lighter() {
        let (mut v, w) = picture();
        InkSaver { keep: 0.4, keep_text_dark: true }.apply(&mut v, w, 0, 100.0);
        let at = |x: usize, y: usize| v[(y * w + x) * 3];
        assert_eq!(at(20, 60), 0, "text stroke");
        for (x, y) in [(101, 11), (100, 10), (130, 90), (159, 109)] {
            assert_eq!(at(x, y), 153, "area at {x},{y}");
        }
        assert!(at(127, 52) > 120, "counter inside reversed text belongs to the area");
        assert_eq!(at(60, 60), 255, "paper stays white");
    }

    #[test]
    fn bands_equal_the_whole() {
        let (v, w) = picture();
        for color in [ColorMode::Color, ColorMode::Gray, ColorMode::Mono] {
            let fx = Effects { color, ink: InkSaver::new(SaveInk::Medium, true) };
            let mut whole = v.clone();
            fx.apply(&mut whole, w, 0, 100.0);
            let halo = fx.halo(100.0) as usize;
            let mut joined = vec![];
            for y in (0..120usize).step_by(17) {
                let end = (y + 17).min(120);
                let (from, to) = (y.saturating_sub(halo), (end + halo).min(120));
                let mut part = v[from * w * 3..to * w * 3].to_vec();
                fx.apply(&mut part, w, from as u32, 100.0);
                joined.extend_from_slice(&part[(y - from) * w * 3..(end - from) * w * 3]);
            }
            assert!(joined == whole, "{color:?}");
        }
    }

    #[test]
    fn stronger_levels_use_less_ink() {
        let c = |l| InkSaver::new(l, false).unwrap().curve();
        let (a, b, d) = (c(SaveInk::Low), c(SaveInk::Medium), c(SaveInk::High));
        for v in 0..256 {
            assert!(a[v] <= b[v] && b[v] <= d[v] && a[v] as usize >= v);
            assert!(v == 0 || (a[v] >= a[v - 1] && d[v] >= d[v - 1]), "monotonous, or gradients would flip");
        }
    }
}
