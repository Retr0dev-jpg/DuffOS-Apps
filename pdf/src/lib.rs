//! Pages of PDF documents: the part of the PDF Viewer that needs no window.
//!
//! What a page says is worked out by `hayro-interpret`, which was taken over with
//! `hayro-font` (`TAKEN-OVER.md` says how and what was changed). It goes through the
//! page step by step and tells a drawer what to do: fill this outline, lay that
//! picture there, only within this clip. The drawer is here:
//!
//! | File | What it does |
//! |---|---|
//! | `draw.rs` | takes the steps, and keeps the clips and the groups |
//! | `shape.rs` | how much of each pixel a shape covers: outlines, lines, clips |
//! | `fill.rs` | what is inside of an outline |
//! | `letters.rs` | the same for letters, which are kept |
//! | `picture.rs` | pictures in the size they have on the page |
//! | `paint.rs` | gradients, and tiles that repeat |
//! | `layer.rs` | the colours of a page or a group, and how one thing is laid over another |
//! | `blend.rs` | the ways to do that which `tiny-skia` does not do rightly |
//! | `memory.rs` | the memory for it, which can be refused |
//!
//! `locked.rs` opens a document, with a password if it has one. `text.rs` goes through a
//! page in the same way as the drawer and takes the letters out of it, for finding,
//! marking and copying; and `places.rs` reads what leads from one place of a document to
//! another: its outline, and the links on its pages. `strip.rs` says where each page is
//! when all of them are one below the other, and `stretch.rs` shows one in another size
//! than it was drawn in.
//!
//! A document comes from anywhere, and nothing in it is believed: a page that would
//! need too much memory is an error, and one that would take for ever can be stopped.
//! Two things cannot be helped: `hayro-syntax` unpacks what is packed in a file without a
//! limit, and the interpreter puts a whole outline together before the drawer sees it, in
//! ten times the memory of its text and more. The program ends if there is not enough
//! memory for that.

#![no_std]

extern crate alloc;

mod blend;
mod draw;
mod fill;
mod layer;
mod letters;
mod locked;
mod memory;
mod paint;
mod picture;
mod places;
mod shape;
mod stretch;
mod strip;
mod text;

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub use hayro_interpret;
pub use hayro_interpret::hayro_syntax;
pub use locked::open;
pub use places::{Heading, Link, Places, Target, Way};
pub use stretch::{Part, stretch};
pub use strip::{GAP, Layout, Strip, next_zoom, scale};
pub use text::{Spot, Text, needle, text};

use hayro_interpret::hayro_syntax::object::dict::keys::{CONTENTS, USER_UNIT};
use hayro_interpret::hayro_syntax::object::{Array, Stream};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{Affine, Rect};
use hayro_interpret::{Context, InterpreterCache, InterpreterSettings, InterpreterWarning, TransformExt, interpret_page};

use draw::{Drawing, Shared};
use layer::Layer;
use letters::Letters;
use memory::Space;
use shape::Area;

/// A page is drawn with at most so many pixels each way.
pub const MOST_PIXELS: u32 = 4096;

/// So many bytes may be in use while a page is drawn, beside the page itself: for
/// its layers, clips, masks and tiles. Pictures while they are unpacked, and lines while
/// they are made, have a limit of their own in `memory.rs`.
const WORKSPACE: usize = 256 << 20;

/// White, and nothing shines through it.
const PAPER: u32 = u32::MAX;

/// A page that has been drawn.
pub struct Sheet {
    pub width: u32,
    pub height: u32,
    /// Row after row, as `0xFFRRGGBB`.
    pub pixels: Vec<u32>,
    /// How many things on the page could not be shown: what is to be drawn on it, if the
    /// file does not have it, pictures, gradients and tiles that are damaged, whatever needs too much memory or time, and notes without a picture
    /// of themselves. All text whose font could not be read is one more; it is there, with
    /// letters of another font.
    pub not_shown: u32,
}

/// Why a page was not drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageError {
    /// In this scale it would have more than [`MOST_PIXELS`] on a side.
    TooLarge,
    /// There is not enough memory, or it would take more than any page should.
    NoMemory,
    /// The one who asked for it does not want it any more.
    Stopped,
}

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "the page is too large to be drawn in this size",
            Self::NoMemory => "there is not enough memory for the page",
            Self::Stopped => "the page is not wanted any more",
        })
    }
}

impl Error for PageError {}

/// What is worth keeping from one page of a document to the next: its fonts, its
/// colours and the letters that have been drawn. It belongs to one document.
#[derive(Default)]
pub struct Cache<'a> {
    interpreter: InterpreterCache<'a>,
    letters: Letters,
}

impl Cache<'_> {
    pub fn new() -> Self {
        Self::default()
    }
}

/// How large a page is in points, of which 72 are an inch. Large plans say that their
/// numbers mean more than a point each.
pub fn points(page: &Page<'_>) -> (f64, f64) {
    let unit = page.raw().get::<f32>(USER_UNIT).filter(|unit| *unit > 0.0).unwrap_or(1.0);
    let (width, height) = page.render_dimensions();
    (f64::from(width) * f64::from(unit), f64::from(height) * f64::from(unit))
}

/// How many pixels a page has in a scale of so many pixels for a point.
pub fn size(page: &Page<'_>, scale: f64) -> Result<(u32, u32), PageError> {
    let (width, height) = points(page);
    let pixels = |points: f64| {
        // What is an error of calculation does not count. A page has at least a pixel.
        let pixels = pdf_lite::float::Float::ceil(points * scale - 0.01);
        if pixels <= f64::from(MOST_PIXELS) { Ok(pixels.max(1.0) as u32) } else { Err(PageError::TooLarge) }
    };
    Ok((pixels(width)?, pixels(height)?))
}

/// How many of the pieces with what is to be drawn on a page are not in the file, or cannot be
/// read. Without them a page looks as if there were nothing on it.
fn missing_contents(page: &Page<'_>) -> u32 {
    match page.raw().get::<Array<'_>>(CONTENTS) {
        Some(pieces) => (pieces.raw_iter().count() - pieces.filter_iter::<Stream<'_>>().count()) as u32,
        None => u32::from(page.raw().contains_key(CONTENTS) && page.page_stream().is_none()),
    }
}

/// Draws a page on white paper.
///
/// `stop` is asked before every step whether the page is still wanted. There are
/// some thousand steps on a page, or endlessly many: a few lines can say that
/// something is to be drawn ten times, which consists of ten times something else, and
/// so on.
pub fn draw<'a>(
    page: &Page<'a>,
    scale: f64,
    cache: &Cache<'a>,
    stop: &dyn Fn() -> bool,
) -> Result<Sheet, PageError> {
    let (width, height) = size(page, scale)?;
    let area = Area { left: 0, top: 0, right: width as i32, bottom: height as i32 };
    // The page itself does not count as workspace.
    let paper = Layer::new(area, PAPER, &Space::new(usize::MAX))?;

    let (pictures, text) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
    let (failed_pictures, failed_text) = (pictures.clone(), text.clone());
    let settings = InterpreterSettings {
        warning_sink: Arc::new(move |warning| match warning {
            InterpreterWarning::UnsupportedFont => failed_text.store(true, Ordering::Relaxed),
            _ => {
                failed_pictures.fetch_add(1, Ordering::Relaxed);
            }
        }),
        ..Default::default()
    };

    let shared = Shared::new(Space::new(WORKSPACE), &cache.letters, &pictures, stop);
    let mut drawing = Drawing::on(paper, &shared);
    // The page is stretched by less than a pixel, so that it ends where the pixels do.
    let (across, down) = page.render_dimensions();
    let place = Affine::scale_non_uniform(f64::from(width) / f64::from(across), f64::from(height) / f64::from(down))
        * page.initial_transform(true).to_kurbo();
    let whole = Rect::new(0.0, 0.0, width.into(), height.into());
    let mut context = Context::new(place, whole, &cache.interpreter, page.xref(), settings);
    interpret_page(page, &mut context, &mut drawing);
    shared.end()?;

    let mut pixels = drawing.finish().map(|paper| paper.pixels.take()).ok_or(PageError::NoMemory)?;
    // Red comes first in what is drawn, and blue on the screen.
    for pixel in &mut pixels {
        let [red, green, blue, _] = pixel.to_le_bytes();
        *pixel = u32::from_be_bytes([0xFF, red, green, blue]);
    }
    let not_shown = pictures
        .load(Ordering::Relaxed)
        .saturating_add(u32::from(text.load(Ordering::Relaxed)))
        .saturating_add(shared.space.left_out())
        .saturating_add(missing_contents(page));
    Ok(Sheet { width, height, pixels, not_shown })
}
