//! Finding things people usually want to redact.
//!
//! Every kind has one expression for each way it is commonly written, because one for all of them
//! would run on into the next number. A check then weeds out look-alikes.

use feiye_core::{Error, Result};
use feiye_render::{RenderDoc, SearchHit, SearchQuery};
use serde::Serialize;

struct Pattern {
    id: &'static str,
    label: &'static str,
    /// See [`expand`] for the short forms.
    ways: &'static [&'static str],
    check: fn(&SearchHit) -> bool,
}

const PATTERNS: [Pattern; 9] = [
    Pattern {
        id: "email",
        label: "Email Addresses",
        ways: &[
            r"(?i)[\p{L}\p{N}_][\p{L}\p{N}._%+'’&=\-]*@(?:[\p{L}\p{N}][\p{L}\p{N}\-]*\.)+(?:xn--[a-z0-9\-]+|\p{L}{2,24})\b",
            // jane [at] example [dot] com
            r"(?i)\b[a-z0-9._%+\-]+\s?[\[({]\s?at\s?[\])}]\s?[a-z0-9\-]+(?:(?:\.|\s?[\[({]\s?dot\s?[\])}]\s?)[a-z0-9\-]+)+\b",
        ],
        check: |_| true,
    },
    Pattern {
        id: "phone",
        label: "Phone Numbers",
        ways: &[
            // North America, with and without country code and extension
            r"(?i)(?:\+1<sep>?|\b1<sep>)?(?:\(\d{3}\) ?|\b\d{3}<sep>)\d{3}<sep>\d{4}\b(?:,? ?(?:x|ext\.?|extension|poste) ?\d{1,6}\b)?",
            r"\b[2-9]\d{2}[2-9]\d{6}\b",
            r"\b[2-9]\d{2}<dash>\d{4}\b",
            // Anywhere, with country code or with a leading zero
            r"\+\d{1,3}<sep>?(?:\(\d{1,4}\)<sep>?)?\d{1,4}(?:(?:<sep>|/)?\d{2,4}){1,5}\b",
            r"(?:\(0\d{1,4}\) ?|\b0\d{1,4}(?:<sep>|/))\d{2,8}(?:<sep>\d{2,4}){0,4}\b",
        ],
        check: |h| {
            // Groups that begin with a zero are also found in the middle of long numbers.
            let inner = h.text.starts_with('0') && h.before.trim_end().ends_with(|c: char| c.is_ascii_digit());
            is_phone(&h.text) && !inner && !glued(h, "-.")
        },
    },
    Pattern {
        id: "date",
        label: "Dates",
        ways: &[
            // 12/03/2004, 3.12.04, 12 / 03 / 2004, 2004-12-03, 12/2004, 2004年12月3日
            r"\b\d{1,2}(?:[./]|<dash>)\d{1,2}(?:[./]|<dash>)(?:\d{4}|\d{2})\b",
            r"\b\d{1,2} ?/ ?\d{1,2} ?/ ?(?:\d{4}|\d{2})\b",
            r"\b\d{4}(?:[./]|<dash>)\d{1,2}(?:[./]|<dash>)\d{1,2}(?:T[\d:.]+(?:Z|[+\-]\d{2}:?\d{2})?)?\b",
            r"\b(?:0?[1-9]|1[0-2])/(?:19|20)\d{2}\b",
            r"\d{4}\s?年\s?\d{1,2}\s?月(?:\s?\d{1,2}\s?日)?",
            // Friday, December 3rd, 2004; Dec. 3 '04
            r"(?i)\b<weekday>?<month>\s{0,2}\d{1,2}(?:st|nd|rd|th)?(?:\s{0,2},\s{0,2}|\s{1,2})(?:\d{4}|['’]\d{2})\b",
            // 3 December 2004, 3rd of Dec, 2004, 03-DEC-04, 3Dec2004
            r"(?i)\b<weekday>?\d{1,2}(?:st|nd|rd|th|er|\.)?(?:\s{1,2}(?:day\s)?of)?(?:[\s/.]|<dash>){0,2}<month>(?:(?:[\s,/.]|<dash>){0,3}\d{4}|\s?['’]\d{2}|(?:/|<dash>)\d{2})\b",
            // December 2004
            r"(?i)\b<month>,?\s{1,2}(?:of\s)?\d{4}\b",
            // December 3, 3 December
            r"(?i)\b<weekday>?<month>\s{1,2}\d{1,2}(?:st|nd|rd|th)?\b",
            r"(?i)\b<weekday>?\d{1,2}(?:st|nd|rd|th|er)?(?:\s{1,2}of)?\s{1,2}<month>",
        ],
        check: |h| {
            let whole = !h.after.starts_with(char::is_alphanumeric) || h.text.ends_with(['月', '日']);
            // A date between two dates of a range is one, a piece of a version or a part number is not.
            let same: String = plain(&h.text).chars().filter(|c| "./-".contains(*c)).take(1).collect();
            whole && is_date(&h.text) && !(h.text.starts_with(|c: char| c.is_ascii_digit()) && glued(h, &same))
        },
    },
    Pattern {
        id: "card",
        label: "Credit Card Numbers",
        ways: &[
            r"\b\d{4}<sep>?\d{4}<sep>?\d{4}<sep>?\d{4}\b",
            r"\b\d{4}<sep>?\d{4}<sep>?\d{4}<sep>?\d{4}<sep>?\d{3}\b",
            // American Express, Diners Club
            r"\b3\d{3}<sep>?\d{6}<sep>?\d{4,5}\b",
            r"\b[2-68]\d{12,18}\b",
        ],
        check: |h| is_card(&h.text),
    },
    Pattern {
        id: "ssn",
        label: "US Social Security Numbers",
        ways: &[r"\b\d{3}<gap>\d{2}<gap>\d{4}\b", r"\b\d{9}\b"],
        check: |h| is_ssn(&h.text) && !glued(h, "-.") && (h.text.len() > 9 || named(h, &["ssn", "social security"])),
    },
    Pattern {
        id: "sin",
        label: "Canadian Social Insurance Numbers",
        ways: &[r"\b\d{3}<sep>\d{3}<sep>\d{3}\b", r"\b\d{9}\b"],
        check: |h| {
            // Hyphens are how it is written. With spaces it could be any large number, so its checksum decides.
            let sure = named(h, &["sin", "social insurance", "nas", "assurance sociale"]);
            let hyphens = plain(&h.text).matches('-').count() == 2;
            let long = h.text.chars().count() > 9;
            !glued(h, "-.,") && (sure || long && (hyphens || luhn(&digits(&h.text))))
        },
    },
    Pattern {
        id: "nino",
        label: "UK National Insurance Numbers",
        ways: &[r"\b[A-CEGHJ-PR-TW-Z][A-CEGHJ-NPR-TW-Z]<gap>?\d{2}<gap>?\d{2}<gap>?\d{2}<gap>?[A-D]\b"],
        check: |h| !["BG", "GB", "KN", "NK", "NT", "TN", "ZZ"].iter().any(|p| h.text.starts_with(p)),
    },
    Pattern { id: "iban", label: "Bank Accounts (IBAN)", ways: &[], check: |h| is_iban(&h.text) },
    Pattern {
        id: "ip",
        label: "IP Addresses",
        ways: &[
            r"\b\d{1,3}(?:\.\d{1,3}){3}\b",
            r"\b[0-9A-Fa-f]{1,4}(?::{1,2}[0-9A-Fa-f]{1,4}){1,7}\b",
            r"::(?:[0-9A-Fa-f]{1,4}:){0,6}[0-9A-Fa-f]{1,4}\b",
        ],
        check: |h| is_ip(&h.text) && h.text.contains(|c: char| c.is_ascii_digit()) && !glued(h, "."),
    },
];

/// How long an account number is in each country (ISO 13616 registry).
const IBAN: [(usize, &str); 18] = [
    (15, "NO"),
    (16, "BE"),
    (18, "DK|FI|FO|GL|NL"),
    (19, "MK|SI"),
    (20, "AT|BA|EE|KZ|LT|LU|XK"),
    (21, "CH|HR|LI|LV"),
    (22, "BG|BH|CR|DE|GB|GE|IE|ME|RS|VA"),
    (23, "AE|IL|IQ|TL"),
    (24, "AD|CZ|ES|MD|PK|RO|SA|SE|SK|TN|VG"),
    (25, "LY|PT|ST"),
    (26, "IS|TR"),
    (27, "FR|GR|IT|MC|MR|SM"),
    (28, "AL|AZ|BY|CY|DO|EG|GT|HU|LB|NI|PL|SV"),
    (29, "BR|PS|QA|UA"),
    (30, "JO|KW|MU"),
    (31, "MT|SC"),
    (32, "LC"),
    (33, "RU"),
];

const MONTHS: &str = "(?:January|February|March|April|May|June|July|August|September|October|November|December|\
    janvier|f[ée]vrier|mars|avril|mai|juin|juillet|ao[ûu]t|septembre|octobre|novembre|d[ée]cembre|\
    (?:Jan|Feb|Mar|Apr|Jun|Jul|Aug|Sept?|Oct|Nov|Dec|janv|f[ée]vr|avr|juil|d[ée]c)\\.?)";
const WEEKDAYS: &str = "(?:(?:(?:Mon|Tues|Wednes|Thurs|Fri|Satur|Sun)day|(?:Mon|Tues?|Wed|Thu(?:rs)?|Fri|Sat|Sun)\\.?),?\\s{1,2})";

/// Fills in the short forms. PDFs hold many kinds of hyphens and spaces that look alike.
fn expand(way: &str) -> String {
    way.replace("<sep>", r"[ \xA0.\-‐-―−]")
        .replace("<gap>", r"[ \xA0\-‐-―−]")
        .replace("<dash>", r"[\-‐-―−]")
        .replace("<month>", MONTHS)
        .replace("<weekday>", WEEKDAYS)
}

fn ways(p: &Pattern) -> Vec<String> {
    if p.id == "iban" {
        let each = IBAN.map(|(n, lands)| format!(r"(?:{lands})\d{{2}}(?: ?[A-Z0-9]){{{}}}", n - 4));
        return vec![format!(r"\b(?:{})\b", each.join("|"))];
    }
    p.ways.iter().map(|w| expand(w)).collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct PatternInfo {
    pub id: &'static str,
    pub label: &'static str,
}

pub fn patterns() -> Vec<PatternInfo> {
    PATTERNS.iter().map(|p| PatternInfo { id: p.id, label: p.label }).collect()
}

/// Matches of the named patterns and of what the user typed, in page order.
pub fn find(view: &RenderDoc, names: &[String], own: &[SearchQuery], pages: std::ops::Range<usize>, limit: usize) -> Result<Vec<SearchHit>> {
    let mut out: Vec<SearchHit> = vec![];
    for name in names {
        let p = PATTERNS
            .iter()
            .find(|p| p.id == name)
            .ok_or_else(|| Error::Invalid(format!("There is no pattern called \"{name}\".")))?;
        for text in ways(p) {
            let query = SearchQuery { text, regex: true, match_case: true, whole_word: false };
            out.extend(view.search(&query, pages.clone(), limit)?.into_iter().filter(|h| (p.check)(h)));
        }
    }
    for q in own.iter().filter(|q| !q.text.trim().is_empty()) {
        out.extend(view.search(q, pages.clone(), limit)?);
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

/// With one kind of hyphen and of space.
fn plain(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '\u{2010}'..='\u{2015}' | '\u{2212}') { '-' } else if c.is_whitespace() { ' ' } else { c }).collect()
}

fn digits(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}

/// Whether it is only a piece of a longer number, which goes on after one of `signs`.
fn glued(h: &SearchHit, signs: &str) -> bool {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let (before, after) = (plain(&h.before), plain(&h.after));
    let (mut left, mut right) = (before.chars().rev(), after.chars());
    let sign = |c: Option<char>| c.is_some_and(|c| signs.contains(c));
    sign(left.next()) && digit(left.next()) || sign(right.next()) && digit(right.next())
}

/// Whether the words just before it say what it is.
fn named(h: &SearchHit, names: &[&str]) -> bool {
    let before = format!(" {} ", h.before.to_lowercase().replace(|c: char| !c.is_alphanumeric(), " "));
    names.iter().any(|n| before.contains(&format!(" {n} ")))
}

fn is_ip(s: &str) -> bool {
    s.parse::<std::net::IpAddr>().is_ok()
}

fn is_phone(s: &str) -> bool {
    let main = s.to_lowercase();
    let main = main.split(['x', 'e', 'p']).next().unwrap_or_default();
    let d = digits(main);
    let sin = d.len() == 9 && !s.starts_with('+') && luhn(&d) && plain(main).split([' ', '-', '.']).map(str::len).eq([3, 3, 3]);
    let least = if main.starts_with('0') { 9 } else { 7 };
    (least..=15).contains(&d.len()) && !is_ssn(s) && !is_date(s) && !is_ip(s) && !sin && !(d.len() >= 13 && is_card(s))
}

fn is_ssn(s: &str) -> bool {
    let d: String = s.chars().filter(char::is_ascii_digit).collect();
    let parts = plain(s);
    let grouped = d.len() == s.len() || parts.split([' ', '-']).map(str::len).eq([3, 2, 4]);
    d.len() == 9 && grouped && !matches!(&d[..3], "000" | "666") && !d.starts_with('9') && &d[3..5] != "00" && &d[5..] != "0000"
}

fn is_date(s: &str) -> bool {
    let s = plain(s);
    let numbers: Vec<u32> = s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
    let year = |y: u32| (1000..3000).contains(&y);
    let day = |d: u32, m: u32| (1..=31).contains(&d) && (1..=12).contains(&m);
    if s.contains('年') {
        return year(numbers[0]) && day(numbers.get(2).copied().unwrap_or(1), numbers[1]);
    }
    if s.contains(|c: char| c.is_alphabetic() && c != 'T' && c != 'Z') {
        // "you may 3 times" is no date; French writes its months in lower case, after the day.
        let bare = !numbers.iter().any(|&n| n > 31) && !s.contains(['\'', '’', '-', '/']);
        return match numbers[..] {
            [y] if y > 31 => year(y),
            [d] => (1..=31).contains(&d) && !s.starts_with(char::is_lowercase),
            [d, y] => (1..=31).contains(&d) && !bare && (y < 100 || year(y)),
            _ => false,
        };
    }
    let signs: Vec<char> = s.chars().filter(|c| "./-".contains(*c)).take(2).collect();
    let same = signs.len() == 2 && signs[0] == signs[1];
    match numbers[..] {
        [m, y] => signs == ['/'] && (1..=12).contains(&m) && year(y),
        [a, b, c, ..] if a > 31 => same && year(a) && (day(c, b) || day(b, c)),
        [a, b, c] => same && (c < 100 || year(c)) && (day(a, b) || day(b, a)),
        _ => false,
    }
}

fn luhn(d: &[u32]) -> bool {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| if i % 2 == 1 { x * 2 - if x > 4 { 9 } else { 0 } } else { x })
        .sum();
    sum % 10 == 0
}

fn is_card(s: &str) -> bool {
    let d = digits(s);
    (13..=19).contains(&d.len()) && matches!(d[0], 2..=6 | 8) && luhn(&d)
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

    /// What a pattern finds in a line, without a document around it.
    fn found(id: &str, line: &str) -> Vec<String> {
        let p = PATTERNS.iter().find(|p| p.id == id).unwrap();
        let mut all: Vec<(usize, usize)> = vec![];
        for w in ways(p) {
            for m in regex::Regex::new(&w).unwrap().find_iter(line) {
                let hit = SearchHit {
                    page: 0, start: m.start(), end: m.end(), rects: vec![],
                    before: line[..m.start()].into(), text: m.as_str().into(), after: line[m.end()..].into(),
                };
                if (p.check)(&hit) {
                    all.push((m.start(), m.end()));
                }
            }
        }
        all.sort_by_key(|&(a, b)| (a, std::cmp::Reverse(b)));
        let mut end = 0;
        all.retain(|&(_, b)| b > end && { end = b; true });
        all.into_iter().map(|(a, b)| line[a..b].to_string()).collect()
    }

    #[test]
    fn every_common_way_of_writing_is_found_whole() {
        let cases: [(&str, &[&str]); 9] = [
            ("email", &["jane@example.com", "Jane.O'Neil+news@mail.example.co.uk", "josé@exämple.de", "jane [at] example [dot] com", "a_b-c@sub-domain.example.museum"]),
            ("phone", &[
                "604-555-0123", "(604) 555-0123", "604.555.0123", "604 555 0123", "6045550123", "+1 604 555 0123", "+1 (604) 555-0123",
                "1-800-555-0199", "+16045550123", "604-555-0123 ext. 45", "604‑555‑0123", "555-0178", "020 7946 0958", "+44 20 7946 0958",
                "+33 1 23 45 67 89", "01 23 45 67 89", "+49 (0)30 123456", "030/1234567", "+86 138 0013 8000", "+61 2 9374 4000",
            ]),
            ("date", &[
                "Dec 3, 2004", "Dec. 3, 2004", "December 3, 2004", "December 3rd, 2004", "DECEMBER 3, 2004", "December 3 2004", "Dec 3 '04",
                "3 Dec 2004", "3 December 2004", "3rd of December, 2004", "3rd December 2004", "03-Dec-2004", "03-DEC-04", "3Dec2004",
                "Friday, December 3, 2004", "Fri, 3 Dec 2004", "12/03/2004", "03/12/2004", "12/3/04", "12-03-2004", "03.12.2004", "12 / 03 / 2004",
                "2004-12-03", "2004/12/03", "2004.12.03", "2004-12-03T10:15:00Z", "December 2004", "Sept. 2004", "12/2004", "December 3", "3 December",
                "3 décembre 2004", "1er mai 2004", "2004年12月3日",
            ]),
            ("card", &[
                "4111 1111 1111 1111", "4111-1111-1111-1111", "4111111111111111", "5555 5555 5555 4444", "2223 0031 2200 3222",
                "3782 822463 10005", "378282246310005", "3056 930902 5904", "6011 1111 1111 1117", "4222222222222",
            ]),
            ("ssn", &["123-45-6789", "123 45 6789", "123‑45‑6789"]),
            ("sin", &["046-454-286", "046 454 286", "123-456-789", "130.692.544"]),
            ("nino", &["AB123456C", "AB 12 34 56 C"]),
            ("iban", &["DE89 3704 0044 0532 0130 00", "GB29NWBK60161331926819", "FR14 2004 1010 0505 0001 3M02 606", "NO93 8601 1117 947"]),
            ("ip", &["192.168.1.20", "2001:db8::ff00:42:8329", "::1", "fe80::1"]),
        ];
        let mut wrong = vec![];
        for (id, list) in cases {
            for text in list {
                for line in [format!("Before {text} after."), format!("{text}, NEXT"), format!("({text})")] {
                    let got = found(id, &line);
                    if got != [*text] {
                        wrong.push(format!("{id} in {line:?}: {got:?}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(found("card", "4111 1111 1111 1111 123 12/27"), ["4111 1111 1111 1111"], "the code behind it does not hide it");
        assert_eq!(found("date", "from 01/02/2024-03/02/2024"), ["01/02/2024", "03/02/2024"]);
        assert_eq!(found("ssn", "SSN: 123456789"), ["123456789"]);
        assert_eq!(found("sin", "SIN 046454286"), ["046454286"]);
        assert_eq!(found("iban", "DE89 3704 0044 0532 0130 00 BANK CODE"), ["DE89 3704 0044 0532 0130 00"]);
    }

    #[test]
    fn look_alikes_are_left_alone() {
        let cases: [(&str, &[&str]); 8] = [
            ("email", &["@example", "jane@", "3 @ 5.00", "jane at example"]),
            ("phone", &["123-45-6789", "2004-12-03", "12/03/2004", "192.168.100.200", "4111 1111 1111 1111", "046 454 286", "DE89 3704 0044 0532 0130 00", "1,234,567", "2004-2005", "10.1234567"]),
            ("date", &["1.2.3", "version 10.12.13.4", "99/99/2025", "13/13/2004", "you may 3 times", "May 5000", "1/2", "Marching 3, 2004", "10-20-30-40"]),
            ("card", &["4111 1111 1111 1112", "1234 5678 9012 3456", "0000 0000 0000 0000"]),
            ("ssn", &["000-45-6789", "123456789", "123-456-789", "604-555-0123"]),
            ("sin", &["123 456 789", "604-555-0123", "123-45-6789", "046454286", "1-046-454-286"]),
            ("nino", &["GB123456C", "AB12345C", "ab123456c"]),
            ("ip", &["999.1.1.1", "1.2.3.4.5", "10:30:45", "add::face"]),
        ];
        let all = cases.iter().flat_map(|(id, list)| list.iter().map(move |line| (id, line, found(id, line))));
        let wrong: Vec<_> = all.filter(|f| !f.2.is_empty()).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
