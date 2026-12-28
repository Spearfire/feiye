use serde::{Deserialize, Serialize};
use content_engine::Align;
use core_engine::{Color, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Checkbox,
    Radio,
    Combo,
    List,
    Button,
    Signature,
}

impl Kind {
    pub(crate) fn is_mark(self) -> bool {
        matches!(self, Kind::Checkbox | Kind::Radio)
    }
    pub(crate) fn is_choice(self) -> bool {
        matches!(self, Kind::Combo | Kind::List)
    }
    pub(crate) fn is_typed(self) -> bool {
        matches!(self, Kind::Text | Kind::Combo)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(untagged)]
pub enum FieldValue {
    #[default]
    Null,
    One(String),
    Many(Vec<String>),
}

impl FieldValue {
    pub fn is_empty(&self) -> bool {
        match self {
            FieldValue::Null => true,
            FieldValue::One(s) => s.is_empty(),
            FieldValue::Many(v) => v.is_empty(),
        }
    }
    pub fn parts(&self) -> Vec<&str> {
        match self {
            FieldValue::Null => vec![],
            FieldValue::One(s) => vec![s],
            FieldValue::Many(v) => v.iter().map(String::as_str).collect(),
        }
    }
}
impl From<&str> for FieldValue {
    fn from(s: &str) -> Self {
        FieldValue::One(s.into())
    }
}

impl<'de> Deserialize<'de> for FieldValue {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde_json::Value;
        let scalar = |v: Value| match v {
            Value::String(s) => Some(s),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(if b { "Yes" } else { "Off" }.into()),
            _ => None,
        };
        let bad = || serde::de::Error::custom("a field value must be text, a list of texts or null");
        Ok(match Value::deserialize(d)? {
            Value::Null => FieldValue::Null,
            Value::Array(a) => FieldValue::Many(a.into_iter().map(scalar).collect::<Option<_>>().ok_or_else(bad)?),
            v => FieldValue::One(scalar(v).ok_or_else(bad)?),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Special {
    Zip,
    Zip4,
    Phone,
    Ssn,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Format {
    Number {
        #[serde(default = "two")]
        decimals: u32,
        #[serde(default)]
        separator: u8,
        #[serde(default)]
        negative: u8,
        #[serde(default)]
        currency: String,
        #[serde(default)]
        prepend: bool,
    },
    Percent {
        #[serde(default = "two")]
        decimals: u32,
        #[serde(default)]
        separator: u8,
    },
    Date { pattern: String },
    Time { pattern: String },
    Special { which: Special },
    Mask { mask: String },
}
fn two() -> u32 {
    2
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Sum,
    Product,
    Average,
    Min,
    Max,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Calculate {
    Simple { op: Op, fields: Vec<String> },
    Expr { expr: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkStyle {
    Check,
    Circle,
    Cross,
    Diamond,
    Square,
    Star,
}

#[derive(Debug, Clone, Serialize)]
pub struct Field {
    pub id: String,
    pub name: String,
    pub label: String,
    pub kind: Kind,
    pub page: usize,
    pub rect: Rect,
    pub value: FieldValue,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_value: Option<String>,
    pub options: Vec<Choice>,
    pub read_only: bool,
    pub required: bool,
    pub multiline: bool,
    pub password: bool,
    pub comb: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_len: Option<u32>,
    pub editable: bool,
    pub multi_select: bool,
    pub font_size: f64,
    pub align: Align,
    pub text_color: Color,
    pub border_color: Option<Color>,
    pub fill_color: Option<Color>,
    pub border_width: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<MarkStyle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<[Option<f64>; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calculate: Option<Calculate>,
    pub has_custom_script: bool,
    pub signed: bool,
    pub tab_index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Xfa {
    #[default]
    None,
    Static,
    Dynamic,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct FormInfo {
    pub fields: usize,
    pub xfa: Xfa,
}
