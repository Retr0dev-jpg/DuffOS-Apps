//! The pages of a document one below the other, as a window shows them: how large each is
//! in a zoom, where it begins, and which of them are in view.
//!
//! A document can have a hundred thousand pages. Their sizes are looked up once, all the
//! rest is sums over them.

use alloc::vec::Vec;
use core::ops::Range;

use hayro_interpret::hayro_syntax::Pdf;
use pdf_lite::float::Float;

use crate::{MOST_PIXELS, points};

/// So many pixels are between two pages, and above the first and below the last one.
pub const GAP: i32 = 12;

/// The zooms a button goes through, in percent. 100 is the size on paper, on a screen
/// with 96 pixels to the inch.
const ZOOMS: [f64; 17] = [
    10.0, 17.0, 25.0, 33.0, 50.0, 67.0, 75.0, 90.0, 100.0, 110.0, 125.0, 150.0, 175.0, 200.0, 250.0, 300.0, 400.0,
];
/// Pixels for a point at a zoom of 100.
const WHOLE: f64 = 96.0 / 72.0;

/// The sizes of all pages, in points.
pub struct Strip {
    pages: Vec<(f64, f64)>,
}

/// Where the pages are in one zoom.
pub struct Layout {
    /// Where each page begins, in pixels from the top.
    tops: Vec<i64>,
    sizes: Vec<(i32, i32)>,
    /// Of all of them, with what is between them.
    pub height: i64,
}

impl Strip {
    pub fn new(pdf: &Pdf) -> Self {
        Self::of(pdf.pages().iter().map(points))
    }

    /// Of pages that have these sizes.
    pub fn of(pages: impl Iterator<Item = (f64, f64)>) -> Self {
        // A page that says nonsense still has a place.
        let sane = |side: f64| if side.is_finite() { side.clamp(1.0, 200_000.0) } else { 1.0 };
        Self { pages: pages.map(|(width, height)| (sane(width), sane(height))).collect() }
    }

    pub fn count(&self) -> usize {
        self.pages.len()
    }

    /// The size of a page in points.
    pub fn size(&self, page: usize) -> (f64, f64) {
        self.pages.get(page).copied().unwrap_or((1.0, 1.0))
    }

    /// The zoom in which a page is so many pixels wide.
    pub fn fit_width(&self, page: usize, width: i32) -> f64 {
        in_range(100.0 * f64::from(width) / WHOLE / self.size(page).0)
    }

    /// The zoom in which a whole page is in a view of this size.
    pub fn fit(&self, page: usize, (width, height): (i32, i32)) -> f64 {
        self.fit_width(page, width).min(in_range(100.0 * f64::from(height) / WHOLE / self.size(page).1))
    }

    /// Where the pages are in a zoom.
    pub fn layout(&self, zoom: f64) -> Layout {
        let mut layout = Layout {
            tops: Vec::with_capacity(self.pages.len()),
            sizes: Vec::with_capacity(self.pages.len()),
            height: i64::from(GAP),
        };
        for page in &self.pages {
            // As `size` does it, but for a page that is too large to be drawn: that one is
            // drawn smaller, and stretched.
            let pixels = |points: f64| Float::ceil(points * scale(zoom) - 0.01).max(1.0) as i32;
            let (width, height) = (pixels(page.0), pixels(page.1));
            layout.tops.push(layout.height);
            layout.sizes.push((width, height));
            layout.height += i64::from(height) + i64::from(GAP);
        }
        layout
    }

    /// How many pixels a point gets when a page is drawn for a zoom: as many as it needs,
    /// but no more than fit in `bytes`, or than a page may have at all.
    pub fn scale(&self, page: usize, zoom: f64, bytes: usize) -> f64 {
        let (width, height) = self.size(page);
        let most = f64::from(MOST_PIXELS);
        let room = Float::sqrt(bytes as f64 / 4.0 / (width * height));
        scale(zoom).min(most / width).min(most / height).min(room)
    }
}

/// Pixels for a point in a zoom.
pub fn scale(zoom: f64) -> f64 {
    zoom / 100.0 * WHOLE
}

fn in_range(zoom: f64) -> f64 {
    zoom.clamp(ZOOMS[0], ZOOMS[ZOOMS.len() - 1])
}

/// The next zoom that is larger, or smaller. At the end it is the same one.
pub fn next_zoom(zoom: f64, larger: bool) -> f64 {
    // What is nearly there is there.
    let next = if larger {
        ZOOMS.iter().copied().find(|step| *step > zoom * 1.01)
    } else {
        ZOOMS.iter().copied().rev().find(|step| *step < zoom * 0.99)
    };
    next.unwrap_or_else(|| in_range(zoom))
}

impl Layout {
    /// Where a page begins.
    pub fn top(&self, page: usize) -> i64 {
        self.tops.get(page).copied().unwrap_or(0)
    }

    /// Its width and its height.
    pub fn size(&self, page: usize) -> (i32, i32) {
        self.sizes.get(page).copied().unwrap_or((1, 1))
    }

    /// The pages of which something is between two heights.
    pub fn visible(&self, from: i64, to: i64) -> Range<usize> {
        let first = self.tops.partition_point(|top| *top <= from).saturating_sub(1);
        // The one at the top may be over already: then only the gap below it is seen.
        let is_over = self.tops.get(first).is_some_and(|top| top + i64::from(self.sizes[first].1) <= from);
        let first = first + usize::from(is_over);
        let end = self.tops.partition_point(|top| *top < to);
        first..end.max(first)
    }

    /// The page somebody reads who sees what is between two heights: the one that takes
    /// most of it, and of two that are there as a whole the upper one.
    pub fn current(&self, from: i64, to: i64) -> usize {
        let seen = |page: usize| {
            let (top, height) = (self.tops[page], i64::from(self.sizes[page].1));
            let part = (top + height).min(to) - top.max(from);
            // A small page that is all there counts more than a part of a large one.
            if part == height { i64::MAX } else { part }
        };
        let visible = self.visible(from, to);
        let mut best = visible.start.min(self.tops.len().saturating_sub(1));
        for page in visible {
            if seen(page) > seen(best) {
                best = page;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_thousand() -> Strip {
        Strip::of((0..2_000).map(|page| if page == 7 { (842.0, 595.0) } else { (595.0, 842.0) }))
    }

    #[test]
    fn pages_are_one_below_the_other() {
        let layout = two_thousand().layout(75.0);
        assert_eq!(layout.top(0), 12);
        assert_eq!(layout.size(0), (595, 842));
        assert_eq!(layout.top(1), 12 + 842 + 12);
        assert_eq!(layout.top(8) - layout.top(7), 595 + 12);
        assert_eq!(layout.height, 12 + 1_999 * (842 + 12) + 595 + 12);
    }

    #[test]
    fn what_is_in_view_is_found() {
        let layout = two_thousand().layout(75.0);
        assert_eq!(layout.visible(0, 600), 0..1);
        assert_eq!(layout.visible(0, 900), 0..2);
        // Only the gap below the first page.
        assert_eq!(layout.visible(855, 860), 1..1);
        assert_eq!(layout.visible(853, 867), 0..2);
        let end = layout.height;
        assert_eq!(layout.visible(end - 600, end), 1_999..2_000);
        assert_eq!(layout.visible(end + 10, end + 20), 2_000..2_000);

        assert_eq!(layout.current(0, 600), 0);
        assert_eq!(layout.current(500, 1_100), 0);
        assert_eq!(layout.current(600, 1_200), 1);
        assert_eq!(layout.current(end, end + 600), 1_999);
        // Both are there: the first one.
        assert_eq!(layout.current(0, 2_000), 0);
        assert_eq!(Strip::of([].into_iter()).layout(100.0).current(0, 600), 0);
    }

    #[test]
    fn a_page_fits_into_the_window() {
        let strip = two_thousand();
        let zoom = strip.fit_width(0, 800);
        assert_eq!(strip.layout(zoom).size(0).0, 800);
        let zoom = strip.fit(0, (800, 600));
        assert_eq!(strip.layout(zoom).size(0), (424, 600));
        let zoom = strip.fit(7, (400, 600));
        assert_eq!(strip.layout(zoom).size(7).0, 400);
        // Not smaller or larger than anybody can read.
        assert_eq!(strip.fit_width(0, 1), 10.0);
        assert_eq!(strip.fit_width(0, 100_000), 400.0);
    }

    #[test]
    fn a_large_page_is_drawn_smaller() {
        let strip = Strip::of([(595.0, 842.0), (10_000.0, 20_000.0), (f64::NAN, -5.0)].into_iter());
        assert_eq!(strip.scale(0, 75.0, usize::MAX), 1.0);
        assert_eq!(strip.scale(1, 75.0, usize::MAX), 4_096.0 / 20_000.0);
        // A quarter of the bytes is half of the pixels each way.
        assert!((strip.scale(0, 75.0, 595 * 842) - 0.5).abs() < 1e-9);
        assert_eq!(strip.size(2), (1.0, 1.0));
        // And in the window it is as large as it says.
        assert_eq!(strip.layout(75.0).size(1), (10_000, 20_000));
    }

    #[test]
    fn zooms_go_up_and_down() {
        assert_eq!(next_zoom(100.0, true), 110.0);
        assert_eq!(next_zoom(100.0, false), 90.0);
        assert_eq!(next_zoom(99.9, true), 110.0);
        assert_eq!(next_zoom(83.0, true), 90.0);
        assert_eq!(next_zoom(83.0, false), 75.0);
        assert_eq!(next_zoom(400.0, true), 400.0);
        assert_eq!(next_zoom(10.0, false), 10.0);
    }
}
