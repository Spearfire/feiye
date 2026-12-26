//! PDF text strings (ISO 32000 §7.9.2) and dates.

use lopdf::Object;

/// Code points PDFDocEncoding assigns differently from Latin-1.
const PDF_DOC: [(u8, char); 41] = [
    (0x18, '\u{02D8}'), (0x19, '\u{02C7}'), (0x1A, '\u{02C6}'), (0x1B, '\u{02D9}'),
    (0x1C, '\u{02DD}'), (0x1D, '\u{02DB}'), (0x1E, '\u{02DA}'), (0x1F, '\u{02DC}'),
    (0x80, '\u{2022}'), (0x81, '\u{2020}'), (0x82, '\u{2021}'), (0x83, '\u{2026}'),
    (0x84, '\u{2014}'), (0x85, '\u{2013}'), (0x86, '\u{0192}'), (0x87, '\u{2044}'),
    (0x88, '\u{2039}'), (0x89, '\u{203A}'), (0x8A, '\u{2212}'), (0x8B, '\u{2030}'),
    (0x8C, '\u{201E}'), (0x8D, '\u{201C}'), (0x8E, '\u{201D}'), (0x8F, '\u{2018}'),
    (0x90, '\u{2019}'), (0x91, '\u{201A}'), (0x92, '\u{2122}'), (0x93, '\u{FB01}'),
    (0x94, '\u{FB02}'), (0x95, '\u{0141}'), (0x96, '\u{0152}'), (0x97, '\u{0160}'),
    (0x98, '\u{0178}'), (0x99, '\u{017D}'), (0x9A, '\u{0131}'), (0x9B, '\u{0142}'),
    (0x9C, '\u{0153}'), (0x9D, '\u{0161}'), (0x9E, '\u{017E}'), (0xA0, '\u{20AC}'),
    (0xAD, '\u{00AD}'),
];

pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |b: &[u8], be: bool| {
        let u: Vec<u16> = b
            .chunks_exact(2)
            .map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&u)
    };
    match bytes {
        [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => bytes
            .iter()
            .map(|&b| PDF_DOC.iter().find(|(c, _)| *c == b).map_or(b as char, |(_, ch)| *ch))
            .collect(),
    }
}

/// ASCII stays readable; anything else becomes UTF-16BE with a byte-order mark.
pub fn encode(s: &str) -> Vec<u8> {
    if s.is_ascii() {
        return s.as_bytes().to_vec();
    }
    let mut v = vec![0xFE, 0xFF];
    v.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
    v
}

pub fn string(s: &str) -> Object {
    Object::string_literal(encode(s))
}

/// Text of a string or name object.
pub fn of(o: &Object) -> Option<String> {
    match o {
        Object::String(b, _) => Some(decode(b)),
        Object::Name(b) => Some(String::from_utf8_lossy(b).into_owned()),
        _ => None,
    }
}

/// `D:YYYYMMDDHHmmSSZ` for now, in UTC.
pub fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    date_from_unix(secs)
}

pub fn date_from_unix(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Howard Hinnant's civil-from-days.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("D:{y:04}{m:02}{d:02}{:02}{:02}{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

/// `D:20240131120000+02'00'` -> `2024-01-31T12:00:00+02:00`. Returns the input when malformed.
pub fn date_to_iso(d: &str) -> String {
    let s = d.trim_start_matches("D:");
    let n: String = s.chars().take_while(char::is_ascii_digit).collect();
    if n.len() < 4 {
        return d.to_string();
    }
    let part = |a: usize, b: usize, def: &'static str| n.get(a..b).unwrap_or(def).to_string();
    let tz: String = s[n.len()..].chars().filter(|c| "+-Z0123456789".contains(*c)).collect();
    let tz = match tz.as_bytes() {
        [b'+' | b'-', _, _, _, _, ..] => format!("{}:{}", &tz[..3], &tz[3..5]),
        [b'+' | b'-', _, _] => format!("{tz}:00"),
        [b'Z', ..] => "Z".into(),
        _ => String::new(),
    };
    format!(
        "{}-{}-{}T{}:{}:{}{tz}",
        &n[..4], part(4, 6, "01"), part(6, 8, "01"), part(8, 10, "00"), part(10, 12, "00"), part(12, 14, "00")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strings() {
        for s in ["plain", "naïve – 日本 🎵"] {
            assert_eq!(decode(&encode(s)), s);
        }
        assert_eq!(decode(&[0x93, 0xE9]), "\u{FB01}é");
    }
    #[test]
    fn dates() {
        assert_eq!(date_from_unix(951782400), "D:20000229000000Z");
        assert_eq!(date_to_iso("D:20240131120000+02'00'"), "2024-01-31T12:00:00+02:00");
        assert_eq!(date_to_iso("D:2024"), "2024-01-01T00:00:00");
    }
}
