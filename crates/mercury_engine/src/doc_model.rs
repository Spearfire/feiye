use crate::picture::Picture;
use core_engine::{Color, Point, Rect};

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
    pub heading: Option<u8>,
    pub bullet: bool,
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
    Table(Vec<Vec<Vec<Span>>>, Vec<Vec<Option<Rect>>>),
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
    pub body_size: f64,
}

#[derive(Debug, Clone)]
pub struct Piece {
    pub spans: Vec<Span>,
    pub rect: Rect,
    pub baseline: f64,
    pub origin: Point,
    pub size: f64,
    pub angle: f64,
    pub hyphen: bool,
}

impl Piece {
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

pub fn push(spans: &mut Vec<Span>, text: &str, style: &Style) {
    if text.is_empty() {
        return;
    }
    match spans.last_mut() {
        Some(s) if s.style == *style || (text.trim().is_empty() && s.style.link.is_none()) => s.text.push_str(text),
        _ => spans.push(Span { text: text.into(), style: style.clone() }),
    }
}
