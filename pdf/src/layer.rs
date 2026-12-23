//! Layers of colours, and how one thing is laid over another.
//!
//! A pixel is four bytes, red first, and the colours are multiplied with how much
//! of the pixel they cover, which is the fourth: so `tiny-skia` has it, whose
//! ways to blend are used here, and so it is laid over others with the fewest steps.

use bytemuck::{cast_slice, cast_slice_mut};
use hayro_interpret::BlendMode;
use hayro_interpret::kurbo::Affine;
use tiny_skia as skia;

use crate::memory::{Block, Space};
use crate::shape::{Area, Cover, multiply, transform};
use crate::{PageError, blend};

/// At most so many pixels are blended at a time in one of the ways other than the
/// usual one, since that takes a copy of them.
const BLENDED: usize = 1 << 16;

/// A pixel nobody has painted.
pub const CLEAR: u32 = 0;

/// Colours for an area of the page.
pub struct Layer {
    pub area: Area,
    /// Row after row.
    pub pixels: Block<u32>,
}

impl Layer {
    pub fn new(area: Area, colour: u32, space: &Space) -> Result<Self, PageError> {
        Ok(Self { area, pixels: space.block(area.pixels(), colour)? })
    }

    /// The same for a larger area.
    pub fn grown(&self, area: Area, space: &Space) -> Result<Self, PageError> {
        let mut grown = Self::new(area, CLEAR, space)?;
        let skipped = (self.area.left - area.left) as usize;
        for y in self.area.top..self.area.bottom {
            let from = self.row(y);
            grown.row_mut(y)[skipped..][..from.len()].copy_from_slice(from);
        }
        Ok(grown)
    }

    fn row_at(&self, y: i32) -> usize {
        (y - self.area.top) as usize * self.area.width()
    }

    pub fn row(&self, y: i32) -> &[u32] {
        &self.pixels[self.row_at(y)..][..self.area.width()]
    }

    pub fn row_mut(&mut self, y: i32) -> &mut [u32] {
        let (at, width) = (self.row_at(y), self.area.width());
        &mut self.pixels[at..][..width]
    }

    /// This layer spread over an area: moved, turned and stretched, and again and
    /// again if it is a tile. `place` leads from its first pixel to the page.
    pub fn spread(&self, place: Affine, again: bool, smooth: bool, area: Area, space: &Space) -> Result<Self, PageError> {
        let mut spread = Self::new(area, CLEAR, space)?;
        let place = Affine::translate((-f64::from(area.left), -f64::from(area.top))) * place;
        let (width, height) = (area.width() as u32, area.height() as u32);
        let from = skia::PixmapRef::from_bytes(cast_slice(&self.pixels), self.area.width() as u32, self.area.height() as u32);
        let to = skia::PixmapMut::from_bytes(cast_slice_mut(&mut spread.pixels), width, height);
        let all = skia::Rect::from_xywh(0.0, 0.0, width as f32, height as f32);
        if let (Some(from), Some(mut to), Some(all)) = (from, to, all) {
            let paint = skia::Paint {
                shader: skia::Pattern::new(
                    from,
                    if again { skia::SpreadMode::Repeat } else { skia::SpreadMode::Pad },
                    if smooth { skia::FilterQuality::Bilinear } else { skia::FilterQuality::Nearest },
                    1.0,
                    transform(place),
                ),
                anti_alias: false,
                ..Default::default()
            };
            to.fill_rect(all, &paint, skia::Transform::identity(), None);
        }
        spread.pixels.iter_mut().for_each(settle);
        Ok(spread)
    }
}

/// What a shape is painted with.
#[derive(Clone, Copy)]
pub enum Source<'a> {
    Colour(u32),
    /// Has at least the area that is painted.
    Layer(&'a Layer),
}

/// What a soft mask lets through.
pub struct Mask {
    pub cover: Cover,
    /// The same everywhere outside of the area of the cover.
    pub outside: u8,
}

/// How something is laid on a layer.
pub struct Way<'a> {
    pub blend: BlendMode,
    /// Out of 255.
    pub strength: u8,
    /// What the clip leaves of it, at least as large as what is painted.
    pub clip: Option<&'a Cover>,
    pub mask: Option<&'a Mask>,
}

/// Lays a shape on a layer that has at least the area. `rows` gives the parts of
/// the shape for each row, from the left side of the area to the right one.
pub fn lay<'a>(
    layer: &mut Layer,
    area: Area,
    rows: impl Fn(i32) -> Option<&'a [u8]>,
    source: Source<'_>,
    way: &Way<'_>,
    space: &Space,
) -> Result<(), PageError> {
    let width = area.width();
    if area.is_empty() || way.strength == 0 {
        return Ok(());
    }
    let mut parts = space.block(width, 0_u8)?;
    // In the usual way a row goes straight onto the layer. In the others some rows are
    // made ready, and `tiny-skia` lays them on it, or `blend.rs` does.
    let usual = way.blend == BlendMode::Normal;
    let own = blend::of(way.blend);
    let at_a_time = if usual { 1 } else { (BLENDED / width).clamp(1, area.height()) };
    let mut ready = space.block(if usual { 0 } else { at_a_time * width }, CLEAR)?;

    for first in (area.top..area.bottom).step_by(at_a_time) {
        let end = (first + at_a_time as i32).min(area.bottom);
        for y in first..end {
            match rows(y) {
                Some(row) => parts.copy_from_slice(&row[..width]),
                None => parts.fill(255),
            }
            if way.strength != 255 {
                parts.iter_mut().for_each(|part| *part = crate::shape::part_of(*part, way.strength));
            }
            if let Some(clip) = way.clip
                && let Some(row) = clip.row(y)
            {
                multiply(&mut parts, &row[(area.left - clip.area.left) as usize..][..width]);
            }
            if let Some(mask) = way.mask {
                mask.apply(&mut parts, area.left, y);
            }
            let colours = match source {
                Source::Colour(colour) => Colours::Same(colour),
                Source::Layer(from) => {
                    Colours::Each(&from.row(y)[(area.left - from.area.left) as usize..][..width])
                }
            };
            if usual {
                let from = (area.left - layer.area.left) as usize;
                over(&mut layer.row_mut(y)[from..][..width], &parts, colours);
            } else {
                let row = &mut ready[(y - first) as usize * width..][..width];
                match colours {
                    Colours::Same(colour) => {
                        row.iter_mut().zip(&*parts).for_each(|(to, part)| *to = part_of_pixel(colour, *part));
                    }
                    Colours::Each(colours) => {
                        let parts = colours.iter().zip(&*parts);
                        row.iter_mut().zip(parts).for_each(|(to, (colour, part))| *to = part_of_pixel(*colour, *part));
                    }
                }
            }
        }
        if let Some(blend) = own {
            for y in first..end {
                let from = (area.left - layer.area.left) as usize;
                let ready = &ready[(y - first) as usize * width..][..width];
                let row = &mut layer.row_mut(y)[from..][..width];
                row.iter_mut().zip(ready).for_each(|(below, above)| blend::lay(*above, below, blend));
                row.iter_mut().for_each(settle);
            }
        } else if !usual {
            let height = (end - first) as usize;
            let (left, top) = (area.left - layer.area.left, first - layer.area.top);
            let (whole_width, whole_height) = (layer.area.width() as u32, layer.area.height() as u32);
            let from = skia::PixmapRef::from_bytes(cast_slice(&ready[..height * width]), width as u32, height as u32);
            let to = skia::PixmapMut::from_bytes(cast_slice_mut(&mut layer.pixels), whole_width, whole_height);
            if let (Some(from), Some(mut to)) = (from, to) {
                let paint = skia::PixmapPaint { blend_mode: of_skia(way.blend), ..Default::default() };
                to.draw_pixmap(left, top, from, &paint, skia::Transform::identity(), None);
            }
            for y in first..end {
                let from = (area.left - layer.area.left) as usize;
                layer.row_mut(y)[from..][..width].iter_mut().for_each(settle);
            }
        }
    }
    Ok(())
}

impl Mask {
    fn apply(&self, parts: &mut [u8], left: i32, y: i32) {
        let area = self.cover.area;
        let row = if (area.top..area.bottom).contains(&y) { self.cover.row(y) } else { Some(&[][..]) };
        // Without a row everything is let through, but only in the area.
        for (x, part) in (left..).zip(parts) {
            let through = match row {
                _ if x < area.left || x >= area.right => self.outside,
                Some(row) => row.get((x - area.left) as usize).copied().unwrap_or(self.outside),
                None => 255,
            };
            *part = crate::shape::part_of(*part, through);
        }
    }
}

enum Colours<'a> {
    Same(u32),
    Each(&'a [u32]),
}

/// The usual way: what lies on top hides what is below as far as it covers it.
fn over(below: &mut [u32], parts: &[u8], colours: Colours<'_>) {
    let put = |below: &mut u32, colour: u32, part: u8| {
        if part == 255 && colour >> 24 == 255 {
            *below = colour;
        } else if part != 0 {
            let colour = part_of_pixel(colour, part);
            *below = colour + part_of_pixel(*below, 255 - (colour >> 24) as u8);
        }
    };
    match colours {
        Colours::Same(colour) => {
            below.iter_mut().zip(parts).for_each(|(below, part)| put(below, colour, *part));
        }
        Colours::Each(colours) => {
            let parts = colours.iter().zip(parts);
            below.iter_mut().zip(parts).for_each(|(below, (colour, part))| put(below, *colour, *part));
        }
    }
}

/// No colour may be stronger than what it covers allows, or it would spill into its
/// neighbour. Whoever mixes colours in another order can miss that by a little.
fn settle(pixel: &mut u32) {
    let [red, green, blue, alpha] = pixel.to_le_bytes();
    *pixel = u32::from_le_bytes([red.min(alpha), green.min(alpha), blue.min(alpha), alpha]);
}

/// So much of a pixel, out of 255: all four bytes multiplied, two at a time.
pub fn part_of_pixel(pixel: u32, part: u8) -> u32 {
    const TWO: u32 = 0x00FF_00FF;
    let multiply = |two: u32| {
        let product = two * u32::from(part) + 0x0080_0080;
        ((product + ((product >> 8) & TWO)) >> 8) & TWO
    };
    multiply(pixel & TWO) | multiply((pixel >> 8) & TWO) << 8
}

/// A pixel out of red, green, blue and how much of it is covered, each from 0 to 1.
pub fn pixel([red, green, blue, alpha]: [f32; 4]) -> u32 {
    let alpha = alpha.clamp(0.0, 1.0);
    let [red, green, blue] = [red, green, blue].map(|part| (part.clamp(0.0, 1.0) * alpha * 255.0 + 0.5) as u8);
    u32::from_le_bytes([red, green, blue, (alpha * 255.0 + 0.5) as u8])
}

fn of_skia(mode: BlendMode) -> skia::BlendMode {
    match mode {
        BlendMode::Normal => skia::BlendMode::SourceOver,
        BlendMode::Multiply => skia::BlendMode::Multiply,
        BlendMode::Screen => skia::BlendMode::Screen,
        BlendMode::Overlay => skia::BlendMode::Overlay,
        BlendMode::Darken => skia::BlendMode::Darken,
        BlendMode::Lighten => skia::BlendMode::Lighten,
        BlendMode::ColorDodge => skia::BlendMode::ColorDodge,
        BlendMode::ColorBurn => skia::BlendMode::ColorBurn,
        BlendMode::HardLight => skia::BlendMode::HardLight,
        BlendMode::SoftLight => skia::BlendMode::SoftLight,
        BlendMode::Difference => skia::BlendMode::Difference,
        BlendMode::Exclusion => skia::BlendMode::Exclusion,
        BlendMode::Hue => skia::BlendMode::Hue,
        BlendMode::Saturation => skia::BlendMode::Saturation,
        BlendMode::Color => skia::BlendMode::Color,
        BlendMode::Luminosity => skia::BlendMode::Luminosity,
    }
}
