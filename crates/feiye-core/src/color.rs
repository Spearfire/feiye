use crate::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Opaque sRGB colour. Travels as `"#rrggbb"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0 };
    pub const WHITE: Color = Color { r: 255, g: 255, b: 255 };

    pub fn parse(s: &str) -> Result<Color> {
        let h = s.trim().trim_start_matches('#');
        let bad = || Error::Invalid(format!("Not a colour: {s}"));
        if h.len() != 6 || !h.is_ascii() {
            return Err(bad());
        }
        let v = u32::from_str_radix(h, 16).map_err(|_| bad())?;
        Ok(Color { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 })
    }
    /// Components in 0..=1, the form PDF operators take.
    pub fn rgb(self) -> [f64; 3] {
        [self.r as f64 / 255.0, self.g as f64 / 255.0, self.b as f64 / 255.0]
    }
    pub fn from_rgb(c: [f64; 3]) -> Color {
        let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color { r: q(c[0]), g: q(c[1]), b: q(c[2]) }
    }
    /// From a PDF colour array: 1 = gray, 3 = RGB, 4 = CMYK. Empty means transparent.
    pub fn from_components(c: &[f64]) -> Option<Color> {
        match *c {
            [g] => Some(Self::from_rgb([g, g, g])),
            [r, g, b] => Some(Self::from_rgb([r, g, b])),
            [c, m, y, k] => Some(Self::from_rgb([
                (1.0 - c) * (1.0 - k),
                (1.0 - m) * (1.0 - k),
                (1.0 - y) * (1.0 - k),
            ])),
            _ => None,
        }
    }
}

impl std::fmt::Display for Color {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}
impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Color::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trips() {
        assert_eq!(Color::parse("#1a2B3c").unwrap().to_string(), "#1a2b3c");
        assert!(Color::parse("#12é45").is_err());
        assert_eq!(Color::from_components(&[0.0, 0.0, 0.0, 1.0]), Some(Color::BLACK));
        assert_eq!(Color::from_components(&[]), None);
    }
}
