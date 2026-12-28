//! Finding things people usually want to redact.

use serde::Serialize;
use feiye_core::{Error, Result};
use feiye_render::{RenderDoc, SearchHit, SearchQuery};

struct Pattern {
    id: &'static str,
    label: &'static str,
    regex: &'static str,
    /// Weeds out look-alikes.
    check: fn(&str) -> bool,
}

const PATTERNS: [Pattern; 7] = [
    Pattern {
        id: "email",
        label: "Email Addresses",
        regex: r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}\b",
        check: |_| true,
    },
    Pattern {
        id: "phone",
        label: "Phone Numbers",
        regex: r"(?:\+\d{1,3}[ .\-]?)?(?:\(\d{1,4}\)[ .\-]?)?\b\d{2,4}(?:[ .\-]\d{2,4}){1,4}\b",
        check: is_phone,
    },
    Pattern { id: "ssn", label: "US Social Security Numbers", regex: r"\b\d{3}[ \-]\d{2}[ \-]\d{4}\b", check: is_ssn },
    Pattern { id: "card", label: "Credit Card Numbers", regex: r"\b\d(?:[ \-]?\d){12,18}\b", check: is_card },
    Pattern {
        id: "date",
        label: "Dates",
        regex: r"\b(?:\d{1,2}[./\-]\d{1,2}[./\-](?:\d{4}|\d{2})|\d{4}[./\-]\d{1,2}[./\-]\d{1,2}|(?:\d{1,2}\.? )?(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|June?|July?|Aug(?:ust)?|Sep(?:t(?:ember)?)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)\.? (?:\d{1,2}(?:st|nd|rd|th)?,? )?\d{4})\b",
        check: is_date,
    },
    Pattern {
        id: "ip",
        label: "IP Addresses",
        regex: r"\b\d{1,3}(?:\.\d{1,3}){3}\b|\b(?:[0-9A-Fa-f]{0,4}:){2,7}[0-9A-Fa-f]{0,4}\b",
        check: |s| s.parse::<std::net::IpAddr>().is_ok(),
    },
    Pattern { id: "iban", label: "Bank Accounts (IBAN)", regex: r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b", check: is_iban },
];

#[derive(Debug, Clone, Serialize)]
pub struct PatternInfo {
    pub id: &'static str,
    pub label: &'static str,
}

pub fn patterns() -> Vec<PatternInfo> {
    PATTERNS.iter().map(|p| PatternInfo { id: p.id, label: p.label }).collect()
}

/// Matches of the named patterns and of custom regular expressions, in page order.
pub fn find(view: &RenderDoc, names: &[String], custom: &[String], pages: std::ops::Range<usize>, limit: usize) -> Result<Vec<SearchHit>> {
    let mut out: Vec<SearchHit> = vec![];
    let mut run = |regex: &str, check: fn(&str) -> bool| -> Result<()> {
        let query = SearchQuery { text: regex.into(), regex: true, match_case: true, whole_word: false };
        out.extend(view.search(&query, pages.clone(), limit)?.into_iter().filter(|h| check(&h.text)));
        Ok(())
    };
    for name in names {
        let p = PATTERNS
            .iter()
            .find(|p| p.id == name)
            .ok_or_else(|| Error::Invalid(format!("There is no pattern called \"{name}\".")))?;
        run(p.regex, p.check)?;
    }
    for c in custom.iter().filter(|c| !c.trim().is_empty()) {
        run(c, |_| true)?;
    }
    // Longest first at each place; drop anything already covered by an earlier match.
    out.sort_by_key(|h| (h.page, h.start, std::cmp::Reverse(h.end)));
    let mut last = (usize::MAX, 0);
    out.retain(|h| {
        let covered = h.page == last.0 && h.end <= last.1;
        if !covered {
            last = (h.page, h.end);
        }
        !covered
    });
    out.truncate(limit);
    Ok(out)
}

fn digits(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}

fn is_phone(s: &str) -> bool {
    let n = digits(s).len();
    (7..=15).contains(&n) && !is_ssn(s) && !is_date(s) && s.parse::<std::net::IpAddr>().is_err()
        && !(n >= 13 && is_card(s))
}

fn is_ssn(s: &str) -> bool {
    let p: Vec<&str> = s.split([' ', '-']).collect();
    p.iter().map(|x| x.len()).eq([3, 2, 4]) && !matches!(p[0], "000" | "666") && !p[0].starts_with('9') && p[1] != "00" && p[2] != "0000"
}

fn is_date(s: &str) -> bool {
    if s.chars().any(|c| c.is_alphabetic()) {
        return true;
    }
    let p: Vec<u32> = s.split(['.', '/', '-']).filter_map(|x| x.parse().ok()).collect();
    let [a, b, c] = p[..] else { return false };
    let day = |d: u32, m: u32| (1..=31).contains(&d) && (1..=12).contains(&m);
    if a > 31 { (1000..3000).contains(&a) && (day(c, b) || day(b, c)) } else { day(a, b) || day(b, a) }
}

/// Luhn checksum.
fn is_card(s: &str) -> bool {
    let d = digits(s);
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| if i % 2 == 1 { x * 2 - if x > 4 { 9 } else { 0 } } else { x })
        .sum();
    (13..=19).contains(&d.len()) && d[0] != 0 && sum % 10 == 0
}

/// ISO 13616 checksum: the number modulo 97 is 1.
fn is_iban(s: &str) -> bool {
    let c: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&c.len()) {
        return false;
    }
    let mut rest = 0u32;
    for c in c[4..].iter().chain(&c[..4]) {
        let Some(v) = c.to_digit(36) else { return false };
        rest = if v > 9 { (rest * 100 + v) % 97 } else { (rest * 10 + v) % 97 };
    }
    rest == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_tell_real_numbers_from_look_alikes() {
        assert!(is_card("4111 1111 1111 1111") && !is_card("4111 1111 1111 1112"));
        assert!(is_iban("DE89 3704 0044 0532 0130 00") && !is_iban("DE88 3704 0044 0532 0130 00"));
        assert!(is_ssn("123-45-6789") && !is_ssn("000-45-6789"));
        assert!(is_date("24.12.2025") && is_date("2025-02-28") && !is_date("99/99/2025"));
        assert!(is_phone("555-010-4477") && is_phone("+47 22 33 44 55") && !is_phone("123-45-6789"));
    }
}
