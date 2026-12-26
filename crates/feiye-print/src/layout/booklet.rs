//! Folded and stapled booklets.

use super::*;

/// Positions in the booklet (from 0, may lie past the last page) shown left and right on one side.
fn spread(sheet: usize, back: bool, total: usize) -> (usize, usize) {
    if back {
        (2 * sheet + 1, total - 2 * sheet - 2)
    } else {
        (total - 2 * sheet - 1, 2 * sheet)
    }
}

impl Maker<'_> {
    pub(super) fn booklet(
        &self,
        pages: &[usize],
        subset: BookletSubset,
        binding: Binding,
        range: (Option<u32>, Option<u32>),
    ) -> Result<(Vec<Side>, Duplex)> {
        let sheets = pages.len().div_ceil(4);
        let from = range.0.unwrap_or(1).max(1) as usize;
        let to = (range.1.unwrap_or(u32::MAX) as usize).min(sheets);
        if from > to {
            return Err(Error::Invalid(format!("This booklet has {sheets} sheets. Choose sheets between 1 and {sheets}.")));
        }
        let tall = matches!(binding, Binding::LeftTall | Binding::RightTall);
        let from_right = matches!(binding, Binding::Right | Binding::RightTall);
        let sheet = self.sheet(&self.paper()?, !tall)?;

        // Equal edges left and right, or fronts and backs would not line up at the fold.
        let (a, fold) = (&sheet.area, sheet.size.0 / 2.0);
        let edge = a.x0.max(sheet.size.0 - a.x1);
        let left = Rect::new(edge, a.y0, fold, a.y1);
        let right = Rect::new(fold, a.y0, sheet.size.0 - edge, a.y1);

        let faces: &[bool] = match subset {
            BookletSubset::Both => &[false, true],
            BookletSubset::Front => &[false],
            BookletSubset::Back => &[true],
        };
        let mut sides = Vec::new();
        for s in from - 1..to {
            for &back in faces {
                let (l, r) = spread(s, back, sheets * 4);
                let (l, r) = if from_right { (r, l) } else { (l, r) };
                let place = |at: usize, cell: &Rect| {
                    let page = *pages.get(at)?;
                    Some(fill_cell(page, self.cx.pages[page], cell, self.s.auto_rotate))
                };
                sides.push(sheet.side([place(l, &left), place(r, &right)].into_iter().flatten().collect(), vec![]));
            }
        }
        // The wrong edge would put every second page upside down, so this is not the user's choice.
        let duplex = match (subset, tall) {
            (BookletSubset::Both, false) => Duplex::Short,
            (BookletSubset::Both, true) => Duplex::Long,
            _ => Duplex::Off,
        };
        Ok((sides, duplex))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eight_pages() {
        // As printed on paper: 8|1, 2|7, 6|3, 4|5.
        let s: Vec<_> = [(0, false), (0, true), (1, false), (1, true)].map(|(s, b)| spread(s, b, 8)).to_vec();
        assert_eq!(s, [(7, 0), (1, 6), (5, 2), (3, 4)]);
    }
}
