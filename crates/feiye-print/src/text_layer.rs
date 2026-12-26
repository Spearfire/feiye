//! Puts recognised words invisibly over a scanned page, so it can be searched and copied.

use feiye_content::{append_to_page, Canvas, Font, Layer};
use feiye_core::{Matrix, Result};
use feiye_doc::lopdf::ObjectId;
use feiye_doc::{structure as st, Tx};
use feiye_platform::OcrPage;

/// `image` is the pixel size of the picture that was recognised: the page as displayed.
/// Returns whether anything was added.
pub fn add_words(tx: &mut Tx, page: ObjectId, found: &OcrPage, image: (u32, u32)) -> Result<bool> {
    let g = st::geometry(tx, page);
    let k = (g.width / image.0.max(1) as f64, g.height / image.1.max(1) as f64);
    let mut c = Canvas::new();
    // Mode 3 paints nothing but stays selectable.
    c.save().transform(&g.from_display());
    if found.angle != 0.0 {
        let (x, y) = (g.width / 2.0, g.height / 2.0);
        let turn = Matrix::translate(-x, -y).then(&Matrix::rotate(-found.angle)).then(&Matrix::translate(x, y));
        c.transform(&turn);
    }
    c.raw("3 Tr");
    let mut any = false;
    let mut words = found.words.iter().peekable();
    while let Some(w) = words.next() {
        let [x, y, width, height] = w.rect;
        let (width, height) = (width * k.0, height * k.1);
        if w.text.trim().is_empty() || !(width > 0.1 && height > 0.1) {
            continue;
        }
        // Boxes hug the letters, so the shape of the word tells where the baseline is.
        let deep = w.text.contains(|c| "gjpqyQ,;()[]{}|/".contains(c));
        let tall = w.text.contains(|c: char| c.is_uppercase() || c.is_ascii_digit() || !c.is_ascii() || "bdfhklt()[]{}|/!?".contains(c));
        let (up, down) = (if tall { 0.72 } else { 0.52 }, if deep { 0.21 } else { 0.0 });
        let size = height / (up + down);
        let baseline = g.height - (y + w.rect[3]) * k.1 + down * size;
        let natural = Font::SANS.width(size, &w.text);
        if natural <= 0.0 {
            continue;
        }
        // Stretch to the exact width: that is what makes selections line up with the picture.
        c.raw(format!("{:.2} Tz", (width / natural * 100.0).clamp(1.0, 1000.0)));
        // A trailing space separates words for readers that do not measure gaps.
        let last = words.peek().is_none_or(|n| n.line != w.line);
        let text = if last { w.text.clone() } else { format!("{} ", w.text) };
        c.text(Font::SANS, size, [x * k.0, baseline], &text);
        any = true;
    }
    c.restore();
    if any {
        append_to_page(tx, page, c, Layer::Over)?;
    }
    Ok(any)
}
