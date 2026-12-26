use crate::ffi::{Api, Handle, MatrixF, RectF};
use serde::Serialize;
use feiye_core::{Color, Point, Rect};
use std::ffi::{c_int, c_ulong};

/// Text of one page in reading order. `boxes[i]` belongs to `chars[i]`; characters the
/// engine synthesised (spaces, line breaks) have an empty box.
pub struct PageText {
    pub chars: Vec<char>,
    pub boxes: Vec<[f32; 4]>,
}

impl PageText {
    pub(crate) fn extract(api: &Api, page: Handle) -> PageText {
        with_text_page(api, page, |tp, n| {
            let mut t = PageText { chars: Vec::with_capacity(n as usize), boxes: Vec::with_capacity(n as usize) };
            for i in 0..n {
                let mut r = RectF::default();
                let c = unsafe {
                    (api.FPDFText_GetLooseCharBox)(tp, i, &mut r);
                    (api.FPDFText_GetUnicode)(tp, i)
                };
                t.chars.push(normalise(c));
                t.boxes.push([r.left.min(r.right), r.bottom.min(r.top), r.left.max(r.right), r.bottom.max(r.top)]);
            }
            t
        })
        .unwrap_or(PageText { chars: vec![], boxes: vec![] })
    }

    pub fn string(&self) -> String {
        self.range_string(0, self.chars.len())
    }

    /// Text of a range with line breaks as `\n` and end-of-line hyphens joined.
    pub fn range_string(&self, start: usize, end: usize) -> String {
        let end = end.min(self.chars.len());
        let mut out = String::new();
        let mut i = start;
        while i < end {
            match self.chars[i] {
                HYPHEN => {
                    while i + 1 < end && matches!(self.chars[i + 1], '\r' | '\n') {
                        i += 1;
                    }
                }
                '\r' => {
                    if self.chars.get(i + 1) != Some(&'\n') {
                        out.push('\n');
                    }
                }
                '\0' => {}
                c => out.push(c),
            }
            i += 1;
        }
        out
    }

    /// One rectangle per visual line covered by the range.
    pub fn range_rects(&self, start: usize, end: usize) -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        let mut broken = true;
        for i in start..end.min(self.chars.len()) {
            if matches!(self.chars[i], '\r' | '\n') {
                broken = true;
                continue;
            }
            let b = self.boxes[i].map(f64::from);
            let r = Rect::from(b);
            if r.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some(l) if !broken && l.y0 < r.y1 && r.y0 < l.y1 => *l = l.union(&r),
                _ => out.push(r),
            }
            broken = false;
        }
        out
    }
}

/// Marks an end-of-line hyphen that joins a split word (PDFium reports U+0002).
pub(crate) const HYPHEN: char = '\u{2}';

fn normalise(c: u32) -> char {
    match c {
        0xFFFE => HYPHEN,
        0xFFFF => '\0',
        c => char::from_u32(c).unwrap_or('\u{FFFD}'),
    }
}

fn with_text_page<T>(api: &Api, page: Handle, f: impl FnOnce(Handle, c_int) -> T) -> Option<T> {
    // SAFETY: `page` is open and the engine lock is held by the caller.
    unsafe {
        let tp = (api.FPDFText_LoadPage)(page);
        if tp.is_null() {
            return None;
        }
        let v = f(tp, (api.FPDFText_CountChars)(tp).max(0));
        (api.FPDFText_ClosePage)(tp);
        Some(v)
    }
}

/// Consecutive characters on one line that share font, size and colour.
#[derive(Debug, Clone, Serialize)]
pub struct TextRun {
    pub text: String,
    pub rect: Rect,
    /// Baseline start.
    pub origin: Point,
    pub font: String,
    /// Effective size in points.
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub fixed_pitch: bool,
    pub serif: bool,
    pub color: Color,
    /// Counter-clockwise baseline angle in degrees.
    pub angle: f64,
}

impl TextRun {
    pub(crate) fn extract(api: &Api, page: Handle) -> Vec<TextRun> {
        with_text_page(api, page, |tp, n| {
            let mut runs: Vec<TextRun> = vec![];
            let mut fresh = true;
            // Everything shown by one operator has one style.
            let mut look: Option<(Handle, Look)> = None;
            for i in 0..n {
                let ch = normalise(unsafe { (api.FPDFText_GetUnicode)(tp, i) });
                match ch {
                    '\r' | '\n' => {
                        fresh = true;
                        continue;
                    }
                    '\0' => continue,
                    _ => {}
                }
                // A word broken at the end of a line comes without a line break.
                let broken = ch == HYPHEN;
                let ch = if broken { '-' } else { ch };
                let object = unsafe { (api.FPDFText_GetTextObject)(tp, i) };
                if object.is_null() || look.as_ref().is_none_or(|l| l.0 != object) {
                    look = Some((object, Look::of(api, tp, i)));
                }
                let run = Self::char_style(api, tp, i, ch, &look.as_ref().unwrap().1);
                match runs.last_mut() {
                    // Synthesised spaces carry no style of their own.
                    Some(l) if !fresh && run.rect.is_empty() => l.text.push(ch),
                    Some(l)
                        if !fresh
                            && l.font == run.font
                            && (l.size - run.size).abs() < 0.1
                            && l.color == run.color
                            && l.bold == run.bold
                            && (l.angle - run.angle).abs() < 0.5 =>
                    {
                        l.text.push(ch);
                        l.rect = l.rect.union(&run.rect);
                    }
                    _ if run.rect.is_empty() => {}
                    _ => {
                        runs.push(run);
                        fresh = false;
                    }
                }
                fresh |= broken;
            }
            runs
        })
        .unwrap_or_default()
    }

    fn char_style(api: &Api, tp: Handle, i: c_int, ch: char, look: &Look) -> TextRun {
        let mut r = RectF::default();
        let mut m = MatrixF::default();
        let (mut x, mut y) = (0.0, 0.0);
        // SAFETY: `tp` is open; all out-pointers are valid for the call.
        unsafe {
            (api.FPDFText_GetLooseCharBox)(tp, i, &mut r);
            (api.FPDFText_GetMatrix)(tp, i, &mut m);
            (api.FPDFText_GetCharOrigin)(tp, i, &mut x, &mut y);
        }
        let scale = (m.c as f64).hypot(m.d as f64);
        TextRun {
            text: ch.to_string(),
            rect: Rect::new(r.left as f64, r.bottom as f64, r.right as f64, r.top as f64),
            origin: [x, y],
            size: look.size * if scale > 0.0 { scale } else { 1.0 },
            bold: look.bold,
            italic: look.italic,
            fixed_pitch: look.fixed_pitch,
            serif: look.serif,
            color: look.color,
            angle: (m.b as f64).atan2(m.a as f64).to_degrees(),
            font: look.font.clone(),
        }
    }
}

/// What the characters of one text object have in common.
struct Look {
    font: String,
    size: f64,
    bold: bool,
    italic: bool,
    fixed_pitch: bool,
    serif: bool,
    color: Color,
}

impl Look {
    fn of(api: &Api, tp: Handle, i: c_int) -> Look {
        let mut c = [0u32; 4];
        let mut flags = 0;
        let mut name = [0u8; 256];
        // SAFETY: `tp` is open; all out-pointers are valid for the call.
        let (size, weight, len) = unsafe {
            let [cr, cg, cb, ca] = &mut c;
            (api.FPDFText_GetFillColor)(tp, i, cr, cg, cb, ca);
            (
                (api.FPDFText_GetFontSize)(tp, i),
                (api.FPDFText_GetFontWeight)(tp, i),
                (api.FPDFText_GetFontInfo)(tp, i, name.as_mut_ptr().cast(), name.len() as c_ulong, &mut flags),
            )
        };
        let len = (len as usize).saturating_sub(1).min(name.len());
        let full = String::from_utf8_lossy(&name[..len]).into_owned();
        // "ABCDEF+Name" marks an embedded subset.
        let font = match full.split_once('+') {
            Some((tag, rest)) if tag.len() == 6 => rest.to_string(),
            _ => full,
        };
        let lower = font.to_lowercase();
        Look {
            size,
            bold: weight >= 600 || lower.contains("bold") || lower.contains("black") || flags & (1 << 18) != 0,
            italic: flags & (1 << 6) != 0 || lower.contains("italic") || lower.contains("oblique"),
            fixed_pitch: flags & 1 != 0 || lower.contains("courier") || lower.contains("mono"),
            serif: flags & 2 != 0,
            color: Color { r: c[0] as u8, g: c[1] as u8, b: c[2] as u8 },
            font,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WebLink {
    pub url: String,
    pub rects: Vec<Rect>,
}

impl WebLink {
    pub(crate) fn extract(api: &Api, page: Handle) -> Vec<WebLink> {
        with_text_page(api, page, |tp, _| unsafe {
            let links = (api.FPDFLink_LoadWebLinks)(tp);
            if links.is_null() {
                return vec![];
            }
            let mut out = vec![];
            for i in 0..(api.FPDFLink_CountWebLinks)(links) {
                let len = (api.FPDFLink_GetURL)(links, i, std::ptr::null_mut(), 0);
                let mut buf = vec![0u16; len.max(0) as usize];
                (api.FPDFLink_GetURL)(links, i, buf.as_mut_ptr(), len);
                let url = String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string();
                let rects = (0..(api.FPDFLink_CountRects)(links, i))
                    .map(|j| {
                        let (mut l, mut t, mut r, mut b) = (0.0, 0.0, 0.0, 0.0);
                        (api.FPDFLink_GetRect)(links, i, j, &mut l, &mut t, &mut r, &mut b);
                        Rect::new(l, b, r, t)
                    })
                    .collect();
                out.push(WebLink { url, rects });
            }
            (api.FPDFLink_CloseWebLinks)(links);
            out
        })
        .unwrap_or_default()
    }
}
