//! Checking and displaying typed values, natively matching Acrobat's `AF*` functions.
//! The file keeps the plain value; only the appearance shows the formatted one.

use crate::dates;
use crate::model::{Format, Special};
use feiye_core::{Error, Result};

/// `AFMakeNumber`: either decimal mark, no thousands separators.
pub fn number_of(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let plain = s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'));
    s.parse::<f64>().ok().filter(|v| plain && v.is_finite())
}

/// Rounds the decimal digits as written, so 1.005 becomes 1.01 and 2.5 becomes 3.
fn round_decimal(v: f64, decimals: usize) -> String {
    let s = v.abs().to_string();
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes().chain(std::iter::repeat(b'0')).take(decimals)).collect();
    if frac.as_bytes().get(decimals).is_some_and(|d| *d >= b'5') {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, b'1');
                break;
            }
            i -= 1;
            if digits[i] < b'9' {
                digits[i] += 1;
                break;
            }
            digits[i] = b'0';
        }
    }
    let mut out = String::from_utf8(digits).unwrap_or_default();
    if decimals > 0 {
        out.insert(out.len() - decimals, '.');
    }
    out
}

/// Thousands and decimal marks per `sepStyle`.
fn marks(separator: u8) -> (Option<char>, char) {
    match separator {
        0 => (Some(','), '.'),
        1 => (None, '.'),
        2 => (Some('.'), ','),
        3 => (None, ','),
        _ => (Some('\''), '.'),
    }
}

/// Absolute value with grouping. Also reports whether anything but zero is left after rounding.
fn grouped(v: f64, decimals: u32, separator: u8) -> (String, bool) {
    let s = round_decimal(v, decimals as usize);
    let nonzero = s.bytes().any(|b| (b'1'..=b'9').contains(&b));
    let (thousands, decimal) = marks(separator);
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.extend(thousands);
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push(decimal);
        out.push_str(frac);
    }
    (out, nonzero)
}

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

impl Format {
    /// What the reader sees, and whether it is drawn in red.
    pub(crate) fn display(&self, raw: &str) -> (String, bool) {
        if raw.trim().is_empty() {
            return (String::new(), false);
        }
        let as_is = || (raw.to_string(), false);
        let text = match self {
            Format::Number { decimals, separator, negative, currency, prepend } => {
                let Some(v) = number_of(raw) else { return as_is() };
                let (mut s, nonzero) = grouped(v, *decimals, *separator);
                s = if *prepend { format!("{currency}{s}") } else { format!("{s}{currency}") };
                let below = v < 0.0 && nonzero;
                if below && *negative >= 2 {
                    s = format!("({s})");
                } else if below && *negative == 0 {
                    s.insert(0, '-');
                }
                return (s, below && matches!(negative, 1 | 3));
            }
            Format::Percent { decimals, separator } => {
                let Some(v) = number_of(raw) else { return as_is() };
                // Shift the decimal digits, not the binary value: 0.07 is 7%, not 7.000000000000001%.
                let hundredfold: f64 = format!("{v}e2").parse().unwrap_or(v * 100.0);
                let (s, nonzero) = grouped(hundredfold, *decimals, *separator);
                format!("{}{s}%", if v < 0.0 && nonzero { "-" } else { "" })
            }
            Format::Date { pattern } | Format::Time { pattern } => match dates::parse(raw, pattern) {
                Some(d) => d.format(pattern),
                None => return as_is(),
            },
            Format::Special { which } => {
                let d = digits(raw);
                match (which, d.len()) {
                    (Special::Zip, 5..) => d[..5].to_string(),
                    (Special::Zip4, 9..) => format!("{}-{}", &d[..5], &d[5..9]),
                    (Special::Phone, 10) => format!("({}) {}-{}", &d[..3], &d[3..6], &d[6..]),
                    (Special::Phone, 7) => format!("{}-{}", &d[..3], &d[3..]),
                    (Special::Ssn, 9) => format!("{}-{}-{}", &d[..3], &d[3..5], &d[5..]),
                    _ => return as_is(),
                }
            }
            Format::Mask { .. } => return as_is(),
        };
        (text, false)
    }

    /// Checks a value and returns what to store. `typed` values come from a person and may
    /// carry thousands separators, a currency sign or % signs; data files hold plain values.
    pub(crate) fn accept(&self, value: &str, typed: bool) -> Result<String> {
        let v = value.trim();
        if v.is_empty() {
            return Ok(String::new());
        }
        let wrong = |hint: String| Err(Error::Invalid(hint));
        match self {
            Format::Number { separator, currency, .. } => {
                if !typed && number_of(v).is_some() {
                    return Ok(v.to_string());
                }
                match typed_number(v, *separator, currency) {
                    Some(s) => Ok(s),
                    None => wrong(format!("“{v}” is not a number. Enter a number like {}.", sample(*separator))),
                }
            }
            Format::Percent { separator, .. } => {
                if !typed && number_of(v).is_some() {
                    return Ok(v.to_string());
                }
                let (body, percent) = v.strip_suffix('%').map_or((v, false), |b| (b, true));
                match typed_number(body, *separator, "") {
                    Some(s) if percent => {
                        let n = number_of(&s).unwrap_or(0.0);
                        Ok(format!("{n}e-2").parse::<f64>().unwrap_or(n / 100.0).to_string())
                    }
                    Some(s) => Ok(s),
                    None => wrong(format!("“{v}” is not a percentage. Enter 0.25 or 25% for a quarter.")),
                }
            }
            Format::Date { pattern } | Format::Time { pattern } => {
                let Some(d) = dates::parse(v, pattern) else {
                    let what = if matches!(self, Format::Date { .. }) { "date" } else { "time" };
                    let example = dates::Moment { year: 2026, month: 3, day: 31, hour: 14, minute: 5, second: 0 };
                    return wrong(format!(
                        "“{v}” is not a valid {what}. Enter a {what} like {} ({pattern}).",
                        example.format(pattern)
                    ));
                };
                let s = d.format(pattern);
                // Keep what was typed when the pattern would lose part of it.
                Ok(if dates::parse(&s, pattern) == Some(d) { s } else { v.to_string() })
            }
            Format::Special { which } => {
                let n = digits(v).len();
                let clean = v.chars().all(|c| c.is_ascii_digit() || " -().+/".contains(c));
                let (ok, hint) = match which {
                    Special::Zip => (n == 5, "Enter a 5-digit ZIP code like 90210."),
                    Special::Zip4 => (n == 9, "Enter a 9-digit ZIP+4 code like 90210-1234."),
                    Special::Phone => (n == 7 || n == 10, "Enter a phone number with 7 or 10 digits like (555) 123-4567."),
                    Special::Ssn => (n == 9, "Enter a 9-digit social security number like 123-45-6789."),
                };
                if ok && clean { Ok(v.to_string()) } else { wrong(hint.into()) }
            }
            Format::Mask { mask } => match fit_mask(v, mask) {
                Some(s) => Ok(s),
                None => wrong(format!(
                    "“{v}” does not fit the pattern {mask} (9 = digit, A = letter, O = letter or digit, X = any character)."
                )),
            },
        }
    }
}

fn sample(separator: u8) -> String {
    grouped(1234.5, 2, separator).0
}

/// A number as a person writes it, reduced to digits and this style's decimal mark.
fn typed_number(s: &str, separator: u8, currency: &str) -> Option<String> {
    let (thousands, decimal) = marks(separator);
    let mut s = s.trim().to_string();
    let mut negative = false;
    if let Some(inner) = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        negative = true;
        s = inner.to_string();
    }
    // The sign may stand on either side of the currency.
    for _ in 0..2 {
        let cur = currency.trim();
        if !cur.is_empty() {
            s = s.trim().trim_start_matches(cur).trim_end_matches(cur).trim().to_string();
        }
        if let Some(rest) = s.strip_prefix(['-', '\u{2212}']) {
            if negative {
                return None;
            }
            negative = true;
            s = rest.trim().to_string();
        }
    }
    let s = s.strip_prefix('+').unwrap_or(&s).replace(['\u{A0}', '\u{202F}', ' '], "");

    let grouping_ok = |int: &str, sep: char| {
        let parts: Vec<&str> = int.split(sep).collect();
        parts.len() == 1 || parts[0] != "0" && (1..=3).contains(&parts[0].len()) && parts[1..].iter().all(|p| p.len() == 3)
    };
    let (int, frac) = match s.split_once(decimal) {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        // "1234.5" in a comma field: the dot cannot be a thousands separator here.
        None if decimal == ',' && s.matches('.').count() == 1 && !(thousands.is_some() && grouping_ok(&s, '.')) => {
            let (i, f) = s.split_once('.')?;
            (i.to_string(), Some(f.to_string()))
        }
        None => (s, None),
    };
    // Styles without grouping still accept it when it cannot be mistaken for the decimal mark.
    let sep = thousands.unwrap_or(if decimal == ',' { '.' } else { ',' });
    if !grouping_ok(&int, sep) {
        return None;
    }
    let int = int.replace(sep, "");
    let all_digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    let frac = frac.unwrap_or_default();
    if !all_digits(&int) || !all_digits(&frac) || int.len() + frac.len() == 0 || int.len() > 300 {
        return None;
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(if int.is_empty() { "0" } else { &int });
    if !frac.is_empty() {
        out.push(decimal);
        out.push_str(&frac);
    }
    Some(out)
}

/// Matches `v` against the mask, filling in literals the person left out.
fn fit_mask(v: &str, mask: &str) -> Option<String> {
    let mut input = v.chars().peekable();
    let mut out = String::new();
    for m in mask.chars() {
        let ok = |c: char| match m {
            '9' => c.is_ascii_digit(),
            'A' => c.is_alphabetic(),
            'O' => c.is_alphanumeric(),
            _ => true,
        };
        if matches!(m, '9' | 'A' | 'O' | 'X') {
            out.push(input.next().filter(|c| ok(*c))?);
        } else {
            if input.peek() == Some(&m) {
                input.next();
            }
            out.push(m);
        }
    }
    input.next().is_none().then_some(out)
}

/// `AFRange_Validate`: both ends count as inside, blank always passes.
pub fn check_range([lo, hi]: [Option<f64>; 2], raw: &str) -> Result<()> {
    if raw.trim().is_empty() || lo.is_none() && hi.is_none() {
        return Ok(());
    }
    let ok = number_of(raw).is_some_and(|v| lo.is_none_or(|l| v >= l) && hi.is_none_or(|h| v <= h));
    if ok {
        return Ok(());
    }
    Err(Error::Invalid(match (lo, hi) {
        (Some(l), Some(h)) => format!("Enter a value between {l} and {h}."),
        (Some(l), None) => format!("Enter a value of at least {l}."),
        (None, h) => format!("Enter a value of at most {}.", h.unwrap_or(0.0)),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(decimals: u32, separator: u8, negative: u8, currency: &str) -> Format {
        Format::Number { decimals, separator, negative, currency: currency.into(), prepend: true }
    }

    #[test]
    fn numbers_display_like_acrobat() {
        for (f, raw, want, red) in [
            (number(2, 0, 0, "$"), "1234567.891", "$1,234,567.89", false),
            (number(2, 0, 0, "$"), "-1234.5", "-$1,234.50", false),
            (number(2, 2, 2, "€ "), "-1234,5", "(€ 1.234,50)", false),
            (number(0, 0, 1, ""), "-2.5", "3", true),
            (number(2, 4, 3, ""), "-1000", "(1'000.00)", true),
            (number(2, 1, 0, ""), "1.005", "1.01", false),
            (number(1, 1, 0, ""), "-0.04", "0.0", false),
            (number(2, 1, 0, ""), "999.999", "1000.00", false),
            (number(2, 0, 0, ""), "abc", "abc", false),
            (number(2, 0, 0, "$"), "", "", false),
            (Format::Percent { decimals: 0, separator: 0 }, "5", "500%", false),
            (Format::Percent { decimals: 2, separator: 0 }, "0.07", "7.00%", false),
        ] {
            assert_eq!(f.display(raw), (want.to_string(), red), "{raw} {f:?}");
        }
    }

    #[test]
    fn typed_numbers() {
        for (sep, typed, want) in [
            (0, "1,234.5", Some("1234.5")),
            (0, "-$ 1,234", Some("-1234")),
            (0, "($5.00)", Some("-5.00")),
            (0, "1,5", None),
            (0, "12a", None),
            (0, "--5", None),
            (0, "$", None),
            (2, "1.234,56", Some("1234,56")),
            (2, "1234.5", Some("1234,5")),
            (3, "1.5", Some("1,5")),
            (4, "1'234.5", Some("1234.5")),
        ] {
            assert_eq!(number(2, sep, 0, "$").accept(typed, true).ok().as_deref(), want, "{typed} style {sep}");
        }
        assert_eq!(Format::Percent { decimals: 0, separator: 0 }.accept("7%", true).unwrap(), "0.07");
        // Data files are read literally: 1.234 is not twelve hundred.
        assert_eq!(number(2, 2, 0, "").accept("1.234", false).unwrap(), "1.234");
    }

    #[test]
    fn special_and_masks() {
        let s = |which| Format::Special { which };
        assert_eq!(s(Special::Phone).display("5551234567").0, "(555) 123-4567");
        assert_eq!(s(Special::Ssn).display("123456789").0, "123-45-6789");
        assert!(s(Special::Zip).accept("1234", true).is_err());
        let m = Format::Mask { mask: "AA-999".into() };
        assert_eq!(m.accept("NO123", true).unwrap(), "NO-123");
        assert_eq!(m.accept("NO-123", true).unwrap(), "NO-123");
        assert!(m.accept("N1-123", true).is_err());
        assert!(m.accept("NO-1234", true).is_err());
    }

    #[test]
    fn ranges_include_their_ends() {
        assert!(check_range([Some(1.0), Some(5.0)], "5").is_ok());
        assert!(check_range([Some(1.0), Some(5.0)], "").is_ok());
        assert!(check_range([Some(1.0), None], "0.99").is_err());
    }
}
