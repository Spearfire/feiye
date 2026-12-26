//! The built-in stamps. Dynamic ones fill in who and when at the moment they are placed.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Standard,
    Sign,
    Dynamic,
}

#[derive(Debug, Clone, Serialize)]
pub struct StampInfo {
    /// Written as the annotation's `/Name`; standard ids are the names the PDF specification lists.
    pub id: &'static str,
    pub label: &'static str,
    pub category: Category,
    pub color: &'static str,
    #[serde(skip)]
    pub(crate) sub: &'static str,
}

const GREEN: &str = "#166534";
const RED: &str = "#b3261e";
const BLUE: &str = "#1e4594";
const AMBER: &str = "#a34410";

const fn s(id: &'static str, label: &'static str, category: Category, color: &'static str, sub: &'static str) -> StampInfo {
    StampInfo { id, label, category, color, sub }
}
use Category::{Dynamic, Sign, Standard};

const BY: &str = "By {author} at {time}, {date}";

const STAMPS: [StampInfo; 28] = [
    s("Approved", "APPROVED", Standard, GREEN, ""),
    s("NotApproved", "NOT APPROVED", Standard, RED, ""),
    s("Draft", "DRAFT", Standard, BLUE, ""),
    s("Final", "FINAL", Standard, GREEN, ""),
    s("Completed", "COMPLETED", Standard, GREEN, ""),
    s("Confidential", "CONFIDENTIAL", Standard, RED, ""),
    s("ForPublicRelease", "FOR PUBLIC RELEASE", Standard, GREEN, ""),
    s("NotForPublicRelease", "NOT FOR PUBLIC RELEASE", Standard, RED, ""),
    s("ForComment", "FOR COMMENT", Standard, BLUE, ""),
    s("Void", "VOID", Standard, RED, ""),
    s("Experimental", "EXPERIMENTAL", Standard, BLUE, ""),
    s("AsIs", "AS IS", Standard, BLUE, ""),
    s("Expired", "EXPIRED", Standard, RED, ""),
    s("Sold", "SOLD", Standard, GREEN, ""),
    s("Departmental", "DEPARTMENTAL", Standard, BLUE, ""),
    s("TopSecret", "TOP SECRET", Standard, RED, ""),
    s("PreliminaryResults", "PRELIMINARY RESULTS", Standard, BLUE, ""),
    s("InformationOnly", "INFORMATION ONLY", Standard, BLUE, ""),
    s("SignHere", "SIGN HERE", Sign, AMBER, ""),
    s("InitialHere", "INITIAL HERE", Sign, BLUE, ""),
    s("Witness", "WITNESS", Sign, GREEN, ""),
    s("Accepted", "✓", Sign, GREEN, ""),
    s("Rejected", "✗", Sign, RED, ""),
    s("DynamicApproved", "APPROVED", Dynamic, GREEN, BY),
    s("DynamicReviewed", "REVIEWED", Dynamic, BLUE, BY),
    s("DynamicRevised", "REVISED", Dynamic, AMBER, BY),
    s("DynamicReceived", "RECEIVED", Dynamic, BLUE, BY),
    s("DynamicConfidential", "CONFIDENTIAL", Dynamic, RED, BY),
];

pub fn list() -> &'static [StampInfo] {
    &STAMPS
}

/// A stamp as the picker shows it.
pub fn preview(s: &StampInfo) -> String {
    let sub = s.sub.replace("{author}", "Name").replace("{time}", "12:00").replace("{date}", "2030-01-31");
    crate::appearance::label_svg(&crate::appearance::Label { id: s.id.into(), text: s.label.into(), sub }, s.color)
}

/// Finds a built-in stamp, including under the names Acrobat gives its own files.
pub fn find(id: &str) -> Option<&'static StampInfo> {
    let plain = id.trim_start_matches('#');
    let short = ["SB", "SH"].iter().find_map(|p| plain.strip_prefix(p)).unwrap_or(plain);
    STAMPS.iter().find(|s| s.id == plain || s.id == short)
}

/// Fills `{author}`, `{date}` and `{time}`, in local time.
pub fn fill_tokens(text: &str, author: &str) -> String {
    let now = chrono::Local::now();
    let author = author.trim();
    let text = if author.is_empty() { text.replace("By {author} at", "At") } else { text.into() };
    text.replace("{date}", &now.format("%Y-%m-%d").to_string())
        .replace("{time}", &now.format("%H:%M").to_string())
        .replace("{author}", author)
}
