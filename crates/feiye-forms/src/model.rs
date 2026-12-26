//! The shapes that travel to the user interface (docs/COMMANDS.md, `form`).

use serde::{Deserialize, Serialize};
use feiye_content::Align;
use feiye_core::{Color, Rect};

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
    /// Text the user can type, so formats and calculations apply.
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
    /// All parts; empty for null.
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

/// Hand-written data files use numbers and booleans where the form stores text.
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
    /// What the file stores and exports.
    pub value: String,
    /// What the reader sees.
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

/// How a typed value is checked and displayed. Mirrors the `AF*` functions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Format {
    Number {
        #[serde(default = "two")]
        decimals: u32,
        /// 0 `1,234.56`, 1 `1234.56`, 2 `1.234,56`, 3 `1234,56`, 4 `1'234.56`
        #[serde(default)]
        separator: u8,
        /// 0 minus, 1 red, 2 parentheses, 3 red parentheses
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
    /// `9` digit, `A` letter, `O` letter or digit, `X` anything; the rest is literal.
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
    /// Naming a parent includes everything below it.
    Simple { op: Op, fields: Vec<String> },
    /// Acrobat's simplified field notation: `price * qty + 5`.
    Expr { expr: String },
}

/// The mark inside a ticked checkbox or radio button.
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

/// One widget together with the settings of the field it belongs to.
#[derive(Debug, Clone, Serialize)]
pub struct Field {
    /// Widget object id, `"12 0"`.
    pub id: String,
    /// Fully qualified name.
    pub name: String,
    pub label: String,
    pub kind: Kind,
    pub page: usize,
    pub rect: Rect,
    /// Checkbox and radio: the on-value that is selected, or null.
    pub value: FieldValue,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_value: Option<String>,
    /// Checkbox and radio: export values, when the file keeps them apart from the on-values.
    pub options: Vec<Choice>,
    pub read_only: bool,
    pub required: bool,
    pub multiline: bool,
    pub password: bool,
    pub comb: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_len: Option<u32>,
    /// Combo that also accepts typed text.
    pub editable: bool,
    pub multi_select: bool,
    /// 0 = fit to the box.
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
    /// The field has a script Feiye does not run.
    pub has_custom_script: bool,
    pub signed: bool,
    pub tab_index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Xfa {
    #[default]
    None,
    /// The file also has ordinary fields, which stay in charge.
    Static,
    /// Only Adobe's own software can lay this form out.
    Dynamic,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct FormInfo {
    pub fields: usize,
    pub xfa: Xfa,
}
