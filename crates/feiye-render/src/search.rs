use crate::text::HYPHEN;
use crate::{PageText, RenderDoc};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use feiye_core::{Error, Rect, Result};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
    /// Treat `text` as a regular expression.
    pub regex: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub page: usize,
    /// Character range on the page.
    pub start: usize,
    pub end: usize,
    pub rects: Vec<Rect>,
    /// Surrounding text for the results list.
    pub before: String,
    pub text: String,
    pub after: String,
}

impl SearchQuery {
    fn compile(&self) -> Result<Regex> {
        if self.text.trim().is_empty() {
            return Err(Error::Invalid("Enter something to search for.".into()));
        }
        let mut pattern = if self.regex {
            self.text.clone()
        } else {
            // Any run of spaces also matches a line break.
            self.text.split_whitespace().map(regex::escape).collect::<Vec<_>>().join(r"\s+")
        };
        if self.whole_word {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.match_case)
            .size_limit(1 << 22)
            .build()
            .map_err(|e| Error::Invalid(format!("Invalid search pattern: {e}")))
    }
}

/// Page text with split words joined, plus the page index of every byte.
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
    /// Searches a run of pages. Callers page through the document to show progress.
    pub fn search(&self, q: &SearchQuery, pages: std::ops::Range<usize>, limit: usize) -> Result<Vec<SearchHit>> {
        let re = q.compile()?;
        let mut hits = vec![];
        for page in pages.start..pages.end.min(self.page_count()) {
            let Ok(text) = self.text(page) else { continue };
            let (s, map) = haystack(&text);
            for m in re.find_iter(&s) {
                if m.is_empty() {
                    continue;
                }
                let (start, end) = (map[m.start()], map[m.end() - 1] + 1);
                let clean = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
                let before: String = s[..m.start()].chars().rev().take(32).collect::<Vec<_>>().into_iter().rev().collect();
                let after: String = s[m.end()..].chars().take(48).collect();
                let pad = |on: bool| if on { " " } else { "" };
                hits.push(SearchHit {
                    page,
                    start,
                    end,
                    rects: text.range_rects(start, end),
                    before: format!("{}{}", clean(before.clone()), pad(before.ends_with(char::is_whitespace))),
                    text: clean(m.as_str().into()),
                    after: format!("{}{}", pad(after.starts_with(char::is_whitespace)), clean(after.clone())),
                });
                if hits.len() >= limit {
                    return Ok(hits);
                }
            }
        }
        Ok(hits)
    }
}
