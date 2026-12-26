use crate::model::*;
use serde::{Deserialize, Deserializer};
use feiye_content::Align;
use feiye_core::{Color, Rect};

/// A partial [`Field`]. Outer `None` = not mentioned; for clearable settings `Some(None)` = clear it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub name: Option<String>,
    pub label: Option<String>,
    pub kind: Option<Kind>,
    pub page: Option<usize>,
    pub rect: Option<Rect>,
    #[serde(deserialize_with = "present")]
    pub value: Option<FieldValue>,
    pub on_value: Option<String>,
    pub options: Option<Vec<Choice>>,
    pub read_only: Option<bool>,
    pub required: Option<bool>,
    pub multiline: Option<bool>,
    pub password: Option<bool>,
    pub comb: Option<bool>,
    #[serde(deserialize_with = "present")]
    pub max_len: Option<Option<u32>>,
    pub editable: Option<bool>,
    pub multi_select: Option<bool>,
    pub font_size: Option<f64>,
    pub align: Option<Align>,
    pub text_color: Option<Color>,
    #[serde(deserialize_with = "present")]
    pub border_color: Option<Option<Color>>,
    #[serde(deserialize_with = "present")]
    pub fill_color: Option<Option<Color>>,
    pub border_width: Option<f64>,
    pub style: Option<MarkStyle>,
    #[serde(deserialize_with = "present")]
    pub format: Option<Option<Format>>,
    #[serde(deserialize_with = "present")]
    pub range: Option<Option<[Option<f64>; 2]>>,
    #[serde(deserialize_with = "present")]
    pub calculate: Option<Option<Calculate>>,
    pub tab_index: Option<usize>,
}

/// Keeps an explicit null apart from a missing key.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}
