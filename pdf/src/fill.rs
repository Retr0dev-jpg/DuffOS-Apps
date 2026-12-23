//! What is inside of an outline, row by row.
//!
//! `tiny-skia` can do this as well, and did at first. It wants the outline near the
//! page: it calculates with few digits, and with lines a mile long, which damaged
//! documents have, it ended in an assertion of its own. And a row with thousands of
//! thin things in it, which is what a dotted line is from far away, took it seconds.
//!
//! Each row of pixels is cut into some thinner ones. Through the middle of each of
//! them it is known where every line of the outline crosses it, and so what is inside;
//! how much that is of a pixel is then exact from left to right.

use alloc::vec::Vec;

use hayro_interpret::FillRule;
use hayro_interpret::kurbo::{CubicBez, ParamCurve, PathEl, Point, QuadBez};
use pdf_lite::float::Float;

/// Areas of at most so many pixels are cut into more rows. Letters and thin things need
/// that, and it costs too much for large ones.
const SMALL: usize = 1 << 14;
const ROWS_OF_SMALL: i64 = 16;
const ROWS: i64 = 5;
/// How far a line may be from the curve it stands for, in pixels.
const NEAR_ENOUGH: f64 = 0.02;
/// A curve that needs more lines than this is halved first, and what is then outside
/// of the area needs only one.
const MOST_LINES: f64 = 64.0;
/// An outline of more lines than this, or that cross more rows, is too much for a page:
/// it would take two hundred megabytes, or half a minute in which nobody could stop it.
/// It is still enough for six thousand lines from the top to the bottom of the largest
/// page.
const MOST_LINES_AT_ALL: usize = 1 << 21;
const MOST_CROSSINGS: i64 = 1 << 27;
/// How often a curve is halved. Then its parts are smaller than anything a number can
/// tell apart, however large it was.
const MOST_HALVES: u32 = 80;
/// A pixel is so many parts wide.
const PARTS: f64 = 256.0;

/// How much of each pixel is inside of an outline, for an area that begins at zero and
/// is `width` across; `parts` has its rows. If the outline leads to where no number is,
/// nothing is. The answer is whether it was done: an outline can be too much for a page.
#[must_use]
pub fn fill(elements: impl Iterator<Item = PathEl>, rule: FillRule, width: usize, parts: &mut [u8]) -> bool {
    if width == 0 || parts.is_empty() {
        return true;
    }
    let rows = if parts.len() <= SMALL { ROWS_OF_SMALL } else { ROWS };
    let Some(mut lines) = Outline::lines(elements, width, parts.len() / width, rows) else { return false };
    lines.sort_unstable_by_key(|line| line.first);

    let mut waiting = lines.into_iter().peekable();
    let mut crossed: Vec<Line> = Vec::new();
    // By how much more of a pixel is covered than of the one to its left. A line changes
    // that for two pixels, since it leaves only a part of the first one.
    let mut more = alloc::vec![0_i32; width + 2];
    let is_inside = |around: i32| match rule {
        FillRule::NonZero => around != 0,
        FillRule::EvenOdd => around % 2 != 0,
    };
    for (y, out) in (0_i64..).zip(parts.chunks_exact_mut(width)) {
        // The first pixel of the row that has something, and the end of them.
        let (mut first, mut end) = (width, 0);
        for row in y * rows..(y + 1) * rows {
            crossed.retain_mut(|line| {
                line.x += line.step;
                line.end > row
            });
            while let Some(line) = waiting.next_if(|line| line.first == row) {
                if crossed.try_reserve(1).is_err() {
                    return false;
                }
                crossed.push(line);
            }
            crossed.sort_unstable_by(|a, b| a.x.total_cmp(&b.x));
            let mut around = 0;
            for line in &crossed {
                let before = is_inside(around);
                around += line.way;
                let sign = i32::from(is_inside(around)) - i32::from(before);
                if sign != 0 {
                    let at = (line.x.clamp(0.0, width as f64) * PARTS) as usize;
                    let (pixel, part) = (at / PARTS as usize, (at % PARTS as usize) as i32);
                    more[pixel] += sign * (PARTS as i32 - part);
                    more[pixel + 1] += sign * part;
                    first = first.min(pixel);
                    end = end.max(pixel + 2);
                }
            }
        }
        let (whole, mut sum, mut part) = (rows as i32 * PARTS as i32, 0, 0);
        for (out, more) in out.iter_mut().zip(&mut more).take(end).skip(first) {
            // Between two lines all pixels are the same.
            if *more != 0 {
                sum += core::mem::take(more);
                part = ((sum * 255 + whole / 2) / whole) as u8;
            }
            *out = part;
        }
        // Where a line leaves on the right there is no pixel any more.
        more[width..].fill(0);
        if crossed.is_empty() && waiting.peek().is_none() {
            break;
        }
    }
    true
}

/// A line of the outline, from the first thin row whose middle it crosses.
struct Line {
    first: i64,
    /// The first one it does not cross any more.
    end: i64,
    /// Where it crosses the row, and how much farther to the right the next one.
    x: f64,
    step: f64,
    /// Down is 1 and up is -1: whoever goes from the left to the right through all
    /// lines of a row knows how often the outline goes around him.
    way: i32,
}

struct Outline {
    lines: Vec<Line>,
    /// How many more rows may be crossed by lines, and whether that was enough so far.
    crossings: i64,
    is_too_much: bool,
    size: Point,
    rows: f64,
    /// Where the part of the outline began that is being followed, and where it is now.
    first: Point,
    last: Point,
}

impl Outline {
    fn lines(elements: impl Iterator<Item = PathEl>, width: usize, height: usize, rows: i64) -> Option<Vec<Line>> {
        let mut outline = Self {
            lines: Vec::new(),
            crossings: MOST_CROSSINGS,
            is_too_much: false,
            size: Point::new(width as f64, height as f64),
            rows: rows as f64,
            first: Point::ZERO,
            last: Point::ZERO,
        };
        for element in elements {
            if !element.is_finite() {
                return Some(Vec::new());
            }
            if outline.is_too_much {
                return None;
            }
            match element {
                PathEl::MoveTo(first) => {
                    // What is filled is closed, whether it says so or not.
                    outline.line(outline.first);
                    (outline.first, outline.last) = (first, first);
                }
                PathEl::LineTo(end) => outline.line(end),
                PathEl::QuadTo(by, end) => outline.curve(QuadBez::new(outline.last, by, end).raise(), MOST_HALVES),
                PathEl::CurveTo(by, and, end) => outline.curve(CubicBez::new(outline.last, by, and, end), MOST_HALVES),
                PathEl::ClosePath => outline.line(outline.first),
            }
        }
        outline.line(outline.first);
        (!outline.is_too_much).then_some(outline.lines)
    }

    fn line(&mut self, end: Point) {
        let from = self.last;
        self.last = end;
        let (upper, lower, way) = if from.y < end.y { (from, end, 1) } else { (end, from, -1) };
        // Two lines that meet in a point calculate the same row from it, so one of them
        // crosses it and the other one does not.
        let row = |point: Point| Float::ceil(point.y.clamp(-1.0, self.size.y + 1.0) * self.rows - 0.5);
        let (first, end) = (row(upper).max(0.0), row(lower).min(self.size.y * self.rows));
        if first < end {
            let slope = (lower.x - upper.x) / (lower.y - upper.y);
            let x = upper.x + ((first + 0.5) / self.rows - upper.y) * slope;
            self.crossings -= end as i64 - first as i64;
            let is_full = self.lines.len() == self.lines.capacity();
            let more = self.lines.len().max(64);
            if self.crossings < 0
                || is_full && (self.lines.len() + more > MOST_LINES_AT_ALL || self.lines.try_reserve_exact(more).is_err())
            {
                self.is_too_much = true;
                return;
            }
            self.lines.push(Line { first: first as i64, end: end as i64, x, step: slope / self.rows, way });
        }
    }

    /// Whether all of these points are beyond the same side of the area. So is then
    /// everything between them, and any way from the first to the last one is as good.
    fn are_beyond(&self, points: &[Point]) -> bool {
        points.iter().all(|point| point.x <= 0.0)
            || points.iter().all(|point| point.y <= 0.0)
            || points.iter().all(|point| point.x >= self.size.x)
            || points.iter().all(|point| point.y >= self.size.y)
    }

    fn curve(&mut self, curve: CubicBez, halves: u32) {
        let CubicBez { p0, p1, p2, p3 } = curve;
        if halves == 0 || self.are_beyond(&[p0, p1, p2, p3]) {
            return self.line(p3);
        }
        // How many lines of the same length of time stay so near to it: the formula of
        // Wang.
        let bend = |a: Point, b: Point, c: Point| ((a - b) + (c - b)).hypot2();
        let bent = Float::sqrt(bend(p0, p1, p2).max(bend(p1, p2, p3)));
        let lines = Float::ceil(Float::sqrt(0.75 * bent / NEAR_ENOUGH)).max(1.0);
        if lines > MOST_LINES {
            let (first, second) = curve.subdivide();
            self.curve(first, halves - 1);
            return self.curve(second, halves - 1);
        }
        for line in 1..lines as u32 {
            self.line(curve.eval(f64::from(line) / lines));
        }
        self.line(p3);
    }
}

#[cfg(test)]
mod tests {
    use hayro_interpret::kurbo::{BezPath, Circle, Shape as _};

    use super::*;

    fn filled(path: &BezPath, rule: FillRule, width: usize, height: usize) -> Vec<u8> {
        let mut parts = alloc::vec![0; width * height];
        assert!(fill(path.elements().iter().copied(), rule, width, &mut parts));
        parts
    }

    /// An area of four by four.
    fn small(path: &str) -> [u8; 16] {
        filled(&BezPath::from_svg(path).unwrap(), FillRule::NonZero, 4, 4).try_into().unwrap()
    }

    #[test]
    fn parts_of_pixels() {
        assert_eq!(small("M1 1 L3 1 L3 3 L1 3 Z"), [0, 0, 0, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 0, 0, 0]);
        // It is closed if it is not, and it does not matter which way around it goes.
        assert_eq!(small("M1 3 L3 3 L3 1 L1 1"), small("M1 1 L3 1 L3 3 L1 3 Z"));
        assert_eq!(small("M0.5 0.25 L1.75 0.25 L1.75 1 L0.5 1 Z")[..4], [96, 143, 0, 0]);
        // Half of the square, and so half of each pixel on the way.
        assert_eq!(small("M0 0 L4 4 L0 4 Z"), [128, 0, 0, 0, 255, 128, 0, 0, 255, 255, 128, 0, 255, 255, 255, 128]);
        assert_eq!(small("M1 1"), [0; 16]);
        assert_eq!(small("M1 1 L3 1 Z"), [0; 16]);
    }

    #[test]
    fn what_is_outside_is_not_drawn_but_counts() {
        assert_eq!(small("M-5 -5 L9 -5 L9 9 L-5 9 Z"), [255; 16]);
        assert_eq!(small("M-1e300 -1e300 L1e300 -1e300 L1e300 1e300 L-1e300 1e300 Z"), [255; 16]);
        assert_eq!(small("M-1e9 1 L1e9 1 L1e9 3 L-1e9 3 Z")[..12], [[0; 4], [255; 4], [255; 4]].concat());
        assert_eq!(small("M-9 0 L-5 0 L-5 4 L-9 4 Z M5 0 L9 0 L9 4 L5 4 Z M0 -4 L4 -4 L4 0 L0 0 Z"), [0; 16]);
    }

    #[test]
    fn around_twice() {
        let twice = BezPath::from_svg("M0 0 L4 0 L4 4 L0 4 Z M1 1 L3 1 L3 3 L1 3 Z").unwrap();
        let sum = |rule| filled(&twice, rule, 4, 4).iter().filter(|part| **part == 255).count();
        assert_eq!((sum(FillRule::NonZero), sum(FillRule::EvenOdd)), (16, 12));
        // The other way around it is a hole.
        let hole = BezPath::from_svg("M0 0 L4 0 L4 4 L0 4 Z M1 1 L1 3 L3 3 L3 1 Z").unwrap();
        assert!(filled(&hole, FillRule::NonZero, 4, 4) == filled(&twice, FillRule::EvenOdd, 4, 4));
    }

    #[test]
    fn a_circle_has_the_area_of_one() {
        // A small area and a large one.
        for (radius, width) in [(20.3, 50), (300.7, 700)] {
            let circle = Circle::new((width as f64 / 2.0, width as f64 / 2.0), radius).to_path(0.0001);
            let sum: u64 = filled(&circle, FillRule::NonZero, width, width).iter().map(|part| u64::from(*part)).sum();
            let area = core::f64::consts::PI * radius * radius;
            assert!((sum as f64 / 255.0 - area).abs() < 0.002 * area, "{radius}: {sum}, {area}");
        }
    }

    #[test]
    fn a_curve_of_any_size_is_a_few_lines() {
        for radius in [3.0, 300.0, 3e6, 3e30, 3e300] {
            let circle = Circle::new((5.0, 5.0 - radius), radius).to_path(radius / 1e6);
            let lines = Outline::lines(circle.elements().iter().copied(), 10, 10, 16).unwrap();
            assert!((2..500).contains(&lines.len()), "{radius}: {}", lines.len());
        }
    }

    #[test]
    fn more_lines_than_there_may_be() {
        let start = core::iter::once(PathEl::MoveTo(Point::ZERO));
        // Many that are short, and fewer that go from the top to the bottom.
        for (lines, height) in [(MOST_LINES_AT_ALL + 2, 1), (200_000, 4000)] {
            let ends = (0..lines).map(|line| PathEl::LineTo(Point::new(1.0, if line % 2 == 0 { height as f64 } else { 0.0 })));
            let mut parts = alloc::vec![0; 4 * height];
            assert!(!fill(start.clone().chain(ends), FillRule::NonZero, 4, &mut parts));
        }
    }

    #[test]
    fn numbers_that_are_none() {
        for number in [f64::NAN, f64::INFINITY] {
            let path = [PathEl::MoveTo(Point::ZERO), PathEl::LineTo(Point::new(5.0, number)), PathEl::LineTo(Point::new(5.0, 5.0))];
            let mut parts = [0; 16];
            assert!(fill(path.into_iter(), FillRule::NonZero, 4, &mut parts));
            assert_eq!(parts, [0; 16]);
        }
    }
}
