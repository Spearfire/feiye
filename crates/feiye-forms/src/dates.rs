//! Date and time patterns in Acrobat's notation: `m` is the month, `M` the minute.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Splits a pattern into runs of one letter; anything that is not a token is literal.
fn tokens(pattern: &str) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = vec![];
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        let max = match c {
            'd' | 'm' | 'y' => 4,
            'h' | 'H' | 'M' | 's' | 't' => 2,
            // A backslash makes the next letter literal.
            '\\' => {
                out.extend(chars.next().map(|c| (c, 0)));
                continue;
            }
            _ => {
                out.push((c, 0));
                continue;
            }
        };
        let mut n = 1;
        while n < max && chars.peek() == Some(&c) {
            chars.next();
            n += 1;
        }
        out.push((c, n));
    }
    out
}

fn leap(y: i64) -> bool {
    y % 4 == 0 && y % 100 != 0 || y % 400 == 0
}
fn month_days(y: i64, m: u32) -> u32 {
    match m {
        2 => 28 + leap(y) as u32,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Moment {
    pub fn now() -> Moment {
        let s = feiye_doc::text::now();
        let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse().ok()).unwrap_or(0u32);
        Moment { year: n(2, 6) as i64, month: n(6, 8), day: n(8, 10), hour: n(10, 12), minute: n(12, 14), second: n(14, 16) }
    }

    fn weekday(&self) -> usize {
        // Sakamoto's method.
        const T: [i64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y = self.year - (self.month < 3) as i64;
        let t = T[(self.month as usize).clamp(1, 12) - 1];
        (y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + t + self.day as i64).rem_euclid(7) as usize
    }

    pub fn format(&self, pattern: &str) -> String {
        let month = MONTHS[(self.month as usize).clamp(1, 12) - 1];
        let twelve = (self.hour + 11) % 12 + 1;
        let mut out = String::new();
        for (c, n) in tokens(pattern) {
            let num = |v: u32| if n >= 2 { format!("{v:02}") } else { v.to_string() };
            match (c, n) {
                (_, 0) => out.push(c),
                ('d', 4) => out += DAYS[self.weekday()],
                ('d', 3) => out += &DAYS[self.weekday()][..3],
                ('d', _) => out += &num(self.day),
                ('m', 4) => out += month,
                ('m', 3) => out += &month[..3],
                ('m', _) => out += &num(self.month),
                ('y', 3..) => out += &format!("{:04}", self.year),
                ('y', _) => out += &format!("{:02}", self.year.rem_euclid(100)),
                ('H', _) => out += &num(self.hour),
                ('h', _) => out += &num(twelve),
                ('M', _) => out += &num(self.minute),
                ('s', _) => out += &num(self.second),
                (_, 1) => out += if self.hour < 12 { "a" } else { "p" },
                _ => out += if self.hour < 12 { "am" } else { "pm" },
            }
        }
        out
    }
}

/// Reads a date the way people type it: any separators, month names, ISO dates. The pattern
/// decides the order of ambiguous numbers. Parts left out take today's year and the first day.
pub fn parse(s: &str, pattern: &str) -> Option<Moment> {
    let toks = tokens(pattern);
    let has = |letters: &str| toks.iter().any(|t| t.1 > 0 && letters.contains(t.0));
    // The numbers a person has to supply, in order.
    let mut order: Vec<char> = vec![];
    for &(c, n) in &toks {
        let c = if c == 'H' { 'h' } else { c };
        if n > 0 && (c != 'd' || n < 3) && "dmyhMs".contains(c) && !order.contains(&c) {
            order.push(c);
        }
    }

    let (mut numbers, mut month, mut pm) = (Vec::<String>::new(), None, None);
    let chars: Vec<char> = s.trim().chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let from = i;
        let run = |i: &mut usize, f: fn(&char) -> bool| {
            while *i < chars.len() && f(&chars[*i]) {
                *i += 1;
            }
        };
        if chars[i].is_ascii_digit() {
            run(&mut i, char::is_ascii_digit);
            numbers.push(chars[from..i].iter().collect());
        } else if chars[i].is_alphabetic() {
            run(&mut i, |c| c.is_alphabetic());
            let w: String = chars[from..i].iter().collect::<String>().to_lowercase();
            let is = |names: &[&str]| names.iter().position(|n| w.len() >= 3 && n.to_lowercase().starts_with(&w));
            match w.as_str() {
                "am" | "a" => pm = Some(false),
                "pm" | "p" => pm = Some(true),
                // "2nd", "de", "T" in ISO timestamps
                "st" | "nd" | "rd" | "th" | "t" | "z" => {}
                _ if is(&MONTHS).is_some() && month.is_none() => month = is(&MONTHS).map(|m| m as u32 + 1),
                _ if is(&DAYS).is_some() => {}
                _ => return None,
            }
        } else {
            i += 1;
        }
    }

    // "31122026" for a pattern without separators, or typed without them.
    let long_year = toks.iter().any(|t| t.0 == 'y' && t.1 > 2);
    let widths: Vec<usize> = order.iter().map(|c| if *c == 'y' && long_year { 4 } else { 2 }).collect();
    if let [one] = &numbers[..] {
        if order.len() > 1 && month.is_none() && one.len() == widths.iter().sum::<usize>() {
            let (mut rest, mut parts) = (one.as_str(), vec![]);
            for w in &widths {
                let (a, b) = rest.split_at(*w);
                parts.push(a.to_string());
                rest = b;
            }
            numbers = parts;
        }
    }
    if month.is_some() {
        order.retain(|c| *c != 'm');
    } else if numbers.first().is_some_and(|n| n.len() == 4) && has("d") && has("y") && has("m") {
        // Year first is always year, month, day.
        order.retain(|c| !"dmy".contains(*c));
        order.splice(0..0, ['y', 'm', 'd']);
    }
    // "March 5" typed into a day-less or year-less spot must not be misread.
    if numbers.len() > order.len() || numbers.is_empty() {
        return None;
    }

    let now = Moment::now();
    let mut m = Moment { year: now.year, month: month.unwrap_or(1), day: 1, hour: 0, minute: 0, second: 0 };
    let mut seen = String::new();
    // A bare two-part date is day and month when the year is what is missing.
    if order.len() > numbers.len() && order.contains(&'y') && order.contains(&'d') {
        let date_parts = order.iter().filter(|c| "dmy".contains(**c)).count();
        if numbers.len() < date_parts {
            order.retain(|c| *c != 'y');
        }
    }
    for (c, n) in order.iter().zip(&numbers) {
        let v: u32 = if n.len() <= 4 { n.parse().ok()? } else { return None };
        seen.push(*c);
        match c {
            'd' => m.day = v,
            'm' => m.month = v,
            'y' => {
                m.year = match n.len() {
                    // Acrobat's window: 00-49 is this century.
                    1 | 2 => v as i64 + if v < 50 { 2000 } else { 1900 },
                    4 => v as i64,
                    _ => return None,
                }
            }
            'h' => m.hour = v,
            'M' => m.minute = v,
            _ => m.second = v,
        }
    }
    // A day or month the pattern asks for has to be there.
    if has("m") && month.is_none() && !seen.contains('m') || order.contains(&'d') && !seen.contains('d') {
        return None;
    }
    if has("hH") && !has("dmy") && !seen.contains('h') {
        return None;
    }
    if let Some(pm) = pm {
        if !(1..=12).contains(&m.hour) {
            // "14:00 pm" is odd but clear.
            if !(pm && m.hour < 24 && m.hour > 12) {
                return None;
            }
        } else {
            m.hour = m.hour % 12 + if pm { 12 } else { 0 };
        }
    }
    let ok = (1..=12).contains(&m.month)
        && (1..=month_days(m.year, m.month)).contains(&m.day)
        && m.hour < 24
        && m.minute < 60
        && m.second < 60;
    ok.then_some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_type() {
        let y = Moment::now().year;
        for (typed, pattern, want) in [
            ("3/4/2026", "mm/dd/yyyy", Some("03/04/2026")),
            ("3/4/2026", "dd.mm.yyyy", Some("03.04.2026")),
            ("2026-04-03", "m/d/yy", Some("4/3/26")),
            ("4 March 2024", "mmm d, yyyy", Some("Mar 4, 2024")),
            ("March 4th, 2024", "dddd d mmmm yyyy", Some("Monday 4 March 2024")),
            ("04032026", "ddmmyyyy", Some("04032026")),
            ("29.02.2023", "dd.mm.yyyy", None),
            ("29.02.2024", "dd.mm.yyyy", Some("29.02.2024")),
            ("13/13/2024", "mm/dd/yyyy", None),
            ("hello", "mm/dd/yyyy", None),
            ("5", "mm/dd/yyyy", None),
            ("1/2/3/4", "mm/dd/yyyy", None),
            ("7/99", "mm/yy", Some("07/99")),
            ("2:05 pm", "HH:MM", Some("14:05")),
            ("14:05", "h:MM tt", Some("2:05 pm")),
            ("12:30 am", "HH:MM:ss", Some("00:30:00")),
            ("25:00", "HH:MM", None),
            ("1/2/24 5:07 pm", "m/d/yy HH:MM", Some("1/2/24 17:07")),
        ] {
            assert_eq!(parse(typed, pattern).map(|m| m.format(pattern)).as_deref(), want, "{typed} as {pattern}");
        }
        assert_eq!(parse("3/4", "mm/dd/yyyy").unwrap().year, y);
    }
}
