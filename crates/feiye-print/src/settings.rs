//! The settings object of `print.*` (see docs/COMMANDS.md).

use serde::{Deserialize, Serialize};
use feiye_platform::Duplex;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    #[default]
    Color,
    /// Black and white, in shades of gray.
    Gray,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SaveInk {
    #[default]
    Off,
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Subset {
    #[default]
    All,
    Odd,
    Even,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SizeMode {
    Fit,
    /// Covers the whole sheet; what does not fit is cut off.
    Fill,
    Actual,
    #[default]
    Shrink,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    Horizontal,
    HorizontalReversed,
    Vertical,
    VerticalReversed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookletSubset {
    #[default]
    Both,
    Front,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Binding {
    #[default]
    Left,
    Right,
    LeftTall,
    RightTall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Content {
    /// Pages and form fields, no comments or stamps.
    Document,
    #[default]
    Markups,
    Stamps,
    /// Field values only, for pre-printed paper.
    FormsOnly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum LayoutKind {
    Size {
        #[serde(default)]
        mode: SizeMode,
        /// Percent, for `custom`.
        #[serde(default = "hundred")]
        scale: f64,
        #[serde(default)]
        paper_from_pdf: bool,
    },
    Poster {
        #[serde(default = "hundred")]
        scale: f64,
        /// Points.
        #[serde(default = "overlap")]
        overlap: f64,
        #[serde(default)]
        cut_marks: bool,
        #[serde(default)]
        labels: bool,
        #[serde(default)]
        only_large: bool,
    },
    Multiple {
        #[serde(default = "two")]
        cols: u32,
        #[serde(default = "one")]
        rows: u32,
        /// Rows and columns may swap when the pages then need no turning.
        #[serde(default)]
        either_way: bool,
        #[serde(default)]
        order: Order,
        #[serde(default)]
        border: bool,
        #[serde(default)]
        gap: f64,
    },
    Booklet {
        #[serde(default)]
        subset: BookletSubset,
        #[serde(default)]
        binding: Binding,
        /// First and last sheet, counted from 1.
        #[serde(default)]
        from: Option<u32>,
        #[serde(default)]
        to: Option<u32>,
    },
}

impl Default for LayoutKind {
    fn default() -> Self {
        LayoutKind::Size { mode: SizeMode::Shrink, scale: 100.0, paper_from_pdf: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintSettings {
    pub printer: String,
    pub copies: u32,
    pub collate: bool,
    pub color: ColorMode,
    pub save_ink: SaveInk,
    pub keep_text_dark: bool,
    pub pages: Option<Vec<usize>>,
    pub subset: Subset,
    pub reverse: bool,
    pub layout: LayoutKind,
    pub paper: Option<String>,
    /// Width and height in points. Wins over `paper`.
    pub custom_paper: Option<[f64; 2]>,
    pub orientation: Orientation,
    pub auto_rotate: bool,
    pub center: bool,
    pub duplex: Duplex,
    pub bin: Option<String>,
    pub content: Content,
    pub as_image: bool,
    pub dpi: u32,
    pub output: Option<PathBuf>,
    pub job_name: Option<String>,
}

impl Default for PrintSettings {
    fn default() -> Self {
        PrintSettings {
            printer: String::new(),
            copies: 1,
            collate: true,
            color: ColorMode::Color,
            save_ink: SaveInk::Off,
            keep_text_dark: true,
            pages: None,
            subset: Subset::All,
            reverse: false,
            layout: LayoutKind::default(),
            paper: None,
            custom_paper: None,
            orientation: Orientation::Auto,
            auto_rotate: true,
            center: true,
            duplex: Duplex::Off,
            bin: None,
            content: Content::Markups,
            as_image: true,
            dpi: 300,
            output: None,
            job_name: None,
        }
    }
}

fn hundred() -> f64 {
    100.0
}
/// 0.005 inch.
fn overlap() -> f64 {
    0.36
}
fn one() -> u32 {
    1
}
fn two() -> u32 {
    2
}
