//! Letters that have been drawn once.
//!
//! A page has some thousand letters and a few dozen different ones. What each
//! covers is kept, for every quarter of a pixel it can begin at, so that the distances
//! between letters stay even in small text.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use core::cell::RefCell;

use hayro_interpret::FillRule;
use hayro_interpret::font::OutlineGlyph;
use hayro_interpret::kurbo::Affine;
use pdf_lite::float::Float;

use crate::memory::Space;
use crate::shape::{Area, Cover, Placed};

/// Letters that are larger than this each way are drawn anew each time: there are
/// not many of them on a page.
const LARGEST: f64 = 128.0;
/// So many bytes are kept at most, and so many letters.
const BYTES: usize = 4 << 20;
const LETTERS: usize = 1 << 14;
/// The places in a pixel a letter can begin at, each way.
const PLACES: i64 = 4;

/// Which letter, how it is turned and stretched, and where in a pixel it begins.
type Key = (u128, [u32; 4], [u8; 2]);

pub struct Letters {
    known: RefCell<BTreeMap<Key, Rc<Cover>>>,
    space: Space,
}

impl Default for Letters {
    fn default() -> Self {
        Self { known: RefCell::default(), space: Space::new(BYTES) }
    }
}

impl Letters {
    /// What a letter covers, at its place. Nothing if it is too large to be kept, or too
    /// much for the room there is.
    pub fn letter(&self, glyph: &OutlineGlyph, place: Affine) -> Option<Placed> {
        let [a, b, c, d, x, y] = place.as_coeffs();
        // Farther away than any page is wide.
        if !(x.abs() < 1e6 && y.abs() < 1e6) {
            return None;
        }
        let split = |at: f64| {
            let quarters = Float::round(at * PLACES as f64) as i64;
            (quarters.div_euclid(PLACES) as i32, quarters.rem_euclid(PLACES) as u8)
        };
        let ((right, x), (down, y)) = (split(x), split(y));
        let key = (glyph.identifier().glyph_key(), [a, b, c, d].map(|part| (part as f32).to_bits()), [x, y]);
        if let Some(cover) = self.known.borrow().get(&key) {
            return Some(Placed { cover: cover.clone(), by: [right, down] });
        }

        let outline = glyph.outline();
        let place = Affine::new([a, b, c, d, f64::from(x) / PLACES as f64, f64::from(y) / PLACES as f64]);
        let size = place.transform_rect_bbox(outline.control_box());
        if !(size.width() <= LARGEST && size.height() <= LARGEST) {
            return None;
        }
        let everywhere = Area::around(size.inflate(1.0, 1.0));
        let draw = || Cover::of_path(&outline, place, FillRule::NonZero, everywhere, &self.space);
        if self.known.borrow().len() >= LETTERS {
            self.known.borrow_mut().clear();
        }
        let left_out = self.space.left_out();
        // It may be only the room for letters that is full. It can be so afterwards as well:
        // the text that is being drawn holds its own letters until it is on the page.
        let cover = draw().or_else(|_| {
            self.known.borrow_mut().clear();
            draw()
        });
        let cover = Rc::new(cover.ok()?);
        // An outline that is too much is counted where the page counts, not here.
        if self.space.left_out() != left_out {
            return None;
        }
        self.known.borrow_mut().insert(key, cover.clone());
        Some(Placed { cover, by: [right, down] })
    }
}
