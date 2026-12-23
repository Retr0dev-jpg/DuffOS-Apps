//! Outlines cut to the area that is drawn: nothing is left of them but straight
//! lines, and no line is outside.
//!
//! `tiny-skia` finds out which pixels are inside of an outline, and does it well as
//! long as the outline is near. It also takes the other ones, but calculates with too few
//! digits then, and a document that has lines a mile long, by mistake or on purpose,
//! ended the program.

use hayro_interpret::kurbo::{CubicBez, ParamCurve, PathEl, Point, QuadBez, Vec2};
use pdf_lite::float::Float;
use tiny_skia as skia;

/// Half of a quarter of a pixel: `tiny-skia` judges a pixel by four rows.
const NEAR_ENOUGH: f64 = 0.125;
/// A curve that needs more lines than this is halved first, and what is then outside
/// needs only one.
const MOST_LINES: f64 = 64.0;
/// How often a curve is halved. Then its parts are smaller than anything a number can
/// tell apart, however large it was.
const MOST_HALVES: u32 = 80;

/// The outline as `tiny-skia` wants it for an area that begins at zero, or nothing if
/// there is none, or if it leads to where no number is.
///
/// Every point is moved to the nearest one of the area. That changes nothing inside of
/// it: what goes around a point there still goes around it, as often as before.
pub fn cut(elements: impl Iterator<Item = PathEl>, width: usize, height: usize) -> Option<skia::Path> {
    let mut cut = Cut {
        size: Vec2::new(width as f64, height as f64),
        to: skia::PathBuilder::new(),
        first: Point::ZERO,
        last: Point::ZERO,
        written: Point::ZERO,
    };
    for element in elements {
        if !element.is_finite() {
            return None;
        }
        match element {
            PathEl::MoveTo(first) => {
                // What is filled is closed, whether it says so or not.
                cut.line(cut.first);
                (cut.first, cut.last) = (first, first);
                cut.written = cut.nearest(first);
                cut.to.move_to(cut.written.x as f32, cut.written.y as f32);
            }
            PathEl::LineTo(end) => cut.line(end),
            PathEl::QuadTo(by, end) => cut.curve(QuadBez::new(cut.last, by, end).raise(), MOST_HALVES),
            PathEl::CurveTo(by, and, end) => cut.curve(CubicBez::new(cut.last, by, and, end), MOST_HALVES),
            PathEl::ClosePath => cut.line(cut.first),
        }
    }
    cut.line(cut.first);
    cut.to.finish()
}

struct Cut {
    size: Vec2,
    to: skia::PathBuilder,
    /// Where the part of the outline began that is being cut, and where it is now.
    first: Point,
    last: Point,
    /// The last point in the area.
    written: Point,
}

impl Cut {
    fn nearest(&self, point: Point) -> Point {
        Point::new(point.x.clamp(0.0, self.size.x), point.y.clamp(0.0, self.size.y))
    }

    /// Whether points are all beyond the same side. So is then what is between them.
    fn are_beyond(&self, points: &[Point]) -> bool {
        points.iter().all(|point| point.x <= 0.0)
            || points.iter().all(|point| point.y <= 0.0)
            || points.iter().all(|point| point.x >= self.size.x)
            || points.iter().all(|point| point.y >= self.size.y)
    }

    fn write(&mut self, point: Point) {
        let point = self.nearest(point);
        if point != self.written {
            self.written = point;
            self.to.line_to(point.x as f32, point.y as f32);
        }
    }

    fn line(&mut self, end: Point) {
        let from = self.last;
        self.last = end;
        if !self.are_beyond(&[from, end]) {
            // Where the line goes in and out. Between two such places it is on one side of
            // each border, so it is right to move its ends only.
            let way = end - from;
            let mut cuts = [-from.x / way.x, (self.size.x - from.x) / way.x, -from.y / way.y, (self.size.y - from.y) / way.y];
            cuts.sort_unstable_by(f64::total_cmp);
            for part in cuts {
                if part > 0.0 && part < 1.0 {
                    self.write(from + way * part);
                }
            }
        }
        self.write(end);
    }

    fn curve(&mut self, curve: CubicBez, halves: u32) {
        let CubicBez { p0, p1, p2, p3 } = curve;
        if halves == 0 || self.are_beyond(&[p0, p1, p2, p3]) {
            return self.line(p3);
        }
        // How many lines of the same length of time stay so near to it: the formula of
        // Wang.
        let bend = |a: Point, b: Point, c: Point| ((a.to_vec2() - b.to_vec2()) + (c.to_vec2() - b.to_vec2())).hypot2();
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
    use alloc::vec::Vec;

    use hayro_interpret::kurbo::{BezPath, Circle, Shape as _};

    use super::*;

    /// The points of what is left of an outline in an area of ten by ten.
    fn points(path: &str) -> Vec<(f32, f32)> {
        let path = BezPath::from_svg(path).unwrap();
        let cut = cut(path.elements().iter().copied(), 10, 10);
        cut.map(|cut| cut.points().iter().map(|point| (point.x, point.y)).collect()).unwrap_or_default()
    }

    #[test]
    fn what_is_inside_stays_as_it_is() {
        assert_eq!(points("M1 1 L9 1 L9 9 Z"), [(1.0, 1.0), (9.0, 1.0), (9.0, 9.0), (1.0, 1.0)]);
        assert_eq!(points(""), []);
        assert_eq!(points("M1 1"), []);
    }

    #[test]
    fn what_is_outside_follows_the_sides() {
        // All around the area, and through its corners.
        let around = points("M-5 -5 L15 -5 L15 15 L-5 15 Z");
        assert_eq!(around, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (0.0, 0.0)]);
        // A line goes in on the left and out at the top.
        assert_eq!(points("M-5 10 L5 0 L20 -15 Z")[..3], [(0.0, 10.0), (0.0, 5.0), (5.0, 0.0)]);
        // Beside it there is nothing to go around.
        assert!(points("M20 1 L30 1 L25 9 Z").iter().all(|point| point.0 == 10.0));
    }

    #[test]
    fn a_curve_of_any_size_is_a_few_lines() {
        for radius in [3.0, 300.0, 3e6, 3e30, 3e300] {
            let circle = Circle::new((5.0, 5.0 - radius), radius).to_path(radius / 1e6);
            let path = cut(circle.elements().iter().copied(), 10, 10).unwrap();
            assert!((5..500).contains(&path.len()), "{radius}: {}", path.len());
        }
    }

    #[test]
    fn a_curve_stays_near() {
        let circle = Circle::new((50.0, 50.0), 40.0).to_path(0.001);
        let path = cut(circle.elements().iter().copied(), 100, 100).unwrap();
        for two in path.points().windows(2) {
            let middle = Point::new(f64::from(two[0].x + two[1].x) / 2.0, f64::from(two[0].y + two[1].y) / 2.0);
            assert!((middle.distance(Point::new(50.0, 50.0)) - 40.0).abs() < NEAR_ENOUGH + 0.001);
        }
    }

    #[test]
    fn numbers_that_are_none() {
        for number in [f64::NAN, f64::INFINITY] {
            let path = [PathEl::MoveTo(Point::ZERO), PathEl::LineTo(Point::new(5.0, number)), PathEl::LineTo(Point::new(5.0, 5.0))];
            assert!(cut(path.into_iter(), 10, 10).is_none());
        }
    }
}
