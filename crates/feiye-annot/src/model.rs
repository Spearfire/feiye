//! The values that cross the command boundary. Field names are fixed by docs/COMMANDS.md.

use serde::{Deserialize, Deserializer, Serialize};
use feiye_content::{Align, Font};
use feiye_core::{Color, Point, Quad, Rect};
use feiye_measure::Quantity;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Note,
    Highlight,
    Underline,
    Squiggly,
    Strikeout,
    Caret,
    Replace,
    Textbox,
    Callout,
    Typewriter,
    Ink,
    Line,
    Arrow,
    Square,
    Circle,
    Polygon,
    Polyline,
    Cloud,
    Stamp,
    File,
    Redact,
    Distance,
    Perimeter,
    Area,
    Angle,
    Other,
}

impl Kind {
    /// What people call it; also the default `/Subj`.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Note => "Sticky Note",
            Kind::Highlight => "Highlight",
            Kind::Underline => "Underline",
            Kind::Squiggly => "Squiggly Underline",
            Kind::Strikeout => "Cross-Out",
            Kind::Caret => "Inserted Text",
            Kind::Replace => "Replacement Text",
            Kind::Textbox => "Text Box",
            Kind::Callout => "Callout",
            Kind::Typewriter => "Typewritten Text",
            Kind::Ink => "Pencil",
            Kind::Line => "Line",
            Kind::Arrow => "Arrow",
            Kind::Square => "Rectangle",
            Kind::Circle => "Oval",
            Kind::Polygon => "Polygon",
            Kind::Polyline => "Connected Lines",
            Kind::Cloud => "Cloud",
            Kind::Stamp => "Stamp",
            Kind::File => "File Attachment",
            Kind::Redact => "Redaction Mark",
            Kind::Distance => "Distance Measurement",
            Kind::Perimeter => "Perimeter Measurement",
            Kind::Area => "Area Measurement",
            Kind::Angle => "Angle Measurement",
            Kind::Other => "Comment",
        }
    }
    /// Shape comes from `/QuadPoints`.
    pub fn has_quads(self) -> bool {
        matches!(
            self,
            Kind::Highlight | Kind::Underline | Kind::Squiggly | Kind::Strikeout | Kind::Replace | Kind::Redact
        )
    }
    pub fn is_free_text(self) -> bool {
        matches!(self, Kind::Textbox | Kind::Callout | Kind::Typewriter)
    }
    pub fn quantity(self) -> Option<Quantity> {
        Some(match self {
            Kind::Distance => Quantity::Distance,
            Kind::Perimeter => Quantity::Perimeter,
            Kind::Area => Quantity::Area,
            Kind::Angle => Quantity::Angle,
            _ => return None,
        })
    }
    pub fn is_measurement(self) -> bool {
        self.quantity().is_some()
    }
    pub fn is_two_point(self) -> bool {
        matches!(self, Kind::Line | Kind::Arrow | Kind::Distance)
    }
    pub fn is_closed(self) -> bool {
        matches!(self, Kind::Polygon | Kind::Cloud | Kind::Area)
    }
    pub fn has_vertices(self) -> bool {
        self.is_closed() || matches!(self, Kind::Polyline | Kind::Perimeter | Kind::Angle)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnd {
    #[default]
    None,
    OpenArrow,
    ClosedArrow,
    OpenArrowReversed,
    ClosedArrowReversed,
    Circle,
    Square,
    Diamond,
    Butt,
    Slash,
}

impl LineEnd {
    const NAMES: [(LineEnd, &'static str); 10] = [
        (LineEnd::None, "None"),
        (LineEnd::OpenArrow, "OpenArrow"),
        (LineEnd::ClosedArrow, "ClosedArrow"),
        (LineEnd::OpenArrowReversed, "ROpenArrow"),
        (LineEnd::ClosedArrowReversed, "RClosedArrow"),
        (LineEnd::Circle, "Circle"),
        (LineEnd::Square, "Square"),
        (LineEnd::Diamond, "Diamond"),
        (LineEnd::Butt, "Butt"),
        (LineEnd::Slash, "Slash"),
    ];
    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|n| n.0 == self).map_or("None", |n| n.1)
    }
    pub fn from_name(s: &str) -> LineEnd {
        Self::NAMES.iter().find(|n| n.1 == s).map_or(LineEnd::None, |n| n.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    /// Real-world units per point (1/72 inch), whatever unit the page itself uses.
    pub scale: f64,
    pub unit: String,
    #[serde(default = "two")]
    pub precision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
fn two() -> u32 {
    2
}

impl Default for Measure {
    fn default() -> Self {
        Measure { scale: 1.0 / 72.0, unit: "in".into(), precision: 2, label: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    None,
    Accepted,
    Cancelled,
    Completed,
    Rejected,
}

#[derive(Debug, Clone, Serialize)]
pub struct Annot {
    pub id: String,
    pub page: usize,
    pub kind: Kind,
    /// For callouts this is the text box; everything else reports `/Rect`.
    pub rect: Rect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quads: Option<Vec<Quad>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<Point>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strokes: Option<Vec<Vec<Point>>>,
    pub color: Option<Color>,
    pub fill: Option<Color>,
    pub text_color: Option<Color>,
    pub opacity: f64,
    pub width: f64,
    pub dash: Dash,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_ends: Option<[LineEnd; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<Font>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    /// Clockwise degrees as the reader sees it; absent when upright.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    pub contents: String,
    pub author: String,
    pub subject: String,
    pub created: String,
    pub modified: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    pub locked: bool,
    pub hidden: bool,
    pub printable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stamp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlay_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measure: Option<Measure>,
    pub editable: bool,
}

/// Tells an explicit null ("no colour") from an absent field ("leave it / use the default").
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// `NewAnnot` and `Partial<Annot>` in one: everything is optional.
/// `add` needs `page` and `kind`; `update` ignores them.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Props {
    pub page: Option<usize>,
    pub kind: Option<Kind>,
    pub rect: Option<Rect>,
    pub quads: Option<Vec<Quad>>,
    pub points: Option<Vec<Point>>,
    pub strokes: Option<Vec<Vec<Point>>>,
    #[serde(deserialize_with = "nullable")]
    pub color: Option<Option<Color>>,
    #[serde(deserialize_with = "nullable")]
    pub fill: Option<Option<Color>>,
    pub text_color: Option<Color>,
    pub opacity: Option<f64>,
    pub width: Option<f64>,
    pub dash: Option<Dash>,
    pub line_ends: Option<[LineEnd; 2]>,
    pub font: Option<Font>,
    pub font_size: Option<f64>,
    pub align: Option<Align>,
    pub rotation: Option<f64>,
    pub contents: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub reply_to: Option<String>,
    pub locked: Option<bool>,
    pub hidden: Option<bool>,
    pub printable: Option<bool>,
    pub icon: Option<String>,
    pub stamp: Option<String>,
    pub file_name: Option<String>,
    pub measure: Option<Measure>,
    pub image_path: Option<PathBuf>,
    /// Base64 PNG or JPEG, with or without a `data:` prefix.
    pub image_data: Option<String>,
    pub file_path: Option<PathBuf>,
    pub overlay_text: Option<String>,
}
