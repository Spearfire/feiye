//! The only place where anything is measured.
//!
//! What is shown while drawing, what is written on the page and what a list of comments says all
//! come from [`label`], so they can never differ. Everything is computed in double precision from
//! the exact points: on a drawing of a kilometre the arithmetic is off by far less than a
//! nanometre. A shape without a truthful value gets none.

mod snap;

pub use snap::{Drawing, Snap, SnapKind};

use feiye_core::Point;
use serde::{Deserialize, Serialize};

/// Decimals a value may be shown with: nanometres, when measuring in metres.
pub const MAX_DECIMALS: u32 = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quantity {
    Distance,
    Perimeter,
    Area,
    Angle,
}

/// How long a point of the page is in reality.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale<'a> {
    /// Real units per unit of the points that are measured.
    pub factor: f64,
    pub unit: &'a str,
    pub decimals: u32,
}

/// The real length, area, or angle in degrees. `None` when the points do not have one: too few of
/// them, or an outline that crosses itself, whose area is anybody's guess.
pub fn value(what: Quantity, p: &[Point], factor: f64) -> Option<f64> {
    let v = match what {
        Quantity::Distance | Quantity::Perimeter => length(p)? * factor,
        Quantity::Area => area(p)? * factor * factor,
        Quantity::Angle => angle(p)?,
    };
    v.is_finite().then_some(v)
}

/// The value as people read it, such as `12.50 m²`.
pub fn label(what: Quantity, p: &[Point], s: Scale) -> String {
    let Some(v) = value(what, p, s.factor) else {
        return if what == Quantity::Area && crosses(p) { "Outline Crosses Itself" } else { "Nothing to Measure" }.into();
    };
    let v = fixed(v, s.decimals);
    match what {
        Quantity::Distance | Quantity::Perimeter => format!("{v} {}", s.unit),
        Quantity::Area => format!("{v} {}²", s.unit),
        Quantity::Angle => format!("{v}°"),
    }
}

/// Rounds half up, as people do. The nudge is smaller than anything shown: it only undoes that
/// a value such as 1.005 has no exact form in the machine.
fn fixed(v: f64, decimals: u32) -> String {
    format!("{:.*}", decimals.min(MAX_DECIMALS) as usize, v * (1.0 + 2e-13))
}

pub fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn length(p: &[Point]) -> Option<f64> {
    (p.len() > 1).then(|| p.windows(2).map(|w| distance(w[0], w[1])).sum())
}

fn area(p: &[Point]) -> Option<f64> {
    (p.len() > 2 && !crosses(p)).then(|| signed_area(p).abs())
}

/// Positive when counter-clockwise.
pub fn signed_area(p: &[Point]) -> f64 {
    let Some(&o) = p.first() else { return 0.0 };
    // Seen from the first corner: small shapes far from the origin keep all their digits.
    p.windows(2).map(|w| turn(o, w[0], w[1])).sum::<f64>() / 2.0
}

/// Between the arms of `[end, corner, end]`, at most 180 degrees.
fn angle(p: &[Point]) -> Option<f64> {
    let [a, o, b] = *p else { return None };
    if a == o || b == o {
        return None;
    }
    let dot = (a[0] - o[0]) * (b[0] - o[0]) + (a[1] - o[1]) * (b[1] - o[1]);
    Some(turn(o, a, b).abs().atan2(dot).to_degrees())
}

/// Twice the area of the triangle; positive when it turns to the left.
fn turn(o: Point, a: Point, b: Point) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Whether the closed outline passes through itself. Touching does not count.
fn crosses(p: &[Point]) -> bool {
    let n = p.len();
    let edge = |i: usize| (p[i], p[(i + 1) % n]);
    (0..n).any(|i| {
        let (a, b) = edge(i);
        (i + 2..n).any(|k| {
            let (c, d) = edge(k);
            let apart = |x: f64, y: f64| (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0);
            apart(turn(a, b, c), turn(a, b, d)) && apart(turn(c, d, a), turn(c, d, b))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MM: f64 = 25.4 / 72.0;

    /// Off by less than a nanometre, with both in millimetres.
    fn exact(got: f64, want: f64) {
        assert!((got - want).abs() < 1e-6, "{got} is not {want}");
    }
    fn pt(mm: f64) -> f64 {
        mm / MM
    }

    #[test]
    fn lengths_are_right_to_the_nanometre() {
        // From a hair to a kilometre, in every direction, anywhere on the largest page there is.
        for scale in [1.0, 20.0, 48.0, 100.0, 500.0, 2500.0] {
            for mm in [0.05, 1.0, 87.3, 1189.0] {
                for deg in 0..360 {
                    let (s, c) = f64::from(deg).to_radians().sin_cos();
                    for at in [[0.0, 0.0], [14_000.0, -9_000.5]] {
                        let b = [at[0] + pt(mm) * c, at[1] + pt(mm) * s];
                        exact(value(Quantity::Distance, &[at, b], MM * scale).unwrap(), mm * scale);
                    }
                }
            }
        }
        let steps: Vec<Point> = (0..=1000).map(|i| [pt(f64::from(i) * 0.1), 700.0]).collect();
        exact(value(Quantity::Perimeter, &steps, MM * 100.0).unwrap(), 10_000.0);
    }

    #[test]
    fn areas_are_right_whichever_way_they_are_drawn() {
        // An L-shaped room of 5 x 4 m with a corner of 2 x 1.5 m missing, drawn 1 to 50.
        let room = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [60.0, 50.0], [60.0, 80.0], [0.0, 80.0]];
        for deg in (0..360).step_by(7) {
            let (s, c) = f64::from(deg).to_radians().sin_cos();
            let mut p: Vec<Point> =
                room.iter().map(|[x, y]| [5000.0 + pt(x * c - y * s), 3000.0 + pt(x * s + y * c)]).collect();
            for _ in 0..2 {
                exact(value(Quantity::Area, &p, MM * 50.0 / 1000.0).unwrap(), 17.0);
                p.reverse();
            }
        }
        // A thousand-sided circle.
        let n = 1000.0;
        let ring: Vec<Point> = (0..1000)
            .map(|i| (f64::from(i) / n * std::f64::consts::TAU).sin_cos())
            .map(|(s, c)| [900.0 + 300.0 * c, 900.0 + 300.0 * s])
            .collect();
        exact(value(Quantity::Area, &ring, 1.0).unwrap(), n / 2.0 * 90_000.0 * (std::f64::consts::TAU / n).sin());
    }

    #[test]
    fn angles_are_right_all_the_way_round() {
        for turn in 0..360 {
            for deg in 1..=180 {
                let at = |d: i32, r: f64| {
                    let (s, c) = f64::from(d).to_radians().sin_cos();
                    [612.0 + r * c, 792.0 + r * s]
                };
                for other in [turn + deg, turn - deg] {
                    let v = value(Quantity::Angle, &[at(turn, 90.0), [612.0, 792.0], at(other, 7.5)], 3.0).unwrap();
                    assert!((v - f64::from(deg)).abs() < 1e-10, "{v} is not {deg}");
                }
            }
        }
    }

    #[test]
    fn what_has_no_value_gets_none() {
        let bow = [[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]];
        let s = Scale { factor: 1.0, unit: "m", decimals: 1 };
        assert_eq!(label(Quantity::Area, &bow, s), "Outline Crosses Itself");
        assert_eq!(label(Quantity::Area, &bow[..2], s), "Nothing to Measure");
        assert_eq!(value(Quantity::Distance, &bow[..1], 1.0), None);
        assert_eq!(value(Quantity::Angle, &[[1.0, 1.0], [1.0, 1.0], [2.0, 2.0]], 1.0), None);
        // Ending on the first corner, or two rooms that share one, is no crossing.
        assert_eq!(value(Quantity::Area, &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 0.0]], 1.0), Some(8.0));
        let hourglass = [[0.0, 0.0], [4.0, 0.0], [2.0, 2.0], [4.0, 4.0], [0.0, 4.0], [2.0, 2.0]];
        assert_eq!(value(Quantity::Area, &hourglass, 1.0), Some(8.0));
    }

    #[test]
    fn labels_round_as_people_do() {
        let line = |x: f64| [[0.0, 0.0], [x, 0.0]];
        let show = |x, decimals| label(Quantity::Distance, &line(x), Scale { factor: 1.0, unit: "m", decimals });
        assert_eq!(show(2.5, 0), "3 m");
        assert_eq!(show(1.005, 2), "1.01 m");
        assert_eq!(show(0.125, 2), "0.13 m");
        assert_eq!(show(2.4999, 0), "2 m");
        assert_eq!(show(1.000000001, 9), "1.000000001 m");
        assert_eq!(show(7.0, 40), "7.000000000 m");
        let m = Scale { factor: 0.5, unit: "m", decimals: 1 };
        assert_eq!(label(Quantity::Distance, &[[0.0, 0.0], [30.0, 40.0]], m), "25.0 m");
        assert_eq!(label(Quantity::Area, &[[0.0, 0.0], [0.0, 10.0], [10.0, 10.0], [10.0, 0.0]], m), "25.0 m²");
        assert_eq!(label(Quantity::Angle, &[[5.0, 0.0], [0.0, 0.0], [0.0, 9.0]], m), "90.0°");
    }
}
