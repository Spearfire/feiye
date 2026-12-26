//! Where every page goes. Pure arithmetic: no document, no printer, no pixels.
//!
//! Sheet coordinates are points from the bottom-left corner of the *paper* (not of the printable
//! area) with the sheet turned the way it is read.

mod booklet;
mod multiple;
mod poster;
mod size;

use crate::settings::*;
use feiye_core::{Error, Matrix, Point, Rect, Result};
use feiye_platform::{Duplex, Margins, Media, Paper};

/// A runaway scale must not produce a job that empties the paper store.
const MAX_SIDES: usize = 100_000;
const EPS: f64 = 1e-6;

/// A page on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub page: usize,
    /// Clockwise quarter turns.
    pub turns: u8,
    pub scale: f64,
    /// Where the whole page lands, partly outside the paper for posters.
    pub rect: Rect,
    /// Nothing is drawn outside this.
    pub clip: Rect,
}

impl Placed {
    /// Displayed page coordinates (origin bottom-left, page rotation applied) to the sheet.
    pub fn matrix(&self) -> Matrix {
        let (w, h) = (self.rect.width(), self.rect.height());
        let turn = match self.turns % 4 {
            0 => Matrix::IDENTITY,
            1 => Matrix([0.0, -1.0, 1.0, 0.0, 0.0, h]),
            2 => Matrix([-1.0, 0.0, 0.0, -1.0, w, h]),
            _ => Matrix([0.0, 1.0, -1.0, 0.0, w, 0.0]),
        };
        Matrix::scale(self.scale, self.scale).then(&turn).then(&Matrix::translate(self.rect.x0, self.rect.y0))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Line { from: Point, to: Point, width: f64 },
    Outline { rect: Rect, width: f64 },
    Label { at: Point, size: f64, text: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Side {
    pub media: Media,
    pub margins: Margins,
    pub items: Vec<Placed>,
    pub marks: Vec<Mark>,
}

impl Side {
    pub fn size(&self) -> (f64, f64) {
        self.media.size()
    }
    fn blank(like: &Side) -> Side {
        Side { items: vec![], marks: vec![], ..like.clone() }
    }
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub sides: Vec<Side>,
    pub sheets: usize,
    /// What the printer must do. Booklets and posters decide this themselves.
    pub duplex: Duplex,
}

/// Facts the layout needs from outside.
pub struct Context<'a> {
    /// Displayed size of every page of the document, in points.
    pub pages: &'a [(f64, f64)],
    pub papers: &'a [Paper],
    pub default_paper: &'a str,
    /// Unprintable edges of a sheet, as displayed.
    pub margins: &'a dyn Fn(&Media) -> Result<Margins>,
    /// For poster labels.
    pub title: &'a str,
    pub date: &'a str,
}

/// An empty sheet with its printable area.
#[derive(Clone)]
struct Sheet {
    media: Media,
    margins: Margins,
    size: (f64, f64),
    area: Rect,
}

impl Sheet {
    fn side(&self, items: Vec<Placed>, marks: Vec<Mark>) -> Side {
        Side { media: self.media.clone(), margins: self.margins, items, marks }
    }
}

struct Maker<'a> {
    s: &'a PrintSettings,
    cx: &'a Context<'a>,
}

impl Maker<'_> {
    fn sheet(&self, paper: &Paper, landscape: bool) -> Result<Sheet> {
        let id = (!paper.id.is_empty()).then(|| paper.id.clone());
        let media = Media { paper: id, width: paper.width, height: paper.height, landscape };
        let size = media.size();
        let mut m = (self.cx.margins)(&media)?.map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 });
        if m[1] + m[3] > size.0 * 0.8 || m[0] + m[2] > size.1 * 0.8 {
            // A driver that reports nonsense must not make printing impossible.
            m = [0.0; 4];
        }
        let area = Rect::new(m[3], m[2], size.0 - m[1], size.1 - m[0]);
        Ok(Sheet { media, margins: m, size, area })
    }

    fn paper(&self) -> Result<Paper> {
        if let Some([w, h]) = self.s.custom_paper {
            // Half an inch to five metres.
            if ![w, h].iter().all(|v| (36.0..=14400.0).contains(v)) {
                return Err(Error::Invalid("This paper size is not possible.".into()));
            }
            return Ok(custom(w, h));
        }
        let find = |id: &str| self.cx.papers.iter().find(|p| p.id == id);
        self.s
            .paper
            .as_deref()
            .and_then(find)
            .or_else(|| find(self.cx.default_paper))
            .or(self.cx.papers.first())
            .cloned()
            .ok_or_else(|| Error::Print("the printer offers no paper size.".into()))
    }

    /// The sheet in the orientations the settings allow, portrait first.
    fn sheets(&self, paper: &Paper) -> Result<Vec<Sheet>> {
        match self.s.orientation {
            Orientation::Auto => self.either_way(paper),
            o => Ok(vec![self.sheet(paper, o == Orientation::Landscape)?]),
        }
    }

    /// Portrait and landscape, whatever the settings say: paper made to measure has no choice.
    fn either_way(&self, paper: &Paper) -> Result<Vec<Sheet>> {
        Ok(vec![self.sheet(paper, false)?, self.sheet(paper, true)?])
    }
}

/// Paper without a number: the driver gets its size.
fn custom(w: f64, h: f64) -> Paper {
    Paper { id: String::new(), name: "Custom".into(), width: w.min(h), height: w.max(h), margins: [0.0; 4] }
}

fn fit(page: (f64, f64), cell: &Rect) -> f64 {
    (cell.width() / page.0).min(cell.height() / page.1)
}

/// Scales a page to fill a cell, turning it when that makes it larger.
fn fill_cell(page: usize, size: (f64, f64), cell: &Rect, may_turn: bool) -> Placed {
    let upright = fit(size, cell);
    let turned = fit((size.1, size.0), cell);
    let turns = u8::from(may_turn && turned > upright * (1.0 + EPS));
    let (scale, w, h) = if turns == 1 { (turned, size.1, size.0) } else { (upright, size.0, size.1) };
    let (w, h) = (w * scale, h * scale);
    let (x, y) = ((cell.x0 + cell.x1 - w) / 2.0, (cell.y0 + cell.y1 - h) / 2.0);
    Placed { page, turns, scale, rect: Rect::new(x, y, x + w, y + h), clip: *cell }
}

/// The pages to print, in printing order.
fn select(s: &PrintSettings, count: usize) -> Result<Vec<usize>> {
    let mut pages = s.pages.clone().unwrap_or_else(|| (0..count).collect());
    if let Some(p) = pages.iter().find(|p| **p >= count) {
        return Err(Error::NotFound(format!("There is no page {}", p.saturating_add(1))));
    }
    // Odd and even go by the page's place in the document, not in the selection.
    match s.subset {
        Subset::All => {}
        Subset::Odd => pages.retain(|p| p % 2 == 0),
        Subset::Even => pages.retain(|p| p % 2 == 1),
    }
    // A booklet's page order is what makes it a booklet.
    if s.reverse && !matches!(s.layout, LayoutKind::Booklet { .. }) {
        pages.reverse();
    }
    if pages.is_empty() {
        return Err(Error::Invalid("There are no pages to print. Check the page range.".into()));
    }
    Ok(pages)
}

fn percent(scale: f64) -> Result<f64> {
    if scale.is_finite() && (1.0..=10_000.0).contains(&scale) {
        Ok(scale / 100.0)
    } else {
        Err(Error::Invalid("The scale must be between 1 and 10000 percent.".into()))
    }
}

pub fn plan(s: &PrintSettings, cx: &Context) -> Result<Plan> {
    let pages = select(s, cx.pages.len())?;
    let m = Maker { s, cx };
    let (sides, duplex) = match &s.layout {
        LayoutKind::Size { mode, scale, paper_from_pdf } => (m.size(&pages, *mode, percent(*scale)?, *paper_from_pdf)?, s.duplex),
        LayoutKind::Poster { scale, overlap, cut_marks, labels, only_large } => {
            let p = poster::Poster {
                scale: percent(*scale)?,
                overlap: if overlap.is_finite() { overlap.max(0.0) } else { 0.0 },
                cut_marks: *cut_marks,
                labels: *labels,
                only_large: *only_large,
            };
            // Tiles are glued side by side; nothing may go on the back.
            (m.poster(&pages, &p)?, Duplex::Off)
        }
        LayoutKind::Multiple { cols, rows, either_way, order, border, gap } => {
            let grids = if *either_way && cols != rows { vec![(*cols, *rows), (*rows, *cols)] } else { vec![(*cols, *rows)] };
            (m.multiple(&pages, &grids, *order, *border, *gap)?, s.duplex)
        },
        LayoutKind::Booklet { subset, binding, from, to } => m.booklet(&pages, *subset, *binding, (*from, *to))?,
    };
    if sides.is_empty() {
        return Err(Error::Invalid("There is nothing to print with these settings.".into()));
    }
    let sheets = if duplex == Duplex::Off { sides.len() } else { sides.len().div_ceil(2) };
    Ok(Plan { sides, sheets, duplex })
}

fn check_count(sides: usize) -> Result<()> {
    if sides > MAX_SIDES {
        return Err(Error::Invalid("These settings would need too many sheets of paper.".into()));
    }
    Ok(())
}
