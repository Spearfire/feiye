//! Several pages per sheet.

use super::*;

/// Column and row of the `i`-th page. "Reversed" runs from right to left.
fn cell(i: usize, cols: usize, rows: usize, order: Order) -> (usize, usize) {
    match order {
        Order::Horizontal => (i % cols, i / cols),
        Order::HorizontalReversed => (cols - 1 - i % cols, i / cols),
        Order::Vertical => (i / rows, i % rows),
        Order::VerticalReversed => (cols - 1 - i / rows, i % rows),
    }
}

impl Maker<'_> {
    pub(super) fn multiple(&self, pages: &[usize], grids: &[(u32, u32)], order: Order, border: bool, gap: f64) -> Result<Vec<Side>> {
        if grids.iter().any(|(c, r)| !(1..=50).contains(c) || !(1..=50).contains(r)) {
            return Err(Error::Invalid("Use between 1 and 50 columns and rows.".into()));
        }
        let paper = self.paper()?;
        let cells = |sheet: &Sheet, cols: usize, rows: usize| -> Vec<Rect> {
            let a = &sheet.area;
            // The gap may never eat more than half of the sheet.
            let gap_for = |len: f64, n: usize| if n > 1 { gap.max(0.0).min(len / 2.0 / (n - 1) as f64) } else { 0.0 };
            let (gx, gy) = (gap_for(a.width(), cols), gap_for(a.height(), rows));
            let w = (a.width() - gx * (cols - 1) as f64) / cols as f64;
            let h = (a.height() - gy * (rows - 1) as f64) / rows as f64;
            (0..cols * rows)
                .map(|i| {
                    let (c, r) = cell(i, cols, rows, order);
                    let (x, y1) = (a.x0 + c as f64 * (w + gx), a.y1 - r as f64 * (h + gy));
                    Rect::new(x, y1 - h, x + w, y1)
                })
                .collect()
        };
        let place = |page: usize, cell: &Rect| fill_cell(page, self.cx.pages[page], cell, self.s.auto_rotate);

        // One orientation for the whole job: the one that shows the pages larger in total,
        // and with fewer of them turned when that is a tie.
        let mut best: Option<((f64, usize), Sheet, Vec<Rect>)> = None;
        let choices = self.sheets(&paper)?;
        for (sheet, (cols, rows)) in choices.iter().flat_map(|s| grids.iter().map(move |g| (s, *g))) {
            let grid = cells(sheet, cols as usize, rows as usize);
            let placed = pages.iter().map(|&p| place(p, &grid[0]));
            let score = placed.fold((0.0, 0), |s, p| (s.0 + p.scale, s.1 + p.turns as usize));
            let wins = best.as_ref().is_none_or(|(b, ..)| {
                score.0 > b.0 * (1.0 + EPS) || (score.0 > b.0 * (1.0 - EPS) && score.1 < b.1)
            });
            if wins {
                best = Some((score, sheet.clone(), grid));
            }
        }
        let Some((_, sheet, grid)) = best else { return Ok(vec![]) };
        Ok(pages
            .chunks(grid.len())
            .map(|group| {
                let items: Vec<Placed> = group.iter().zip(&grid).map(|(&p, c)| place(p, c)).collect();
                let marks = if border {
                    items.iter().map(|i| Mark::Outline { rect: i.rect, width: 0.5 }).collect()
                } else {
                    vec![]
                };
                sheet.side(items, marks)
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orders() {
        let all = |o| (0..6).map(|i| cell(i, 3, 2, o)).collect::<Vec<_>>();
        assert_eq!(all(Order::Horizontal), [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)]);
        assert_eq!(all(Order::HorizontalReversed), [(2, 0), (1, 0), (0, 0), (2, 1), (1, 1), (0, 1)]);
        assert_eq!(all(Order::Vertical), [(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)]);
        assert_eq!(all(Order::VerticalReversed), [(2, 0), (2, 1), (1, 0), (1, 1), (0, 0), (0, 1)]);
    }
}
