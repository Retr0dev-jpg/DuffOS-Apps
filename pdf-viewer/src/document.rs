//! A document that is open: where its pages are in the window, which of them are drawn, and
//! what is marked in it.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::mem;
use core::ops::Range;

use duffos_sdk::gui::canvas::Rect;
use pdf::{GAP, Heading, Layout, Link, Sheet, Spot, Strip, Target, Text, Way, scale};

use super::desk::{Fault, Wanted, Wishes};

/// The text of so many pages in front of those in view, and behind them, is kept.
const TEXTS: usize = 4;
/// So many places are remembered for going back to them.
const MOST_PLACES: usize = 64;

/// What a zoom follows when the window gets another size.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Width,
    Page,
    No,
}

/// A page that was drawn.
pub struct Kept {
    pub wanted: Wanted,
    pub sheet: Sheet,
    /// It has far fewer dots than there is room for: there is too little memory for more, or
    /// it would have more than a page can have.
    pub coarse: bool,
}

/// A character of the text of the document: the page, and its number there.
pub type Letter = (usize, usize);

/// A place in the document that can be gone back to: the page, and which part of it is at the
/// top of the window.
pub type Place = (usize, f64);

/// A document that is open.
pub struct Document {
    pub strip: Strip,
    pub layout: Layout,
    pub zoom: f64,
    pub fit: Fit,
    /// How wide the widest page in view is, with what is beside it.
    pub width: i32,
    /// How far it is scrolled.
    pub left: i32,
    pub top: i64,
    pub kept: Vec<Kept>,
    pub faults: BTreeMap<usize, Fault>,
    pub texts: BTreeMap<usize, (Text, Vec<Link>)>,
    /// Pages whose text ended the thread.
    pub silent: Arc<BTreeSet<usize>>,
    pub outline: Option<Vec<Heading>>,
    /// What is marked: from where it was begun, to where it goes.
    pub marked: Option<(Letter, Letter)>,
    pub trail: Vec<Place>,
}

impl Document {
    pub fn new(strip: Strip) -> Self {
        let layout = strip.layout(100.0);
        Self {
            strip,
            layout,
            zoom: 100.0,
            fit: Fit::Width,
            width: 0,
            left: 0,
            top: 0,
            kept: Vec::new(),
            faults: BTreeMap::new(),
            texts: BTreeMap::new(),
            silent: Arc::default(),
            outline: None,
            marked: None,
            trail: Vec::new(),
        }
    }

    // --- Places -------------------------------------------------------------------

    /// Where a page is in the window.
    pub fn page_rect(&self, page: usize, room: Rect) -> Rect {
        let (width, height) = self.layout.size(page);
        // One that fits is in the middle, wherever the wide one beside it is.
        let left = if width + 2 * GAP <= room.w { (room.w - width) / 2 } else { (self.width - width) / 2 - self.left };
        let far = i64::from(i32::MAX / 4);
        let top = (self.layout.top(page) - self.top).clamp(-far, far) as i32;
        Rect::new(room.x + left, room.y + top, width, height)
    }

    pub fn visible(&self, room: Rect) -> Range<usize> {
        self.layout.visible(self.top, self.top + i64::from(room.h))
    }

    /// The page that is read, counted from 0.
    pub fn current(&self, room: Rect) -> usize {
        self.layout.current(self.top, self.top + i64::from(room.h))
    }

    /// The page at a point of the window, or the nearest one, and where on it that is, in
    /// points.
    pub fn at(&self, (x, y): (i32, i32), room: Rect) -> Option<(usize, f32, f32)> {
        let distance = |page: usize| {
            let rect = self.page_rect(page, room);
            (rect.y - y).max(y - rect.bottom() + 1).max(0)
        };
        let page = self.visible(room).min_by_key(|&page| distance(page))?;
        let rect = self.page_rect(page, room);
        let points = |pixels: i32| (f64::from(pixels) / scale(self.zoom)) as f32;
        Some((page, points(x - rect.x), points(y - rect.y)))
    }

    /// Where a spot of a page is in the window.
    pub fn spot_rect(&self, page: usize, spot: &Spot, room: Rect) -> Rect {
        let rect = self.page_rect(page, room);
        let pixels = |points: f32| (f64::from(points) * scale(self.zoom)) as i32;
        let (left, top) = (pixels(spot.left), pixels(spot.top));
        let (width, height) = (pixels(spot.right) - left, pixels(spot.bottom) - top);
        Rect::new(rect.x + left, rect.y + top, width.max(1), height.max(1)).intersect(&rect)
    }

    /// Keeps the view on the pages.
    pub fn settle(&mut self, room: Rect) {
        self.top = self.top.min(self.layout.height - i64::from(room.h)).max(0);
        self.width = self.visible(room).map(|page| self.layout.size(page).0 + 2 * GAP).max().unwrap_or(0);
        self.left = self.left.min(self.width - room.w).max(0);
    }

    /// Goes to another zoom. What is at a point of the window stays there.
    pub fn set_zoom(&mut self, zoom: f64, at: (i32, i32), room: Rect) {
        let held = self.at(at, room);
        if zoom != self.zoom {
            // In another size there may be enough for it.
            self.faults.retain(|_, fault| *fault != Fault::NoMemory);
        }
        let before = mem::replace(&mut self.zoom, zoom);
        self.layout = self.strip.layout(zoom);
        if let Some((page, x, y)) = held {
            (self.left, self.width) = (0, self.layout.size(page).0 + 2 * GAP);
            let rect = self.page_rect(page, room);
            // What is between two pages is as large in every zoom.
            let pixels = |points: f32| f64::from(points) * scale(if points < 0.0 { before } else { zoom });
            self.top += i64::from(rect.y) + pixels(y) as i64 - i64::from(at.1);
            self.left = rect.x + pixels(x) as i32 - at.0;
        }
        self.settle(room);
    }

    /// The zoom that shows the page at hand as it is to be shown.
    pub fn fitted(&self, room: Rect) -> Option<f64> {
        let (width, height) = (room.w - 2 * GAP, room.h - 2 * GAP);
        let page = self.current(room);
        match self.fit {
            Fit::Width => Some(self.strip.fit_width(page, width)),
            Fit::Page => Some(self.strip.fit(page, (width, height))),
            Fit::No => None,
        }
    }

    pub fn place(&self, room: Rect) -> Place {
        let page = self.current(room);
        let (top, height) = (self.layout.top(page), self.layout.size(page).1);
        (page, (self.top - top) as f64 / f64::from(height))
    }

    pub fn go_back(&mut self, (page, part): Place) {
        self.top = self.layout.top(page) + (part * f64::from(self.layout.size(page).1)) as i64;
    }

    /// Goes to a place, and remembers this one.
    pub fn go(&mut self, target: Target, room: Rect) {
        if self.trail.len() == MOST_PLACES {
            self.trail.remove(0);
        }
        self.trail.push(self.place(room));
        let below = target.top.map_or(0, |top| (f64::from(top) * scale(self.zoom)) as i64);
        self.top = self.layout.top(target.page) + below - i64::from(GAP);
        self.settle(room);
    }

    // --- What is drawn ---------------------------------------------------------------

    /// What has to be drawn, and to be read, for what is in view. What is not needed any
    /// more goes. All pages together may take so many bytes.
    pub fn wishes(&mut self, room: Rect, budget: usize) -> Wishes {
        let visible = self.visible(room);
        let each = budget / visible.len().max(1);
        let wanted = |page: usize| (page, self.strip.scale(page, self.zoom, each));
        let bytes = |(page, scale): Wanted| {
            let (width, height) = self.strip.size(page);
            (4.0 * width * height * scale * scale) as usize
        };
        let mut pages: Vec<Wanted> = visible.clone().map(wanted).collect();
        let mut taken: usize = pages.iter().map(|page| bytes(*page)).sum();
        let mut ahead = Vec::new();
        for page in [Some(visible.end), visible.start.checked_sub(1)].into_iter().flatten() {
            let next = wanted(page.min(self.strip.count() - 1));
            taken = taken.saturating_add(bytes(next));
            if page == next.0 && taken <= budget {
                ahead.push(next);
            }
        }
        // A page in another size stays until it is there in this one.
        let is_there = |page: &Wanted| self.kept.iter().any(|kept| kept.wanted == *page);
        let missing: Vec<usize> = pages.iter().filter(|page| !is_there(page)).map(|(page, _)| *page).collect();
        self.kept.retain(|kept| {
            pages.contains(&kept.wanted) || ahead.contains(&kept.wanted) || missing.contains(&kept.wanted.0)
        });
        for list in [&mut pages, &mut ahead] {
            list.retain(|page| !self.faults.contains_key(&page.0) && !self.kept.iter().any(|kept| kept.wanted == *page));
        }

        let marked = self.marked_pages();
        let near = visible.start.saturating_sub(TEXTS)..visible.end + TEXTS;
        self.texts.retain(|page, _| near.contains(page) || marked.contains(page));
        let is_missing = |page: &usize| !self.texts.contains_key(page) && !self.silent.contains(page);
        let mut texts: Vec<usize> = visible.clone().filter(is_missing).collect();
        texts.extend(marked.filter(is_missing).filter(|page| !visible.contains(page)));
        Wishes { pages, texts, outline: self.outline.is_none(), search: None, ahead }
    }

    /// Whether everything in view is there.
    pub fn is_drawn(&self, room: Rect) -> bool {
        self.visible(room).all(|page| self.faults.contains_key(&page) || self.kept.iter().any(|kept| kept.wanted.0 == page))
    }

    // --- What is marked ------------------------------------------------------------------

    pub fn marked_pages(&self) -> Range<usize> {
        self.marked.map_or(0..0, |(from, to)| from.0.min(to.0)..from.0.max(to.0) + 1)
    }

    /// The marked characters of a page.
    pub fn marked_on(&self, page: usize) -> Range<usize> {
        let Some((from, to)) = self.marked else { return 0..0 };
        let (from, to) = (from.min(to), from.max(to));
        let count = self.texts.get(&page).map_or(0, |(text, _)| text.count());
        if page < from.0 || page > to.0 {
            return 0..0;
        }
        let start = if page == from.0 { from.1.min(count) } else { 0 };
        let end = if page == to.0 { to.1.min(count) } else { count };
        start..end
    }

    /// Whether the text of a marked page is still to be read. What is marked is not all there
    /// until then.
    pub fn is_reading_marked(&self) -> bool {
        self.marked_pages().any(|page| !self.texts.contains_key(&page) && !self.silent.contains(&page))
    }

    /// What is marked, but no more than a little over `most` bytes of it: a page can have more
    /// letters than there is memory for.
    pub fn marked_text(&self, most: usize) -> String {
        let mut marked = String::new();
        for page in self.marked_pages() {
            let Some((text, _)) = self.texts.get(&page) else { continue };
            let Range { start, end } = self.marked_on(page);
            if start == end {
                continue;
            }
            if !marked.is_empty() {
                marked.push('\n');
            }
            // A character has a byte at least.
            marked.push_str(&text.copy(start..end.min(start + most + 1)));
            if marked.len() > most {
                break;
            }
        }
        marked
    }

    /// The character nearest to a point of the window.
    pub fn letter_at(&self, at: (i32, i32), room: Rect) -> Option<Letter> {
        let (page, x, y) = self.at(at, room)?;
        let (text, _) = self.texts.get(&page)?;
        (!text.is_empty()).then(|| (page, text.nearest(x, y)))
    }

    pub fn link_at(&self, at: (i32, i32), room: Rect) -> Option<&Way> {
        let (page, x, y) = self.at(at, room)?;
        let (_, links) = self.texts.get(&page)?;
        // The one that was put there last is above the others.
        links.iter().rev().find(|link| link.spot.contains(x, y)).map(|link| &link.way)
    }

    /// The heading that what is in view belongs to.
    pub fn heading(&self, room: Rect) -> Option<usize> {
        let page = self.current(room);
        let end = self.top + i64::from(room.h / 3);
        let is_above = |heading: &Heading| {
            heading.target.is_some_and(|target| match target.top {
                Some(top) => self.layout.top(target.page) + (f64::from(top) * scale(self.zoom)) as i64 <= end,
                None => target.page <= page,
            })
        };
        self.outline.as_ref()?.iter().rposition(is_above)
    }
}
