//! What a converted document consists of, independent of the output format.

use crate::picture::Picture;
use feiye_core::{Color, Point, Rect};

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub family: Family,
    pub color: Color,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Sans,
    Serif,
    Mono,
}

impl Family {
    /// Fonts every office suite can substitute, with the CSS generic behind them.
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Family::Sans => ("Arial", "Arial, Helvetica, sans-serif"),
            Family::Serif => ("Times New Roman", "'Times New Roman', Times, serif"),
            Family::Mono => ("Courier New", "'Courier New', Courier, monospace"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Default)]
pub struct Paragraph {
    pub spans: Vec<Span>,
    pub align: Align,
    /// 1 to 6 for headings.
    pub heading: Option<u8>,
    /// Starts with a bullet character, which is already removed from `spans`.
    pub bullet: bool,
    /// Where its lines are on the displayed page.
    pub rects: Vec<Rect>,
}

impl Paragraph {
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, Clone)]
pub enum Block {
    Paragraph(Paragraph),
    /// Rows of cells; every row has the same number of cells.
    /// The second part says where the text of each cell is on the displayed page.
    Table(Vec<Vec<Vec<Span>>>, Vec<Vec<Option<Rect>>>),
    /// Index into [`Model::pictures`] and the displayed size in points.
    Picture {
        index: usize,
        width: f64,
        height: f64,
        rect: Rect,
    },
}

#[derive(Debug, Clone, Default)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Default)]
pub struct Model {
    pub title: String,
    pub pages: Vec<Page>,
    pub pictures: Vec<Picture>,
    /// Size most of the text is set in.
    pub body_size: f64,
}

/// A piece of text on one line, with its position on the displayed page
/// (origin bottom-left, y up).
#[derive(Debug, Clone)]
pub struct Piece {
    pub spans: Vec<Span>,
    pub rect: Rect,
    pub baseline: f64,
    /// Start of the baseline.
    pub origin: Point,
    pub size: f64,
    /// Counter-clockwise, relative to the displayed page.
    pub angle: f64,
    /// The line ends with a hyphen that only marks a broken word.
    pub hyphen: bool,
}

impl Piece {
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// Appends text, extending the last span when the style is the same.
pub fn push(spans: &mut Vec<Span>, text: &str, style: &Style) {
    if text.is_empty() {
        return;
    }
    match spans.last_mut() {
        Some(s) if s.style == *style || (text.trim().is_empty() && s.style.link.is_none()) => s.text.push_str(text),
        _ => spans.push(Span { text: text.into(), style: style.clone() }),
    }
}
