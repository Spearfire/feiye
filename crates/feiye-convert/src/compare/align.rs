//! Which page of one document corresponds to which page of the other.

use super::words::Word;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Pages less alike than this are not the same page.
const MIN_LIKENESS: f32 = 0.25;
/// Upper bound for the alignment table; longer documents are aligned within a diagonal band.
const MAX_CELLS: usize = 6_000_000;
const SKETCH: usize = 96;

/// The smallest hashes of all word pairs on a page: a sample that estimates how much two
/// pages have in common.
pub fn sketch(words: &[Word]) -> Vec<u64> {
    let hash = |w: &[Word]| {
        let mut h = DefaultHasher::new();
        w.iter().for_each(|w| w.text.hash(&mut h));
        h.finish()
    };
    let mut v: Vec<u64> =
        if words.len() < 2 { words.chunks(1).map(hash).collect() } else { words.windows(2).map(hash).collect() };
    v.sort_unstable();
    v.dedup();
    v.truncate(SKETCH);
    v
}

/// Estimated share of common word pairs, 0 to 1.
pub fn overlap(a: &[u64], b: &[u64]) -> f64 {
    let (mut i, mut j, mut common, mut seen) = (0, 0, 0, 0);
    while i < a.len() && j < b.len() && seen < SKETCH {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Equal => (i, j, common) = (i + 1, j + 1, common + 1),
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
        seen += 1;
    }
    let union = seen + if seen < SKETCH { (a.len() - i) + (b.len() - j) } else { 0 };
    common as f64 / union.min(SKETCH).max(1) as f64
}

/// Best order-preserving matching. Every page appears exactly once.
pub fn pages(na: usize, nb: usize, likeness: impl Fn(usize, usize) -> f64) -> Vec<(Option<usize>, Option<usize>)> {
    let band = (MAX_CELLS / (na + 1)).max(16).max(na.abs_diff(nb) / 2 + 16);
    let range = |i: usize| {
        let mid = if na == 0 { 0 } else { i * nb / na };
        (mid.saturating_sub(band), (mid + band).min(nb))
    };
    // score[i][j]: best total for the first i and j pages. Only cells inside the band exist.
    let mut rows: Vec<(usize, Vec<f32>)> = Vec::with_capacity(na + 1);
    let mut steps: Vec<(usize, Vec<u8>)> = Vec::with_capacity(na + 1);
    let get = |rows: &[(usize, Vec<f32>)], i: usize, j: usize| -> f32 {
        let (lo, r) = &rows[i];
        if j < *lo {
            f32::MIN
        } else {
            r.get(j - lo).copied().unwrap_or(f32::MIN)
        }
    };
    for i in 0..=na {
        let (lo, hi) = range(i);
        rows.push((lo, Vec::with_capacity(hi - lo + 1)));
        let mut step = Vec::with_capacity(hi - lo + 1);
        for j in lo..=hi {
            let mut best = (if i == 0 && j == 0 { 0.0 } else { f32::MIN }, 0u8);
            if i > 0 {
                best = max(best, (get(&rows, i - 1, j), 1));
            }
            if j > lo {
                best = max(best, (get(&rows, i, j - 1), 2));
            }
            if i > 0 && j > 0 {
                let before = get(&rows, i - 1, j - 1);
                if before > f32::MIN {
                    let l = likeness(i - 1, j - 1) as f32;
                    if l >= MIN_LIKENESS {
                        best = max(best, (before + l, 3));
                    }
                }
            }
            rows[i].1.push(best.0);
            step.push(best.1);
        }
        steps.push((lo, step));
        if i > 1 {
            // Only the previous row is needed for scoring.
            rows[i - 2].1 = vec![];
        }
    }
    let (mut i, mut j) = (na, nb);
    let mut out = vec![];
    while i > 0 || j > 0 {
        let (lo, r) = &steps[i];
        match r.get(j.wrapping_sub(*lo)) {
            Some(3) => {
                (i, j) = (i - 1, j - 1);
                out.push((Some(i), Some(j)));
            }
            Some(1) if i > 0 => {
                i -= 1;
                out.push((Some(i), None));
            }
            _ if j > 0 => {
                j -= 1;
                out.push((None, Some(j)));
            }
            _ => {
                i -= 1;
                out.push((Some(i), None));
            }
        }
    }
    out.reverse();
    pair_leftovers(out)
}

fn max(a: (f32, u8), b: (f32, u8)) -> (f32, u8) {
    if b.0 > a.0 || (b.0 == a.0 && a.1 == 0) {
        b
    } else {
        a
    }
}

type Pair = (Option<usize>, Option<usize>);

/// Between two matches, as many removed as added pages means rewritten pages, not new ones.
fn pair_leftovers(v: Vec<Pair>) -> Vec<Pair> {
    let mut out = vec![];
    let flush = |a: &mut Vec<usize>, b: &mut Vec<usize>, out: &mut Vec<Pair>| {
        if a.len() == b.len() {
            out.extend(a.drain(..).zip(b.drain(..)).map(|(a, b)| (Some(a), Some(b))));
        } else {
            out.extend(a.drain(..).map(|a| (Some(a), None)));
            out.extend(b.drain(..).map(|b| (None, Some(b))));
        }
    };
    let (mut a, mut b) = (vec![], vec![]);
    for p in v {
        match p {
            (Some(x), None) => a.push(x),
            (None, Some(y)) => b.push(y),
            both => {
                flush(&mut a, &mut b, &mut out);
                out.push(both);
            }
        }
    }
    flush(&mut a, &mut b, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inserted_page_does_not_shift_the_rest() {
        let (a, b) = ([1, 2, 3, 4], [1, 9, 2, 3, 4]);
        let p = pages(4, 5, |i, j| if a[i] == b[j] { 1.0 } else { 0.1 });
        assert_eq!(
            p,
            [(Some(0), Some(0)), (None, Some(1)), (Some(1), Some(2)), (Some(2), Some(3)), (Some(3), Some(4))]
        );
        assert_eq!(pages(0, 2, |_, _| 1.0), [(None, Some(0)), (None, Some(1))]);
        assert_eq!(pages(1, 1, |_, _| 0.0), [(Some(0), Some(0))]);
    }
}
