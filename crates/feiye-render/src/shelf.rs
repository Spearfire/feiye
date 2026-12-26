//! Pictures of pages that were drawn before, packed without loss.
//!
//! Most of a page is paper: long runs of one colour. Storing the length of each run keeps every
//! pixel, takes a fraction of the memory and unpacks about as fast as memory can be written.

use crate::engine::RenderOptions;
use parking_lot::{Condvar, Mutex};
use std::collections::HashMap;
use std::sync::Arc;

/// Memory for packed pictures, all documents together.
const BUDGET: usize = 96 << 20;
/// Shorter runs are cheaper to store as they are.
const MIN_RUN: usize = 4;
/// Fewer pixels are not worth another thread.
const STRIP: usize = 400_000;
const PIXELS: u32 = 0;
const RUN: u32 = 1;
const GRAY: u32 = 2;

/// `words` holds blocks, each beginning with `count << 2 | kind`: a run of one colour ([`RUN`] and the
/// colour), opaque grays at one byte each ([`GRAY`], filled up to whole words) or pixels as they are.
/// The interface unpacks the same format, see `unpack.ts`.
pub(crate) struct Packed {
    pub width: u32,
    pub height: u32,
    words: Vec<u32>,
    /// The pixels as they are, for pictures that are used once and right away.
    raw: Vec<u8>,
}

impl Packed {
    /// `rgba` is tightly packed.
    pub fn new(width: u32, height: u32, rgba: &[u8]) -> Packed {
        let px: Vec<u32>;
        // SAFETY: any four bytes are a valid u32.
        let px = match unsafe { rgba.align_to::<u32>() } {
            ([], px, []) => px,
            _ => {
                px = rgba.chunks_exact(4).map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]])).collect();
                &px
            }
        };
        // The one who asked is waiting, and strips can be packed side by side.
        let strips = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4).min(px.len() / STRIP).max(1);
        let mut words = if strips == 1 {
            pack(px)
        } else {
            let mut parts = px.chunks(px.len().div_ceil(strips));
            let first = parts.next().unwrap_or_default();
            std::thread::scope(|s| {
                let others: Vec<_> = parts.map(|p| s.spawn(move || pack(p))).collect();
                let mut words = pack(first);
                for o in others {
                    words.extend(o.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
                }
                words
            })
        };
        words.shrink_to_fit();
        Packed { width, height, words, raw: vec![] }
    }

    pub fn raw(width: u32, height: u32, raw: Vec<u8>) -> Packed {
        Packed { width, height, words: vec![], raw }
    }

    /// Size and pixels, after `head` free bytes.
    pub fn into_pixels(this: Arc<Packed>, head: usize) -> (u32, u32, Vec<u8>) {
        let (w, h) = (this.width, this.height);
        if head == 0 && !this.raw.is_empty() {
            return (w, h, Arc::try_unwrap(this).map_or_else(|p| p.raw.clone(), |p| p.raw));
        }
        let mut out = Vec::with_capacity(head + w as usize * h as usize * 4);
        out.resize(head, 0);
        this.unpack(&mut out);
        (w, h, out)
    }

    /// Appends the pixels to `out`.
    fn unpack(&self, out: &mut Vec<u8>) {
        out.reserve(self.width as usize * self.height as usize * 4);
        out.extend_from_slice(&self.raw);
        let mut words = &self.words[..];
        while let [head, rest @ ..] = words {
            let n = (head >> 2) as usize;
            if head & 3 == GRAY {
                let (now, later) = rest.split_at(n.div_ceil(4));
                out.extend(bytes_of(now)[..n].iter().flat_map(|g| [*g, *g, *g, 255]));
                words = later;
            } else if head & 3 == RUN {
                let c = rest[0].to_ne_bytes();
                if c.iter().all(|b| *b == c[0]) {
                    out.resize(out.len() + n * 4, c[0]);
                } else {
                    out.extend(std::iter::repeat_n(c, n).flatten());
                }
                words = &rest[1..];
            } else {
                out.extend_from_slice(bytes_of(&rest[..n]));
                words = &rest[n..];
            }
        }
    }

    /// `u32 width, u32 height`, then the packed words.
    pub fn block(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.size());
        out.extend_from_slice(bytes_of(&[self.width, self.height]));
        if self.words.is_empty() {
            out.extend_from_slice(bytes_of(&Packed::new(self.width, self.height, &self.raw).words));
        }
        out.extend_from_slice(bytes_of(&self.words));
        out
    }

    fn size(&self) -> usize {
        self.words.len() * 4 + self.raw.len()
    }
}

fn pack(px: &[u32]) -> Vec<u32> {
    let mut words = Vec::with_capacity(px.len() / 8);
    let mut at = 0;
    while at < px.len() {
        let run = run_length(&px[at..]);
        if run >= MIN_RUN {
            words.extend([(run as u32) << 2 | RUN, px[at]]);
            at += run;
        } else {
            let rest = &px[at..];
            let n = rest.windows(MIN_RUN).position(|w| w[0] == w[1] && w[1] == w[2] && w[2] == w[3]).unwrap_or(rest.len());
            store(&rest[..n], &mut words);
            at += n;
        }
    }
    words
}

/// Stores pixels without runs. Smoothed black text is gray, which needs a quarter of the room.
fn store(px: &[u32], words: &mut Vec<u32>) {
    let gray = |p: &u32| {
        let [r, g, b, a] = p.to_ne_bytes();
        r == g && g == b && a == 255
    };
    let mut rest = px;
    while !rest.is_empty() {
        let kind = gray(&rest[0]);
        // A few pixels of the other kind cost less than another block.
        let mut n = 0;
        while n < rest.len() && if kind { gray(&rest[n]) } else { !rest[n..].iter().take(8).all(gray) } {
            n += 1;
        }
        let n = n.max(1);
        words.push((n as u32) << 2 | if kind { GRAY } else { PIXELS });
        if kind {
            words.extend(rest[..n].chunks(4).map(|c| {
                let mut w = [0; 4];
                c.iter().zip(&mut w).for_each(|(p, b)| *b = p.to_ne_bytes()[0]);
                u32::from_ne_bytes(w)
            }));
        } else {
            words.extend_from_slice(&rest[..n]);
        }
        rest = &rest[n..];
    }
}

fn bytes_of(words: &[u32]) -> &[u8] {
    // SAFETY: a u32 is four plain bytes.
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), words.len() * 4) }
}

fn run_length(px: &[u32]) -> usize {
    let c = px[0];
    let mut n = 0;
    // Whole blocks compare many pixels per instruction.
    for block in px.chunks_exact(16) {
        if block.iter().fold(0, |d, p| d | (p ^ c)) != 0 {
            break;
        }
        n += 16;
    }
    n + px[n..].iter().take_while(|p| **p == c).count()
}

/// Everything that decides what a picture looks like.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    pub family: u64,
    /// Look of the page; undoing a change brings the earlier number back.
    pub state: u64,
    pub page: usize,
    pub look: Look,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Look {
    scale: u64,
    turns: u8,
    tile: Option<(i32, i32, u32, u32)>,
    flags: [bool; 6],
}
impl Look {
    pub fn of(o: &RenderOptions) -> Look {
        Look {
            scale: o.scale.to_bits(),
            turns: o.quarter_turns % 4,
            tile: o.tile.map(|t| (t.x, t.y, t.width, t.height)),
            flags: [o.annotations, o.grayscale, o.printing, o.transparent, o.antialias, o.lcd_text],
        }
    }
}

enum Entry {
    /// Somebody is at it; wait instead of doing it twice.
    Drawing,
    Here(Arc<Packed>, u64),
}
#[derive(Default)]
struct Books {
    entries: HashMap<Key, Entry>,
    bytes: usize,
    clock: u64,
}
#[derive(Default)]
pub(crate) struct Shelf {
    books: Mutex<Books>,
    changed: Condvar,
}

pub(crate) enum Found<'a> {
    Picture(Arc<Packed>),
    /// Not there: draw it and hand it in, or drop this to let others try.
    Missing(Claim<'a>),
}
pub(crate) struct Claim<'a> {
    shelf: &'a Shelf,
    key: Key,
}

impl Shelf {
    /// Finds a picture, waiting for one being drawn right now.
    pub fn find(&self, key: Key) -> Found<'_> {
        let mut b = self.books.lock();
        b.clock += 1;
        let now = b.clock;
        loop {
            match b.entries.get_mut(&key) {
                Some(Entry::Here(p, used)) => {
                    *used = now;
                    return Found::Picture(p.clone());
                }
                Some(Entry::Drawing) => self.changed.wait(&mut b),
                None => {
                    b.entries.insert(key, Entry::Drawing);
                    return Found::Missing(Claim { shelf: self, key });
                }
            }
        }
    }
    pub fn has(&self, key: &Key) -> bool {
        self.books.lock().entries.contains_key(key)
    }
    /// A claim on a picture nobody has or is drawing.
    pub fn claim(&self, key: Key) -> Option<Claim<'_>> {
        let mut b = self.books.lock();
        if b.entries.contains_key(&key) {
            return None;
        }
        b.entries.insert(key, Entry::Drawing);
        Some(Claim { shelf: self, key })
    }
    /// Removes and returns a picture that will not be asked for again.
    pub fn take(&self, key: &Key) -> Option<Arc<Packed>> {
        let mut b = self.books.lock();
        while matches!(b.entries.get(key), Some(Entry::Drawing)) {
            self.changed.wait(&mut b);
        }
        match b.entries.remove(key)? {
            Entry::Here(p, _) => {
                b.bytes -= p.size();
                Some(p)
            }
            Entry::Drawing => None,
        }
    }
    pub fn forget(&self, family: u64) {
        let mut b = self.books.lock();
        let mut freed = 0;
        b.entries.retain(|k, e| match e {
            Entry::Here(p, _) if k.family == family => {
                freed += p.size();
                false
            }
            _ => true,
        });
        b.bytes -= freed;
    }
}

impl Claim<'_> {
    pub fn hand_in(self, p: Arc<Packed>) {
        let mut b = self.shelf.books.lock();
        b.bytes += p.size();
        let now = b.clock;
        b.entries.insert(self.key, Entry::Here(p, now));
        while b.bytes > BUDGET {
            let oldest = b.entries.iter().filter_map(|(k, e)| match e {
                Entry::Here(_, used) if *k != self.key => Some((*used, *k)),
                _ => None,
            });
            let Some((_, k)) = oldest.min_by_key(|o| o.0) else { break };
            if let Some(Entry::Here(p, _)) = b.entries.remove(&k) {
                b.bytes -= p.size();
            }
        }
    }
}
impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut b = self.shelf.books.lock();
        if matches!(b.entries.get(&self.key), Some(Entry::Drawing)) {
            b.entries.remove(&self.key);
        }
        drop(b);
        self.shelf.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_keeps_every_pixel() {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 8
        };
        for case in 0..60 {
            // The last one is packed in strips.
            let (w, h) = if case == 59 { (1301, 1407) } else { (next() % 90 + 1, next() % 40 + 1) };
            let mut px: Vec<u8> = vec![];
            while px.len() < (w * h * 4) as usize {
                // Paper, flat colours, short repeats and noise.
                let c = [[255; 4], [12, 200, 7, 255], [0, 0, 0, 0], (next() | 0xff << 24).to_le_bytes(), { let g = next() as u8; [g, g, g, 255] }, [9, 9, 9, 254]][(next() % 6) as usize];
                let n = [1, 2, 3, 4, 5, 17, 400][(next() % 7) as usize].min(if case % 3 == 0 { 3 } else { 400 });
                px.extend(std::iter::repeat_n(c, n).flatten());
            }
            px.truncate((w * h * 4) as usize);
            let mut back = vec![9; 8];
            Packed::new(w, h, &px).unpack(&mut back);
            assert!(back[8..] == px[..]);
        }
    }
}
