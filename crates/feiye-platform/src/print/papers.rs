//! Paper sizes for devices that do not bring their own list.

use super::Paper;

const MM: f64 = 72.0 / 25.4;

/// id, name, portrait size in millimetres. Ids are the PWG names CUPS understands.
const TABLE: [(&str, &str, f64, f64); 16] = [
    ("A4", "A4", 210.0, 297.0),
    ("Letter", "Letter", 215.9, 279.4),
    ("Legal", "Legal", 215.9, 355.6),
    ("A3", "A3", 297.0, 420.0),
    ("A5", "A5", 148.0, 210.0),
    ("A6", "A6", 105.0, 148.0),
    ("Tabloid", "Tabloid", 279.4, 431.8),
    ("Executive", "Executive", 184.15, 266.7),
    ("Statement", "Statement", 139.7, 215.9),
    ("B4", "B4 (JIS)", 257.0, 364.0),
    ("B5", "B5 (JIS)", 182.0, 257.0),
    ("A2", "A2", 420.0, 594.0),
    ("A1", "A1", 594.0, 841.0),
    ("A0", "A0", 841.0, 1189.0),
    ("4x6", "Photo 4 x 6 in", 101.6, 152.4),
    ("5x7", "Photo 5 x 7 in", 127.0, 177.8),
];

pub fn standard(margin: f64) -> Vec<Paper> {
    TABLE
        .iter()
        .map(|&(id, name, w, h)| Paper { id: id.into(), name: name.into(), width: w * MM, height: h * MM, margins: [margin; 4] })
        .collect()
}

/// The paper matching a page within 2 mm, in either orientation.
pub fn by_size(papers: &[Paper], width: f64, height: f64) -> Option<&Paper> {
    let (short, long) = (width.min(height), width.max(height));
    let off = |p: &Paper| (p.width.min(p.height) - short).abs().max((p.width.max(p.height) - long).abs());
    papers.iter().filter(|p| off(p) <= 2.0 * MM).min_by(|a, b| off(a).total_cmp(&off(b)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_paper_in_both_orientations() {
        let all = standard(0.0);
        assert_eq!(by_size(&all, 595.0, 842.0).unwrap().id, "A4");
        assert_eq!(by_size(&all, 792.0, 612.0).unwrap().id, "Letter");
        assert!(by_size(&all, 500.0, 500.0).is_none());
    }
}
