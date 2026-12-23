//! Which pixels a shape covers, and how much of each.
//!
//! Every shape on a page becomes one of these before it is painted: a filled
//! outline, a line, a letter, the edge of a picture, and what a clip lets through.

use alloc::rc::Rc;

use hayro_interpret::kurbo::{Affine, BezPath, Cap, Join, PathEl, Point, Rect};
use hayro_interpret::{FillRule, StrokeProps};
use pdf_lite::float::Float;
use tiny_skia as skia;

use crate::PageError;
use crate::fill::fill;
use crate::memory::{Block, Space};

/// A line whose dashes repeat in less than this many pixels looks as one without.
const SHORTEST_DASHES: f64 = 0.1;
/// A line of more dashes is drawn without them. Nobody can see so many on a page
/// of 4096 pixels, but a file can ask for them, and each takes memory.
const MOST_DASHES: f64 = 50_000.0;

/// A line along an outline of more parts than this is too much for a page.
const MOST_STROKED: usize = 200_000;
/// How many bytes `tiny-skia` takes for a line along an outline while it makes it, for each
/// straight part, for one whose ends and corners are round, and for a curve; and before
/// that for each part and for each dash. These are the most that was seen.
const FOR_STRAIGHT: u64 = 130;
const FOR_ROUND: u64 = 640;
const FOR_CURVE: u64 = 2600;
const FOR_PART: u64 = 80;
const FOR_DASH: u64 = 130;

/// A rectangle of whole pixels. It is empty when there is nothing between its
/// sides.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    /// No pixels.
    pub const NOTHING: Self = Self { left: 0, top: 0, right: 0, bottom: 0 };

    /// Every pixel of which the rectangle has at least a little. What is as little
    /// as an error of calculation does not count.
    pub fn around(rect: Rect) -> Self {
        const FAR: f64 = (1 << 28) as f64;
        const NEXT_TO_NOTHING: f64 = 1.0 / 256.0;
        let whole = |side: f64| side.clamp(-FAR, FAR) as i32;
        Self {
            left: whole((rect.x0 + NEXT_TO_NOTHING).floor()),
            top: whole((rect.y0 + NEXT_TO_NOTHING).floor()),
            right: whole((rect.x1 - NEXT_TO_NOTHING).ceil()),
            bottom: whole((rect.y1 - NEXT_TO_NOTHING).ceil()),
        }
    }

    pub fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    /// What is in both.
    pub fn meet(self, other: Self) -> Self {
        let both = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        if both.is_empty() { Self::NOTHING } else { both }
    }

    /// The smallest one that holds both.
    pub fn join(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn holds(self, other: Self) -> bool {
        other.is_empty() || self.meet(other) == other
    }

    pub fn width(self) -> usize {
        (self.right - self.left).max(0) as usize
    }

    pub fn height(self) -> usize {
        (self.bottom - self.top).max(0) as usize
    }

    pub fn pixels(self) -> usize {
        self.width() * self.height()
    }

    pub fn rect(self) -> Rect {
        Rect::new(self.left.into(), self.top.into(), self.right.into(), self.bottom.into())
    }
}

/// How much of each pixel of an area is covered: 255 is all of it.
pub struct Cover {
    pub area: Area,
    /// Row after row. Without them everything is covered.
    parts: Option<Block<u8>>,
}

impl Cover {
    /// Everything.
    pub fn whole(area: Area) -> Self {
        Self { area, parts: None }
    }

    /// Each part from the place it is at.
    pub fn new(area: Area, space: &Space) -> Result<Self, PageError> {
        Ok(Self { area, parts: Some(space.block(area.pixels(), 0)?) })
    }

    /// One row from its left side to its right one; without it everything is covered.
    pub fn row(&self, y: i32) -> Option<&[u8]> {
        let width = self.area.width();
        let row = (y - self.area.top) as usize;
        self.parts.as_ref().map(|parts| &parts[row * width..][..width])
    }

    /// All rows one behind the other, if there are any.
    pub fn parts_mut(&mut self) -> &mut [u8] {
        self.parts.as_deref_mut().unwrap_or_default()
    }

    /// Lets through only what the other one lets through as well. The other one has
    /// at least the area of this one.
    pub fn narrow(&mut self, other: &Self, space: &Space) -> Result<(), PageError> {
        let (area, width) = (self.area, self.area.width());
        if other.parts.is_none() || area.is_empty() {
            return Ok(());
        }
        if self.parts.is_none() {
            self.parts = Some(space.block(area.pixels(), 255)?);
        }
        for (y, row) in (area.top..).zip(self.parts_mut().chunks_exact_mut(width)) {
            if let Some(other_row) = other.row(y) {
                let skipped = (area.left - other.area.left) as usize;
                multiply(row, &other_row[skipped..][..width]);
            }
        }
        Ok(())
    }

    /// A rectangle, exactly: rows of tables are drawn as rectangles that are a
    /// fraction of a pixel high, and must not fall between the places a pixel is
    /// judged by.
    pub fn of_rect(rect: Rect, limits: Area, space: &Space) -> Result<Self, PageError> {
        let area = Area::around(rect).meet(limits);
        // How much of the pixel that begins there lies between the two sides.
        let part = |from: f64, to: f64, pixel: i32| {
            let pixel = f64::from(pixel);
            (to.min(pixel + 1.0) - from.max(pixel)).clamp(0.0, 1.0)
        };
        let is_whole = |from: f64, to: f64, first: i32, end: i32| {
            part(from, to, first) > 0.998 && part(from, to, end - 1) > 0.998
        };
        if area.is_empty()
            || is_whole(rect.x0, rect.x1, area.left, area.right)
                && is_whole(rect.y0, rect.y1, area.top, area.bottom)
        {
            return Ok(Self::whole(area));
        }
        let mut cover = Self::new(area, space)?;
        for (y, row) in (area.top..).zip(cover.parts_mut().chunks_exact_mut(area.width())) {
            let high = part(rect.y0, rect.y1, y) * 255.0;
            for (x, cover) in (area.left..).zip(row) {
                *cover = (high * part(rect.x0, rect.x1, x) + 0.5) as u8;
            }
        }
        Ok(cover)
    }

    /// The inside of an outline. `place` says where on the page its points are.
    pub fn of_path(
        path: &BezPath,
        place: Affine,
        rule: FillRule,
        limits: Area,
        space: &Space,
    ) -> Result<Self, PageError> {
        let area = Area::around(place.transform_rect_bbox(path.control_box())).meet(limits);
        Self::filled(area, path.elements().iter().map(|element| place * *element), rule, space)
    }

    /// A line along an outline, never thinner than `thinnest` pixels.
    pub fn of_line(
        path: &BezPath,
        place: Affine,
        line: &StrokeProps,
        thinnest: f64,
        limits: Area,
        space: &Space,
    ) -> Result<Self, PageError> {
        let scale = largest_scale(place);
        let outline_box = path.control_box();
        if !(scale > 0.0 && scale.is_finite() && outline_box.is_finite()) {
            return Ok(Self::whole(Area::NOTHING));
        }
        let width = (f64::from(line.line_width).abs() * scale).max(thinnest);
        let reach = width * f64::from(line.miter_limit).clamp(1.5, 100.0);
        let touched = place.transform_rect_bbox(outline_box).inflate(reach, reach);
        if Area::around(touched).meet(limits).is_empty() {
            return Ok(Self::whole(Area::NOTHING));
        }

        // The line is made where the outline is, since a page that is stretched makes
        // it broader one way than the other. But it is made in the size of the page, and
        // near to zero: `tiny-skia` calculates with half as many digits as this.
        let middle = outline_box.center().to_vec2();
        let near = Affine::scale(scale) * Affine::translate(-middle);
        let back = place * Affine::translate(middle) * Affine::scale(1.0 / scale);
        let is_too_much = || {
            space.leave_out();
            Ok(Self::whole(Area::NOTHING))
        };
        let is_curve = |element: &&PathEl| matches!(element, PathEl::QuadTo(..) | PathEl::CurveTo(..));
        let (parts, curves) = (path.elements().len(), path.elements().iter().filter(is_curve).count());
        // Curves are taken apart to find out how long they are.
        if space.room(parts as u64 * FOR_PART + curves as u64 * FOR_CURVE).is_err() {
            return is_too_much();
        }
        let Some(mut path) = outline(path, near) else {
            return Ok(Self::whole(Area::NOTHING));
        };
        if let Some((dashes, count)) = dashes(line, scale, &path) {
            if space.room((count as u64 + parts as u64) * FOR_DASH + curves as u64 * FOR_CURVE).is_err() {
                return is_too_much();
            }
            match path.dash(&dashes, 1.0) {
                Some(dashed) => path = dashed,
                None => return Ok(Self::whole(Area::NOTHING)),
            }
        }
        if path.len() > MOST_STROKED || space.room(needed_along(&path, line)).is_err() {
            return is_too_much();
        }
        let line = skia::Stroke {
            width: width as f32,
            miter_limit: line.miter_limit,
            line_cap: match line.line_cap {
                Cap::Butt => skia::LineCap::Butt,
                Cap::Round => skia::LineCap::Round,
                Cap::Square => skia::LineCap::Square,
            },
            line_join: match line.line_join {
                Join::Bevel => skia::LineJoin::Bevel,
                Join::Miter => skia::LineJoin::Miter,
                Join::Round => skia::LineJoin::Round,
            },
            dash: None,
        };
        let Some(path) = path.stroke(&line, 1.0) else {
            return Ok(Self::whole(Area::NOTHING));
        };
        let sides = path.bounds();
        let [left, top, right, bottom] =
            [sides.left(), sides.top(), sides.right(), sides.bottom()].map(f64::from);
        let touched = back.transform_rect_bbox(Rect::new(left, top, right, bottom));
        let area = Area::around(touched).meet(limits);
        let at = |point: skia::Point| back * Point::new(point.x.into(), point.y.into());
        let elements = path.segments().map(|segment| match segment {
            skia::PathSegment::MoveTo(end) => PathEl::MoveTo(at(end)),
            skia::PathSegment::LineTo(end) => PathEl::LineTo(at(end)),
            skia::PathSegment::QuadTo(by, end) => PathEl::QuadTo(at(by), at(end)),
            skia::PathSegment::CubicTo(by, and, end) => PathEl::CurveTo(at(by), at(and), at(end)),
            skia::PathSegment::Close => PathEl::ClosePath,
        });
        Self::filled(area, elements, FillRule::NonZero, space)
    }

    /// What of an area is inside of an outline on the page.
    fn filled(
        area: Area,
        elements: impl Iterator<Item = PathEl>,
        rule: FillRule,
        space: &Space,
    ) -> Result<Self, PageError> {
        let to_area = Affine::translate((-f64::from(area.left), -f64::from(area.top)));
        let mut cover = Self::new(area, space)?;
        if fill(elements.map(|element| to_area * element), rule, area.width(), cover.parts_mut()) {
            return Ok(cover);
        }
        space.leave_out();
        Ok(Self::whole(Area::NOTHING))
    }
}

/// A cover somewhere else on the page. A letter is drawn once and stands in many
/// places.
pub struct Placed {
    pub cover: Rc<Cover>,
    /// By how many pixels it is moved, to the right and downwards.
    pub by: [i32; 2],
}

impl Placed {
    pub fn area(&self) -> Area {
        let (area, [right, down]) = (self.cover.area, self.by);
        Area {
            left: area.left + right,
            top: area.top + down,
            right: area.right + right,
            bottom: area.bottom + down,
        }
    }

    pub fn row(&self, y: i32) -> Option<&[u8]> {
        self.cover.row(y - self.by[1])
    }
}

impl From<Cover> for Placed {
    fn from(cover: Cover) -> Self {
        Self { cover: Rc::new(cover), by: [0, 0] }
    }
}

/// Multiplies parts with parts.
pub fn multiply(parts: &mut [u8], by: &[u8]) {
    for (part, by) in parts.iter_mut().zip(by) {
        *part = part_of(*part, *by);
    }
}

/// A part of a part, both out of 255.
pub fn part_of(part: u8, by: u8) -> u8 {
    let product = u32::from(part) * u32::from(by) + 128;
    ((product + (product >> 8)) >> 8) as u8
}

/// How long the sides of a square of size 1 become, the longer one.
pub fn largest_scale(place: Affine) -> f64 {
    let (x, y) = scales(place);
    x.max(y)
}

/// How long a step to the right and one downwards become.
pub fn scales(place: Affine) -> (f64, f64) {
    let [a, b, c, d, _, _] = place.as_coeffs();
    (Float::sqrt(a * a + b * b), Float::sqrt(c * c + d * d))
}

/// If the outline is a rectangle that stands straight on the page: where.
pub fn straight_rect(path: &BezPath, place: Affine) -> Option<Rect> {
    let corners = match path.elements() {
        [PathEl::MoveTo(a), PathEl::LineTo(b), PathEl::LineTo(c), PathEl::LineTo(d), end @ ..] => {
            match end {
                [] | [PathEl::ClosePath] => [*a, *b, *c, *d],
                [PathEl::LineTo(last)] | [PathEl::LineTo(last), PathEl::ClosePath] if last == a => {
                    [*a, *b, *c, *d]
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    let [a, b, c, d] = corners.map(|corner| place * corner);
    let same = |a: f64, b: f64| (a - b).abs() < 1.0 / 256.0;
    let upright = same(a.x, b.x) && same(b.y, c.y) && same(c.x, d.x) && same(d.y, a.y);
    let flat = same(a.y, b.y) && same(b.x, c.x) && same(c.y, d.y) && same(d.x, a.x);
    (upright || flat).then(|| Rect::from_points(a, c))
}

/// If the outline is one line straight across or down the page, without dashes and
/// round ends: the rectangle it is.
pub fn straight_line(path: &BezPath, place: Affine, line: &StrokeProps) -> Option<Rect> {
    let [PathEl::MoveTo(from), PathEl::LineTo(to)] = path.elements() else { return None };
    // One that ends where it begins is no line across or down.
    let nowhere = from.distance(*to) * largest_scale(place) < 1.0 / 256.0;
    if nowhere || !line.dash_array.is_empty() || line.line_cap == Cap::Round {
        return None;
    }
    let half = f64::from(line.line_width).abs() / 2.0;
    let beyond = if line.line_cap == Cap::Square { half } else { 0.0 };
    let between = Rect::from_points(*from, *to);
    let rect = if from.y == to.y {
        between.inflate(beyond, half)
    } else if from.x == to.x {
        between.inflate(half, beyond)
    } else {
        return None;
    };
    // A line of no width is a line as well, but an outline would not be a rectangle.
    let corners = [(rect.x0, rect.y0), (rect.x1, rect.y1)].map(|corner| place * Point::from(corner));
    let [a, b, c, d, _, _] = place.as_coeffs();
    let straight = (b == 0.0 && c == 0.0) || (a == 0.0 && d == 0.0);
    straight.then(|| Rect::from_points(corners[0], corners[1]))
}

/// A long rectangle that is thinner than a pixel is a line to whoever sees it: a row
/// of a table, or what stands under a word. It has the pixels its middle is in, all of
/// them. Otherwise some lines of a table would be pale and others broad.
pub fn as_line(rect: Rect) -> Rect {
    let whole = |from: f64, to: f64| {
        let first = Float::floor((from + to) / 2.0);
        (first, first + 1.0)
    };
    let (mut x, mut y) = ((rect.x0, rect.x1), (rect.y0, rect.y1));
    if rect.height() < 1.0 && rect.width() >= 1.0 {
        y = whole(y.0, y.1);
    } else if rect.width() < 1.0 && rect.height() >= 1.0 {
        x = whole(x.0, x.1);
    }
    Rect::new(x.0, y.0, x.1, y.1)
}

/// The numbers of a place as `tiny-skia` wants them.
pub fn transform(place: Affine) -> skia::Transform {
    let [a, b, c, d, e, f] = place.as_coeffs().map(|number| number as f32);
    skia::Transform::from_row(a, b, c, d, e, f)
}

/// The outline as `tiny-skia` wants it for a line along it. There is none if nothing is
/// in it, or if it leads to where no number is.
fn outline(path: &BezPath, place: Affine) -> Option<skia::Path> {
    let mut to = skia::PathBuilder::new();
    let at = |point: Point| {
        let point = place * point;
        (point.x as f32, point.y as f32)
    };
    // A point that is closed at once is a dot when the ends of the line are round,
    // which `tiny-skia` only knows of a line that ends where it begins.
    let mut only_a_point = None;
    for element in path.elements() {
        let point = only_a_point.take();
        match *element {
            PathEl::MoveTo(end) => {
                let (x, y) = at(end);
                to.move_to(x, y);
                only_a_point = Some((x, y));
            }
            PathEl::LineTo(end) => {
                let (x, y) = at(end);
                to.line_to(x, y);
            }
            PathEl::QuadTo(by, end) => {
                let ((x1, y1), (x, y)) = (at(by), at(end));
                to.quad_to(x1, y1, x, y);
            }
            PathEl::CurveTo(by, and, end) => {
                let ((x1, y1), (x2, y2), (x, y)) = (at(by), at(and), at(end));
                to.cubic_to(x1, y1, x2, y2, x, y);
            }
            PathEl::ClosePath => match point {
                Some((x, y)) => to.line_to(x, y),
                None => to.close(),
            },
        }
    }
    to.finish()
}

/// How many bytes a line along an outline takes while it is made.
fn needed_along(path: &skia::Path, line: &StrokeProps) -> u64 {
    let is_round = line.line_cap == Cap::Round || line.line_join == Join::Round;
    let is_curve =
        |segment: &skia::PathSegment| matches!(segment, skia::PathSegment::QuadTo(..) | skia::PathSegment::CubicTo(..));
    let curves = path.segments().filter(is_curve).count() as u64;
    let straight = path.len() as u64 - curves;
    straight * if is_round { FOR_ROUND } else { FOR_STRAIGHT } + curves * FOR_CURVE
}

/// How long an outline is at the most: a curve is no longer than the way along the points
/// it is made of.
fn longest(path: &skia::Path) -> f64 {
    let (mut first, mut last, mut sum) = (skia::Point::zero(), skia::Point::zero(), 0.0);
    let mut go = |from: &mut skia::Point, to: skia::Point| {
        sum += f64::from(from.distance(to));
        *from = to;
    };
    for segment in path.segments() {
        match segment {
            skia::PathSegment::MoveTo(to) => (first, last) = (to, to),
            skia::PathSegment::LineTo(to) => go(&mut last, to),
            skia::PathSegment::QuadTo(by, to) => {
                go(&mut last, by);
                go(&mut last, to);
            }
            skia::PathSegment::CubicTo(by, and, to) => {
                go(&mut last, by);
                go(&mut last, and);
                go(&mut last, to);
            }
            skia::PathSegment::Close => go(&mut last, first),
        }
    }
    sum
}

/// The dashes of a line along an outline in pixels, and how many of them it has at the
/// most. Nothing if it is drawn as if it had none.
fn dashes(line: &StrokeProps, scale: f64, path: &skia::Path) -> Option<(skia::StrokeDash, f64)> {
    let period: f64 = line.dash_array.iter().map(|length| f64::from(length.abs())).sum::<f64>() * scale;
    let count = longest(path) / period * line.dash_array.len() as f64;
    if !(period >= SHORTEST_DASHES && count <= MOST_DASHES) {
        return None;
    }
    let mut lengths: alloc::vec::Vec<f32> =
        line.dash_array.iter().map(|length| (f64::from(length.abs()) * scale) as f32).collect();
    // A dash, a gap, a dash: then the next one is a gap.
    if lengths.len() % 2 == 1 {
        lengths.extend_from_within(..);
    }
    Some((skia::StrokeDash::new(lengths, (f64::from(line.dash_offset) * scale) as f32)?, count))
}
