use crate::text::HYPHEN;
use crate::{PageText, RenderDoc};
use parking_lot::Mutex;
use regex::{Match, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use core_engine::{Error, Rect, Result};

const BATCH: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub page: usize,
    pub start: usize,
    pub end: usize,
    pub rects: Vec<Rect>,
    pub before: String,
    pub text: String,
    pub after: String,
}

impl SearchQuery {
    pub fn check(&self) -> Result<()> {
        self.compile().map(drop)
    }

    /// Writes something else in place of every match, or of one of them. Says how many that were.
    pub fn replace(&self, text: &str, with: &str, only: Option<usize>) -> Result<(String, usize)> {
        let re = self.compile()?;
        let (mut out, mut at, mut count) = (String::new(), 0, 0);
        for (i, c) in re.captures_iter(text).filter(|c| !c[0].is_empty()).enumerate() {
            let Some(m) = c.get(0).filter(|_| only.is_none_or(|o| o == i)) else { continue };
            out.push_str(&text[at..m.start()]);
            if self.regex { c.expand(with, &mut out) } else { out.push_str(with) }
            at = m.end();
            count += 1;
        }
        out.push_str(&text[at..]);
        Ok((out, count))
    }

    fn compile(&self) -> Result<Regex> {
        static LAST: Mutex<Option<(SearchQuery, Regex)>> = Mutex::new(None);
        if let Some((_, re)) = LAST.lock().as_ref().filter(|l| l.0 == *self) {
            return Ok(re.clone());
        }
        let re = self.build()?;
        *LAST.lock() = Some((self.clone(), re.clone()));
        Ok(re)
    }

    fn build(&self) -> Result<Regex> {
        if self.text.trim().is_empty() {
            return Err(Error::Invalid("Enter something to search for.".into()));
        }
        let mut pattern = if self.regex {
            self.text.clone()
        } else {
            self.text.split_whitespace().map(regex::escape).collect::<Vec<_>>().join(r"\s+")
        };
        if self.whole_word {
            pattern = format!(r"\b{{start-half}}(?:{pattern})\b{{end-half}}");
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.match_case)
            .size_limit(1 << 22)
            .build()
            .map_err(|e| Error::Invalid(format!("Invalid search pattern: {e}")))
    }
}

fn haystack(t: &PageText) -> (String, Vec<usize>) {
    let mut s = String::with_capacity(t.chars.len());
    let mut map = Vec::with_capacity(t.chars.len());
    let mut joining = false;
    for (i, &c) in t.chars.iter().enumerate() {
        match c {
            HYPHEN => joining = true,
            '\r' | '\n' if joining => {}
            '\0' => {}
            c => {
                joining = false;
                s.push(c);
                map.resize(s.len(), i);
            }
        }
    }
    (s, map)
}

impl RenderDoc {
    pub fn search(&self, q: &SearchQuery, pages: std::ops::Range<usize>, limit: usize) -> Result<Vec<SearchHit>> {
        let re = q.compile()?;
        let mut hits = vec![];
        let end = pages.end.min(self.page_count());
        for from in (pages.start..end).step_by(BATCH) {
            self.read_pages(from..end.min(from + BATCH));
            for page in from..end.min(from + BATCH) {
                match self.packed_text(page) {
                    Some(t) if !t.special => {
                        let place = |m: &Match| {
                            let start = t.char_at(m.start());
                            let end = start + m.as_str().chars().count();
                            let part = PageText { chars: m.as_str().chars().collect(), boxes: t.boxes(start, end) };
                            (start, end, part.range_rects(0, end - start))
                        };
                        find(&re, page, &t.text, place, limit, &mut hits);
                    }
                    _ => {
                        let Ok(t) = self.text(page) else { continue };
                        let (s, map) = haystack(&t);
                        let place = |m: &Match| {
                            let (start, end) = (map[m.start()], map[m.end() - 1] + 1);
                            (start, end, t.range_rects(start, end))
                        };
                        find(&re, page, &s, place, limit, &mut hits);
                    }
                }
                if hits.len() >= limit {
                    return Ok(hits);
                }
            }
        }
        Ok(hits)
    }
}

fn find(re: &Regex, page: usize, s: &str, place: impl Fn(&Match) -> (usize, usize, Vec<Rect>), limit: usize, hits: &mut Vec<SearchHit>) {
    for m in re.find_iter(s) {
        if m.is_empty() {
            continue;
        }
        let (start, end, rects) = place(&m);
        let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let first = s[..m.start()].char_indices().rev().take(32).last().map_or(m.start(), |c| c.0);
        let mut before = &s[first..m.start()];
        if first > 0 && !s[..first].ends_with(char::is_whitespace) {
            before = before.find(char::is_whitespace).map_or(before, |i| &before[i..]);
        }
        let mut after = &s[m.end()..];
        if let Some((cut, c)) = after.char_indices().nth(48) {
            after = &after[..cut];
            if !c.is_whitespace() {
                after = after.rfind(char::is_whitespace).map_or(after, |i| &after[..i]);
            }
        }
        let pad = |on: bool| if on { " " } else { "" };
        hits.push(SearchHit {
            page,
            start,
            end,
            rects,
            before: format!("{}{}", clean(before), pad(before.ends_with(char::is_whitespace))),
            text: clean(m.as_str()),
            after: format!("{}{}", pad(after.starts_with(char::is_whitespace)), clean(after)),
        });
        if hits.len() >= limit {
            return;
        }
    }
}
