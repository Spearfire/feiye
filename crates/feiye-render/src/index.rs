//! The text of a whole document, small enough to keep in memory.
//!
//! Characters on a line share their top and bottom, and a character usually ends where the next
//! begins. Only what differs is stored, so nothing is lost: unpacking gives the same numbers.

use crate::text::{PageText, HYPHEN};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// Text beyond this is read from the file each time it is needed.
const BUDGET: usize = 96 << 20;

#[derive(Default)]
pub(crate) struct PackedText {
    pub text: Box<str>,
    /// Character positions equal byte positions.
    ascii: bool,
    /// Split words or gaps: `text` cannot be searched as it is.
    pub special: bool,
    left: Box<[f32]>,
    /// Right edges that differ from the next left edge.
    right: Box<[(u32, f32)]>,
    /// First character of each stretch with this bottom and top.
    lines: Box<[(u32, f32, f32)]>,
}

impl PackedText {
    pub fn new(t: &PageText) -> PackedText {
        let text: String = t.chars.iter().collect();
        let left: Box<[f32]> = t.boxes.iter().map(|b| b[0]).collect();
        let mut right = vec![];
        let mut lines: Vec<(u32, f32, f32)> = vec![];
        let same = |a: f32, b: f32| a.to_bits() == b.to_bits();
        for (i, b) in t.boxes.iter().enumerate() {
            if !left.get(i + 1).is_some_and(|n| same(*n, b[2])) {
                right.push((i as u32, b[2]));
            }
            if !lines.last().is_some_and(|l| same(l.1, b[1]) && same(l.2, b[3])) {
                lines.push((i as u32, b[1], b[3]));
            }
        }
        PackedText {
            ascii: text.is_ascii(),
            special: t.chars.iter().any(|c| matches!(*c, HYPHEN | '\0')),
            text: text.into(),
            left,
            right: right.into(),
            lines: lines.into(),
        }
    }

    pub fn unpack(&self) -> PageText {
        PageText { chars: self.text.chars().collect(), boxes: self.boxes(0, self.left.len()) }
    }

    /// Boxes of the characters from `start` to `end`.
    pub fn boxes(&self, start: usize, end: usize) -> Vec<[f32; 4]> {
        let mut r = self.right.partition_point(|r| (r.0 as usize) < start);
        let mut l = self.lines.partition_point(|l| l.0 as usize <= start).saturating_sub(1);
        (start..end)
            .map(|i| {
                while self.lines.get(l + 1).is_some_and(|n| n.0 as usize <= i) {
                    l += 1;
                }
                let x1 = match self.right.get(r) {
                    Some(e) if e.0 as usize == i => {
                        r += 1;
                        e.1
                    }
                    _ => self.left[i + 1],
                };
                [self.left[i], self.lines[l].1, x1, self.lines[l].2]
            })
            .collect()
    }

    /// Character position of a byte position.
    pub fn char_at(&self, byte: usize) -> usize {
        if self.ascii { byte } else { self.text[..byte].chars().count() }
    }

    fn size(&self) -> usize {
        self.text.len() + self.left.len() * 4 + self.right.len() * 8 + self.lines.len() * 12
    }
}

pub(crate) enum Slot {
    Text(PackedText),
    /// The page cannot be read.
    Broken,
    /// Readable, but there is no room to keep it.
    Large,
}

/// One slot per page, filled when first needed or ahead of time.
pub(crate) struct Index {
    pub pages: Box<[OnceLock<Slot>]>,
    /// Next page to read ahead.
    pub next: AtomicUsize,
    size: AtomicUsize,
}

impl Index {
    pub fn new(pages: usize) -> Index {
        Index { pages: (0..pages).map(|_| OnceLock::new()).collect(), next: AtomicUsize::new(0), size: AtomicUsize::new(0) }
    }
    pub fn keep(&self, t: &PageText) -> Slot {
        let p = PackedText::new(t);
        if self.size.fetch_add(p.size(), Ordering::Relaxed) > BUDGET {
            return Slot::Large;
        }
        Slot::Text(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_keeps_every_number() {
        let chars: Vec<char> = "ab\u{2}\r\ncé\0d".chars().collect();
        let boxes = vec![
            [0.1, 1.0, 5.3, 9.0], [5.3, 1.0, 9.9, 9.0], [9.9, 1.0, 11.0, 9.0], [0.0; 4], [-0.0, 0.0, 0.0, 0.0],
            [2.0, 20.0, 3.0, 29.5], [3.0, 20.0, 4.0, 29.5], [4.5, 20.0, 5.0, 29.5], [f32::MAX, 20.0, 6.0, 30.0],
        ];
        let t = PageText { chars: chars.clone(), boxes: boxes.clone() };
        let p = PackedText::new(&t);
        let bits = |b: &[[f32; 4]]| b.iter().flatten().map(|v| v.to_bits()).collect::<Vec<_>>();
        assert_eq!(p.unpack().chars, chars);
        for (from, to) in [(0, 9), (2, 6), (4, 4), (5, 9), (8, 9)] {
            assert_eq!(bits(&p.boxes(from, to)), bits(&boxes[from..to]));
        }
        assert_eq!(p.char_at("ab\u{2}\r\ncé".len()), 7);
    }
}
