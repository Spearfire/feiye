const LIMIT: f64 = 12.0;
/// How much a line has to stand out from the paper.
const EDGE: i32 = 50;
const FEWEST: usize = 400;

/// By how many degrees the lines of a gray picture lean clockwise, or 0 where nothing speaks for it.
pub fn skew(gray: &[u8], width: usize, height: usize) -> f64 {
    let points = edges(gray, width, height);
    if points.len() < FEWEST {
        return 0.0;
    }
    let level = score(&points, 0.0, width, height);
    let mut best = (level, 0.0);
    let mut look = |from: f64, to: f64, step: f64| {
        let mut around = best.1;
        for i in 0..=((to - from) / step).round() as usize {
            let angle = from + i as f64 * step;
            let s = score(&points, angle, width, height);
            if s > best.0 {
                best = (s, angle);
                around = angle;
            }
        }
        around
    };
    let near = look(-LIMIT, LIMIT, 0.4);
    let near = look(near - 0.4, near + 0.4, 0.08);
    let angle = look(near - 0.08, near + 0.08, 0.02);
    if best.0 < 1.1 * level || angle.abs() < 0.1 || angle.abs() > LIMIT - 0.5 { 0.0 } else { angle }
}

/// Where the paper turns to ink or back on the way down. Those are the tops and feet of letters and lines.
fn edges(gray: &[u8], width: usize, height: usize) -> Vec<(f32, f32)> {
    let mut out = vec![];
    for y in 1..height {
        let (above, row) = (&gray[(y - 1) * width..y * width], &gray[y * width..(y + 1) * width]);
        out.extend((0..width).filter(|&x| (row[x] as i32 - above[x] as i32).abs() > EDGE).map(|x| (x as f32, y as f32)));
    }
    let every = out.len() / 200_000 + 1;
    out.into_iter().step_by(every).collect()
}

/// Adds the points up along lines at this angle. The sums change most from line to line when the angle is that of the text.
fn score(points: &[(f32, f32)], angle: f64, width: usize, height: usize) -> f64 {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (sin, cos) = (sin as f32, cos as f32);
    let shift = width as f32 * sin.abs() + 1.0;
    let mut sums = vec![0f32; height + 2 * shift as usize + 4];
    for (x, y) in points {
        let at = y * cos - x * sin + shift;
        let i = at as usize;
        sums[i] += 1.0 - at.fract();
        sums[i + 1] += at.fract();
    }
    sums.windows(2).map(|w| ((w[1] - w[0]) as f64).powi(2)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of short bars, as text looks from afar, leaning clockwise by `angle`.
    fn text(angle: f64) -> (Vec<u8>, usize, usize) {
        let (w, h) = (850, 1100);
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut out = vec![245u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f64 - 425.0, y as f64 - 550.0);
                let (u, v) = (dx * cos + dy * sin + 425.0, dy * cos - dx * sin + 550.0);
                let inside = (80.0..770.0).contains(&u) && (100.0..1000.0).contains(&v);
                if inside && v % 24.0 < 9.0 && (u + v.div_euclid(24.0) * 7.0) % 11.0 < 7.0 {
                    out[y * w + x] = 30;
                }
            }
        }
        (out, w, h)
    }

    #[test]
    fn the_lean_of_a_page_is_found_to_a_twentieth_of_a_degree() {
        for angle in [-8.0, -2.35, -0.5, 0.3, 1.7, 5.25] {
            let (g, w, h) = text(angle);
            let found = skew(&g, w, h);
            assert!((found - angle).abs() <= 0.05, "{angle} was taken for {found}");
        }
        let (g, w, h) = text(0.0);
        assert_eq!(skew(&g, w, h), 0.0);
        assert_eq!(skew(&vec![255; 850 * 1100], 850, 1100), 0.0);
        let noise: Vec<u8> = (0..400usize * 400).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        assert_eq!(skew(&noise, 400, 400), 0.0);
    }
}
