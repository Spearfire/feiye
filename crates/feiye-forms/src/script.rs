//! Recognises and writes the scripts Acrobat's own dialogs produce. Nothing is ever executed:
//! a script that is not a plain call to a known `AF*` function only gets reported.

use crate::calc::Expr;
use crate::model::{Calculate, Format, Op, Special};
use feiye_doc::lopdf::{dictionary, Dictionary, Document, Object};
use feiye_doc::{structure as st, text};

/// `AFDate_Format(i)` and `AFTime_Format(i)` pattern tables.
const DATES: [&str; 14] = [
    "m/d", "m/d/yy", "mm/dd/yy", "mm/yy", "d-mmm", "d-mmm-yy", "dd-mmm-yy", "yy-mm-dd", "mmm-yy", "mmmm-yy",
    "mmm d, yyyy", "mmmm d, yyyy", "m/d/yy h:MM tt", "m/d/yy HH:MM",
];
const TIMES: [&str; 4] = ["HH:MM", "h:MM tt", "HH:MM:ss", "h:MM:ss tt"];

#[derive(Debug, Clone, Default)]
pub struct Scripts {
    pub format: Option<Format>,
    pub range: Option<[Option<f64>; 2]>,
    pub calculate: Option<Calculate>,
    pub custom: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Num(f64),
    Str(String),
    Bool(bool),
    List(Vec<String>),
    Nothing,
}

impl Arg {
    fn num(&self) -> f64 {
        match self {
            Arg::Num(n) => *n,
            Arg::Bool(b) => *b as u8 as f64,
            Arg::Str(s) => s.trim().parse().unwrap_or(0.0),
            _ => 0.0,
        }
    }
    fn truthy(&self) -> bool {
        match self {
            Arg::Str(s) => !s.is_empty(),
            a => a.num() != 0.0,
        }
    }
    fn text(&self) -> String {
        match self {
            Arg::Str(s) => s.clone(),
            Arg::Num(n) => n.to_string(),
            _ => String::new(),
        }
    }
}

struct Call {
    name: String,
    args: Vec<Arg>,
}

/// Reads the scripts of one field. `owners` are the field and widget dictionaries, most specific last.
pub fn read(doc: &Document, owners: &[&Dictionary]) -> Scripts {
    let mut out = Scripts::default();
    let mut keystroke = None;
    for d in owners {
        // What a button does when clicked.
        if st::dict(doc, d, "A").and_then(|a| source(doc, a)).is_some() {
            out.custom = true;
        }
        let Some(aa) = st::dict(doc, d, "AA") else { continue };
        for (key, _) in aa.iter() {
            let key = String::from_utf8_lossy(key).into_owned();
            let Some(js) = st::dict(doc, aa, &key).and_then(|a| source(doc, a)) else { continue };
            let known = match key.as_str() {
                "F" => format_of(&js).map(|f| out.format = Some(f)),
                "K" => format_of(&js).map(|f| keystroke = Some(f)),
                "V" => range_of(&js).map(|r| out.range = Some(r)),
                "C" => calculation_of(&js).map(|c| out.calculate = Some(c)),
                _ => None,
            };
            out.custom |= known.is_none();
        }
    }
    out.format = out.format.or(keystroke);
    out
}

/// JavaScript text of an action, `None` when it is another kind of action or blank.
fn source(doc: &Document, action: &Dictionary) -> Option<String> {
    let js = match st::get(doc, action, "JS")? {
        Object::Stream(s) => text::decode(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())),
        o => text::of(o)?,
    };
    (!js.trim().is_empty()).then_some(js)
}

fn single(js: &str) -> Option<Call> {
    let mut calls = Lexer::new(js).calls()?;
    (calls.len() == 1).then(|| calls.remove(0))
}

fn format_of(js: &str) -> Option<Format> {
    let c = single(js)?;
    let arg = |i: usize| c.args.get(i).unwrap_or(&Arg::Nothing);
    let small = |i: usize, max: f64| arg(i).num().clamp(0.0, max);
    let pattern = |table: &[&str]| table.get(arg(0).num() as usize).map(|s| s.to_string());
    let nonempty = |s: String| (!s.trim().is_empty()).then_some(s);
    Some(match c.name.as_str() {
        "AFNumber_Format" | "AFNumber_Keystroke" => Format::Number {
            decimals: small(0, 15.0) as u32,
            separator: small(1, 4.0) as u8,
            negative: small(2, 4.0) as u8,
            currency: arg(4).text(),
            prepend: arg(5).truthy(),
        },
        "AFPercent_Format" | "AFPercent_Keystroke" => {
            Format::Percent { decimals: small(0, 15.0) as u32, separator: small(1, 4.0) as u8 }
        }
        "AFDate_FormatEx" | "AFDate_KeystrokeEx" => Format::Date { pattern: nonempty(arg(0).text())? },
        "AFDate_Format" | "AFDate_Keystroke" => Format::Date { pattern: pattern(&DATES)? },
        "AFTime_FormatEx" | "AFTime_KeystrokeEx" => Format::Time { pattern: nonempty(arg(0).text())? },
        "AFTime_Format" | "AFTime_Keystroke" => Format::Time { pattern: pattern(&TIMES)? },
        "AFSpecial_Format" | "AFSpecial_Keystroke" => {
            let all = [Special::Zip, Special::Zip4, Special::Phone, Special::Ssn];
            Format::Special { which: *all.get(arg(0).num() as usize)? }
        }
        "AFSpecial_KeystrokeEx" => Format::Mask { mask: nonempty(arg(0).text())? },
        _ => return None,
    })
}

fn range_of(js: &str) -> Option<[Option<f64>; 2]> {
    let c = single(js)?;
    if c.name != "AFRange_Validate" || c.args.len() < 4 {
        return None;
    }
    let bound = |on: usize| c.args[on].truthy().then(|| c.args[on + 1].num());
    Some([bound(0), bound(2)])
}

fn calculation_of(js: &str) -> Option<Calculate> {
    if let Some(expr) = js.split_once("BVCALC").and_then(|(_, rest)| rest.split_once("EVCALC")).map(|(e, _)| e.trim()) {
        return Expr::parse(expr).ok().map(|_| Calculate::Expr { expr: expr.to_string() });
    }
    let c = single(js)?;
    if c.name != "AFSimple_Calculate" {
        return None;
    }
    let op = match c.args.first()?.text().to_uppercase().as_str() {
        "SUM" => Op::Sum,
        "PRD" => Op::Product,
        "AVG" => Op::Average,
        "MIN" => Op::Min,
        "MAX" => Op::Max,
        _ => return None,
    };
    let fields = match c.args.get(1)? {
        Arg::List(l) => l.clone(),
        Arg::Str(s) => s.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        _ => return None,
    };
    Some(Calculate::Simple { op, fields })
}

// ---- writing ---------------------------------------------------------------

fn action(js: String) -> Object {
    dictionary! { "S" => "JavaScript", "JS" => text::string(&js) }.into()
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The keystroke and format actions (`/K`, `/F`).
pub fn format_actions(f: &Format) -> (Object, Object) {
    let pair = |name: &str, suffix: &str, args: String| {
        (action(format!("{name}_Keystroke{suffix}({args});")), action(format!("{name}_Format{suffix}({args});")))
    };
    match f {
        Format::Number { decimals, separator, negative, currency, prepend } => {
            pair("AFNumber", "", format!("{decimals}, {separator}, {negative}, 0, {}, {prepend}", quote(currency)))
        }
        Format::Percent { decimals, separator } => pair("AFPercent", "", format!("{decimals}, {separator}")),
        Format::Date { pattern } => pair("AFDate", "Ex", quote(pattern)),
        // Acrobat has no AFTime_KeystrokeEx for custom patterns; the four standard ones have an index.
        Format::Time { pattern } => match TIMES.iter().position(|t| t == pattern) {
            Some(i) => pair("AFTime", "", i.to_string()),
            None => pair("AFTime", "Ex", quote(pattern)),
        },
        Format::Special { which } => pair("AFSpecial", "", (*which as u8).to_string()),
        Format::Mask { mask } => {
            let js = format!("AFSpecial_KeystrokeEx({});", quote(mask));
            (action(js.clone()), action(js))
        }
    }
}

pub fn range_action([lo, hi]: [Option<f64>; 2]) -> Object {
    let one = |v: Option<f64>| format!("{}, {}", v.is_some(), v.unwrap_or(0.0));
    action(format!("AFRange_Validate({}, {});", one(lo), one(hi)))
}

pub fn calculate_action(c: &Calculate) -> feiye_core::Result<Object> {
    Ok(action(match c {
        Calculate::Simple { op, fields } => {
            let op = match op {
                Op::Sum => "SUM",
                Op::Product => "PRD",
                Op::Average => "AVG",
                Op::Min => "MIN",
                Op::Max => "MAX",
            };
            let list: Vec<String> = fields.iter().map(|f| quote(f)).collect();
            format!("AFSimple_Calculate(\"{op}\", new Array ({}));", list.join(", "))
        }
        Calculate::Expr { expr } => {
            let js = Expr::parse(expr)?.to_js(&quote);
            format!("/** BVCALC {} EVCALC **/ event.value={js};", expr.trim())
        }
    }))
}

// ---- a tiny reader for call statements --------------------------------------

struct Lexer {
    c: Vec<char>,
    i: usize,
}

impl Lexer {
    fn new(s: &str) -> Self {
        Lexer { c: s.chars().collect(), i: 0 }
    }
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn starts(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, ch)| self.c.get(self.i + k) == Some(&ch))
    }
    /// Skips spaces and comments.
    fn skip(&mut self) {
        loop {
            while self.peek().is_some_and(char::is_whitespace) {
                self.i += 1;
            }
            if self.starts("//") {
                while self.peek().is_some_and(|c| c != '\n' && c != '\r') {
                    self.i += 1;
                }
            } else if self.starts("/*") {
                self.i += 2;
                while self.i < self.c.len() && !self.starts("*/") {
                    self.i += 1;
                }
                self.i += 2;
            } else {
                return;
            }
        }
    }
    fn eat(&mut self, ch: char) -> bool {
        self.skip();
        let hit = self.peek() == Some(ch);
        self.i += hit as usize;
        hit
    }
    fn word(&mut self) -> String {
        self.skip();
        let from = self.i;
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            self.i += 1;
        }
        self.c[from.min(self.c.len())..self.i.min(self.c.len())].iter().collect()
    }

    /// The whole script as call statements, or `None` if it is anything else.
    fn calls(mut self) -> Option<Vec<Call>> {
        let mut out = vec![];
        loop {
            while self.eat(';') {}
            if self.i >= self.c.len() {
                return Some(out);
            }
            let name = self.word();
            if name.is_empty() || !self.eat('(') {
                return None;
            }
            out.push(Call { name, args: self.args(')', 0)? });
        }
    }
    fn args(&mut self, end: char, depth: u8) -> Option<Vec<Arg>> {
        let mut out = vec![];
        if depth > 4 || self.eat(end) {
            return (depth <= 4).then_some(out);
        }
        loop {
            out.push(self.arg(depth)?);
            if self.eat(end) {
                return Some(out);
            }
            if !self.eat(',') {
                return None;
            }
        }
    }
    fn arg(&mut self, depth: u8) -> Option<Arg> {
        self.skip();
        let list = |v: Vec<Arg>| Arg::List(v.iter().map(Arg::text).collect());
        match self.peek()? {
            q @ ('"' | '\'') => {
                self.i += 1;
                self.string(q).map(Arg::Str)
            }
            '[' => {
                self.i += 1;
                self.args(']', depth + 1).map(list)
            }
            c if c.is_ascii_digit() || matches!(c, '-' | '+' | '.') => {
                let from = self.i;
                self.i += 1;
                while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '.') {
                    self.i += 1;
                }
                self.c[from..self.i].iter().collect::<String>().parse().ok().map(Arg::Num)
            }
            _ => match self.word().as_str() {
                "true" => Some(Arg::Bool(true)),
                "false" => Some(Arg::Bool(false)),
                "null" | "undefined" => Some(Arg::Nothing),
                w @ ("new" | "Array") => {
                    if w == "new" && self.word() != "Array" {
                        return None;
                    }
                    self.eat('(').then(|| self.args(')', depth + 1).map(list)).flatten()
                }
                _ => None,
            },
        }
    }
    fn string(&mut self, quote: char) -> Option<String> {
        let mut out = String::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            if c == quote {
                return Some(out);
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            let e = self.peek()?;
            self.i += 1;
            let hex = |s: &mut Self, n: usize| {
                let h: String = s.c.get(s.i..s.i + n)?.iter().collect();
                s.i += n;
                char::from_u32(u32::from_str_radix(&h, 16).ok()?)
            };
            out.push(match e {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => hex(self, 4)?,
                'x' => hex(self, 2)?,
                // Octal, which Acrobat uses for currency signs in older files.
                '0'..='7' => {
                    let mut v = e.to_digit(8)?;
                    for _ in 0..2 {
                        let Some(d) = self.peek().and_then(|c| c.to_digit(8)) else { break };
                        v = v * 8 + d;
                        self.i += 1;
                    }
                    text::decode(&[v as u8]).chars().next()?
                }
                c => c,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_only_plain_calls() {
        assert_eq!(
            format_of("/* x */ AFNumber_Format(2, 0, 0, 0, \"\\u20ac \", true);"),
            Some(Format::Number { decimals: 2, separator: 0, negative: 0, currency: "€ ".into(), prepend: true })
        );
        assert_eq!(format_of("AFDate_Format(2)"), Some(Format::Date { pattern: "mm/dd/yy".into() }));
        for js in ["if (x) AFDate_Format(2)", "AFDate_Format(2); app.alert(1)", "AFDate_Format(x)", "event.value = 3"] {
            assert_eq!(format_of(js), None, "{js}");
        }
        assert_eq!(range_of("AFRange_Validate(true, -5, false, 10);"), Some([Some(-5.0), None]));
        let c = Calculate::Simple { op: Op::Average, fields: vec!["a.b".into(), "c \"d\"".into()] };
        assert_eq!(calculation_of("AFSimple_Calculate(\"AVG\", new Array (\"a.b\", 'c \"d\"'));"), Some(c));
        assert_eq!(
            calculation_of("/** BVCALC a * (b+2) EVCALC **/ event.value=whatever"),
            Some(Calculate::Expr { expr: "a * (b+2)".into() })
        );
    }

    #[test]
    fn what_we_write_we_read_back() {
        let js = |o: Object| source(&Document::new(), st::as_dict(&o).unwrap()).unwrap();
        for f in [
            Format::Number { decimals: 0, separator: 3, negative: 2, currency: " kr\"\\".into(), prepend: false },
            Format::Percent { decimals: 1, separator: 2 },
            Format::Date { pattern: "dd.mm.yyyy".into() },
            Format::Time { pattern: "h:MM tt".into() },
            Format::Time { pattern: "HH.MM".into() },
            Format::Special { which: Special::Phone },
            Format::Mask { mask: "AA-999".into() },
        ] {
            let (k, v) = format_actions(&f);
            assert_eq!(format_of(&js(k)), Some(f.clone()));
            assert_eq!(format_of(&js(v)), Some(f));
        }
        assert_eq!(range_of(&js(range_action([None, Some(2.5)]))), Some([None, Some(2.5)]));
    }
}
