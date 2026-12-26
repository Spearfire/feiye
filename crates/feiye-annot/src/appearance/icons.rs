//! Sticky-note and attachment icons, drawn as vectors in a 20 x 20 box.

use super::{Drawing, Frame, Pen};
use feiye_content::{Blend, Canvas, Font, Paint};
use feiye_core::{Color, Matrix, Point, Rect};

/// Icon size when the caller only gives a position.
pub const SIZE: f64 = 20.0;

struct Ink {
    fill: Color,
    line: Color,
}

fn begin(pen: &Pen, rect: &Rect, angle: f64) -> (Canvas, Ink) {
    let fill = pen.color.unwrap_or(Color { r: 255, g: 209, b: 0 });
    let line = Color::from_rgb(fill.rgb().map(|v| v * 0.35));
    let f = Frame::new(rect, angle);
    let mut c = Canvas::new();
    c.save().opacity(pen.opacity, Blend::Normal);
    c.transform(&Matrix::scale(f.w / SIZE, f.h / SIZE).then(&f.m));
    c.fill_color(fill).stroke_color(line).line_width(1.0).round_lines();
    (c, Ink { fill, line })
}

fn poly(c: &mut Canvas, p: &[Point]) {
    c.polyline(p).close().paint(Paint::FillStroke);
}

pub fn note(pen: &Pen, rect: Rect, angle: f64, name: &str) -> Drawing {
    let (mut c, ink) = begin(pen, &rect, angle);
    let key: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let disc = Rect::new(1.0, 1.0, 19.0, 19.0);
    match key.as_str() {
        "check" => poly(&mut c, &[[2.0, 9.5], [5.0, 12.5], [8.0, 9.0], [15.5, 17.5], [18.5, 15.0], [8.2, 3.0]]),
        "circle" => {
            c.ellipse(&disc).ellipse(&disc.inflate(-4.0)).raw("B*");
        }
        "cross" => {
            let (a, b) = (3.2, 10.0);
            poly(
                &mut c,
                &[
                    [b, b + a], [b + 5.0, b + a + 5.0], [b + a + 5.0, b + 5.0], [b + a, b],
                    [b + a + 5.0, b - 5.0], [b + 5.0, b - a - 5.0], [b, b - a], [b - 5.0, b - a - 5.0],
                    [b - a - 5.0, b - 5.0], [b - a, b], [b - a - 5.0, b + 5.0], [b - 5.0, b + a + 5.0],
                ],
            );
        }
        "help" => {
            c.ellipse(&disc).paint(Paint::FillStroke).fill_color(ink.line);
            c.text(Font::SANS_BOLD, 14.0, [5.7, 5.0], "?");
        }
        "insert" => poly(&mut c, &[[10.0, 17.0], [18.0, 3.0], [2.0, 3.0]]),
        "key" => {
            poly(
                &mut c,
                &[[9.0, 11.0], [18.5, 11.0], [18.5, 5.5], [16.0, 5.5], [16.0, 8.5], [14.0, 8.5], [14.0, 6.5], [11.8, 6.5], [11.8, 8.5], [9.0, 8.5]],
            );
            c.ellipse(&Rect::new(1.0, 5.0, 10.5, 14.5)).ellipse(&Rect::new(3.2, 8.2, 6.4, 11.4)).raw("B*");
        }
        "newparagraph" => {
            poly(&mut c, &[[10.0, 19.0], [17.0, 10.5], [3.0, 10.5]]);
            c.fill_color(ink.line).text(Font::SANS_BOLD, 10.0, [2.8, 1.5], "NP");
        }
        "paragraph" => {
            c.rounded_rect(&disc, 3.0).paint(Paint::FillStroke).fill_color(ink.line);
            c.text(Font::SANS_BOLD, 14.0, [6.1, 5.3], "¶");
        }
        "rightarrow" => {
            poly(&mut c, &[[2.0, 7.5], [10.0, 7.5], [10.0, 3.0], [18.5, 10.0], [10.0, 17.0], [10.0, 12.5], [2.0, 12.5]])
        }
        "rightpointer" => poly(&mut c, &[[2.0, 3.0], [18.5, 10.0], [2.0, 17.0], [6.0, 10.0]]),
        "star" => {
            let p: Vec<Point> = (0..10)
                .map(|i| {
                    let (s, k) = (90.0 + 36.0 * i as f64).to_radians().sin_cos();
                    let r = if i % 2 == 0 { 9.3 } else { 4.0 };
                    [10.0 + r * k, 9.4 + r * s]
                })
                .collect();
            poly(&mut c, &p);
        }
        "uparrow" => {
            poly(&mut c, &[[7.5, 2.0], [7.5, 10.0], [3.0, 10.0], [10.0, 18.5], [17.0, 10.0], [12.5, 10.0], [12.5, 2.0]])
        }
        "upleftarrow" => {
            poly(&mut c, &[[2.0, 18.0], [13.0, 18.0], [9.8, 14.6], [18.0, 6.2], [13.8, 2.0], [5.4, 10.2], [2.0, 7.0]])
        }
        "note" => {
            c.rounded_rect(&Rect::new(2.5, 1.0, 17.5, 19.0), 1.5).paint(Paint::FillStroke);
            for y in [15.0, 11.7, 8.4, 5.1] {
                c.move_to([5.5, y]).line_to([14.5, y]).paint(Paint::Stroke);
            }
        }
        _ => {
            // Speech bubble.
            c.move_to([4.0, 18.5]).line_to([16.0, 18.5]).curve_to([18.0, 18.5], [19.0, 17.5], [19.0, 15.5]);
            c.line_to([19.0, 9.0]).curve_to([19.0, 7.0], [18.0, 6.0], [16.0, 6.0]).line_to([9.5, 6.0]);
            c.line_to([5.0, 1.5]).line_to([5.0, 6.0]).line_to([4.0, 6.0]).curve_to([2.0, 6.0], [1.0, 7.0], [1.0, 9.0]);
            c.line_to([1.0, 15.5]).curve_to([1.0, 17.5], [2.0, 18.5], [4.0, 18.5]).close().paint(Paint::FillStroke);
            for y in [14.7, 12.2, 9.7] {
                c.move_to([4.8, y]).line_to([15.2, y]).paint(Paint::Stroke);
            }
        }
    }
    c.restore();
    Drawing::new(c, rect)
}

pub fn file(pen: &Pen, rect: Rect, angle: f64, name: &str) -> Drawing {
    let (mut c, ink) = begin(pen, &rect, angle);
    match name.to_ascii_lowercase().as_str() {
        "graph" => {
            c.rounded_rect(&Rect::new(1.0, 1.0, 19.0, 19.0), 2.0).paint(Paint::FillStroke).fill_color(ink.line);
            for (x, h) in [(4.0, 5.0), (8.5, 8.0), (13.0, 12.0)] {
                c.rect(&Rect::new(x, 3.5, x + 3.0, 3.5 + h)).paint(Paint::Fill);
            }
        }
        "paperclip" => {
            let clip = |c: &mut Canvas| {
                c.move_to([6.5, 13.5]).line_to([6.5, 5.5]).curve_to([6.5, 1.0], [13.5, 1.0], [13.5, 5.5]);
                c.line_to([13.5, 15.5]).curve_to([13.5, 19.0], [8.8, 19.0], [8.8, 15.5]);
                c.line_to([8.8, 7.0]).curve_to([8.8, 5.0], [11.2, 5.0], [11.2, 7.0]).line_to([11.2, 13.5]);
                c.paint(Paint::Stroke);
            };
            c.line_width(2.6);
            clip(&mut c);
            c.stroke_color(ink.fill).line_width(1.3);
            clip(&mut c);
        }
        "tag" => {
            poly(&mut c, &[[1.5, 10.0], [7.0, 16.0], [18.5, 16.0], [18.5, 4.0], [7.0, 4.0]]);
            c.fill_color(ink.line).ellipse(&Rect::new(5.0, 8.7, 7.6, 11.3)).paint(Paint::Fill);
        }
        _ => {
            // Push pin.
            c.move_to([10.0, 7.0]).line_to([10.0, 1.0]).paint(Paint::Stroke);
            poly(&mut c, &[[5.5, 19.0], [14.5, 19.0], [14.5, 16.5], [13.0, 16.0], [13.6, 11.0], [16.5, 9.0], [16.5, 7.0], [3.5, 7.0], [3.5, 9.0], [6.4, 11.0], [7.0, 16.0], [5.5, 16.5]]);
        }
    }
    c.restore();
    Drawing::new(c, rect)
}
