//! Pictures in the size they have on the page.
//!
//! A photograph has many more pixels than there are for it on the screen, and a
//! scanned page four times as many or more. Each pixel of the page shows the mean of
//! all those that fall on it; where one is picked out, thin lines are lost and
//! letters fall to pieces.

use alloc::vec::Vec;
use core::ops::Range;

use hayro_interpret::hayro_syntax::Filter;
use hayro_interpret::hayro_syntax::object::dict::keys::{
    COLUMNS, DECODE_PARMS, DP, H, HEIGHT, MASK, SMASK, W, WIDTH,
};
use hayro_interpret::hayro_syntax::object::{Dict, Object, Stream};
use hayro_interpret::{ImageData, LumaData};
use pdf_lite::float::Float;

use crate::PageError;
use crate::layer::part_of_pixel;
use crate::memory::{Block, Space, room};

/// How a row of pixels of the page is made of one of the picture.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The mean of what falls on each. If the picture is enlarged, its pixels are
    /// seen. A pixel of the page that lies partly outside of the picture belongs to it
    /// as a whole: between the strips many pictures are cut into there would be
    /// lines otherwise.
    Mean,
    /// The same, but at the edge only as much is covered as is.
    Exact,
    /// Enlarged so that the colours run into each other.
    Smooth,
}

/// All of it: the parts of the pixels of the picture add up to this.
const ALL: f64 = 32768.0;

/// For each pixel of a row, or of a column, of the page: which pixels of the
/// picture are seen in it, and how much of each.
pub struct Axis {
    /// The first of them, and where its part is in the list.
    pixels: Vec<(u32, u32)>,
    parts: Vec<u32>,
}

impl Axis {
    /// The page has the pixels of `range`. The picture has `length` pixels: a pixel
    /// `x` of the page goes from `start + x * step` to the same place for `x + 1`.
    pub fn new(range: Range<i32>, start: f64, step: f64, length: u32, kind: Kind) -> Self {
        let mut axis = Self { pixels: Vec::new(), parts: Vec::new() };
        let end = f64::from(length);
        for x in range {
            let sides = [start + f64::from(x) * step, start + f64::from(x + 1) * step];
            let (from, to) = (sides[0].min(sides[1]), sides[0].max(sides[1]));
            let mut add = |first: u32, parts: &[f64]| {
                axis.pixels.push((first, axis.parts.len() as u32));
                // Rounded so that all of them together are what they should be.
                let (mut sum, mut given) = (0.0, 0);
                for part in parts {
                    sum += part * ALL;
                    let next = (sum + 0.5) as u32;
                    axis.parts.push(next - given);
                    given = next;
                }
            };
            if kind == Kind::Smooth {
                let place = ((from + to) / 2.0 - 0.5).clamp(0.0, end - 1.0);
                let first = Float::floor(place).min(end - 2.0).max(0.0);
                let second = (place - first).min(end - 1.0);
                add(first as u32, &[1.0 - second, second][..length.min(2) as usize]);
                continue;
            }
            let (inside_from, inside_to) = (from.clamp(0.0, end), to.clamp(0.0, end));
            if inside_to - inside_from <= (to - from) / 1e6 {
                // Beside the picture, or the page has no width there.
                let nearest = Float::floor(inside_from).min(end - 1.0) as u32;
                add(nearest, &[if kind == Kind::Exact { 0.0 } else { 1.0 }]);
                continue;
            }
            let all = if kind == Kind::Exact { to - from } else { inside_to - inside_from };
            let first = Float::floor(inside_from) as u32;
            let parts: Vec<f64> = (first..Float::ceil(inside_to) as u32)
                .map(|pixel| {
                    let pixel = f64::from(pixel);
                    (inside_to.min(pixel + 1.0) - inside_from.max(pixel)).max(0.0) / all
                })
                .collect();
            add(first, &parts);
        }
        axis
    }

    fn len(&self) -> usize {
        self.pixels.len()
    }

    /// The pixels of the picture a pixel of the page needs, with their parts.
    fn seen(&self, index: usize) -> (usize, &[u32]) {
        let (first, at) = self.pixels[index];
        let end = self.pixels.get(index + 1).map_or(self.parts.len(), |next| next.1 as usize);
        (first as usize, &self.parts[at as usize..end])
    }

    /// The first pixel of the picture that is needed, and the one behind the last.
    fn needed(&self) -> Range<usize> {
        let ranges = (0..self.len()).map(|index| {
            let (first, parts) = self.seen(index);
            first..first + parts.len()
        });
        ranges.reduce(|all, one| all.start.min(one.start)..all.end.max(one.end)).unwrap_or(0..0)
    }
}

/// The pixels of a picture, one row at a time: red, green, blue and how much is
/// covered, the colours multiplied with it.
pub trait Rows {
    /// The pixels from `first` on, as many as there is room for.
    fn row(&self, y: usize, first: usize, to: &mut [[u8; 4]]);
}

/// Colours without anything that shines through.
pub struct Opaque<'a>(pub &'a ImageData);

/// Colours, and how much each covers: as many of the one as of the other.
pub struct Together<'a>(pub &'a ImageData, pub &'a LumaData);

/// Only how much is covered.
pub struct Covering<'a>(pub &'a LumaData);

impl Rows for Opaque<'_> {
    fn row(&self, y: usize, first: usize, to: &mut [[u8; 4]]) {
        match self.0 {
            ImageData::Rgb(image) => {
                let row = &image.data[(y * image.width as usize + first) * 3..];
                for (to, pixel) in to.iter_mut().zip(row.as_chunks::<3>().0) {
                    *to = [pixel[0], pixel[1], pixel[2], 255];
                }
            }
            ImageData::Luma(image) => {
                let row = &image.data[y * image.width as usize + first..];
                to.iter_mut().zip(row).for_each(|(to, grey)| *to = [*grey, *grey, *grey, 255]);
            }
        }
    }
}

impl Rows for Together<'_> {
    fn row(&self, y: usize, first: usize, to: &mut [[u8; 4]]) {
        Opaque(self.0).row(y, first, to);
        let row = &self.1.data[y * self.1.width as usize + first..];
        for (to, cover) in to.iter_mut().zip(row) {
            *to = part_of_pixel(u32::from_le_bytes(*to), *cover).to_le_bytes();
        }
    }
}

impl Rows for Covering<'_> {
    fn row(&self, y: usize, first: usize, to: &mut [[u8; 4]]) {
        let row = &self.0.data[y * self.0.width as usize + first..];
        to.iter_mut().zip(row).for_each(|(to, cover)| *to = [0, 0, 0, *cover]);
    }
}

/// Works out the picture for the pixels of two axes, and gives each pixel to `put`
/// with its place, in rows of the picture.
pub fn scale(rows: &impl Rows, across: &Axis, down: &Axis, space: &Space, mut put: impl FnMut(usize, usize, u32)) -> Result<(), PageError> {
    let needed = across.needed();
    let mut source = space.block(needed.len(), [0_u8; 4])?;
    // A row of the picture in the width it has on the page, with 7 bits more than
    // a byte has. Two rows of the page need at most one of the picture in common, or
    // the same two.
    let mut kept: [(usize, Block<[u32; 4]>); 2] =
        [(usize::MAX, space.block(across.len(), [0; 4])?), (usize::MAX, space.block(across.len(), [0; 4])?)];
    let mut sums = space.block(across.len(), [0_u32; 4])?;
    for y in 0..down.len() {
        sums.fill([0; 4]);
        let (first, parts) = down.seen(y);
        for (row, part) in (first..).zip(parts) {
            let slot = row % 2;
            if kept[slot].0 != row {
                rows.row(row, needed.start, &mut source);
                for (x, to) in kept[slot].1.iter_mut().enumerate() {
                    let (first, parts) = across.seen(x);
                    let mut sum = [0_u32; 4];
                    for (pixel, part) in source[first - needed.start..].iter().zip(parts) {
                        for (sum, colour) in sum.iter_mut().zip(pixel) {
                            *sum += u32::from(*colour) * part;
                        }
                    }
                    *to = sum.map(|sum| (sum + 128) >> 8);
                }
                kept[slot].0 = row;
            }
            for (sum, pixel) in sums.iter_mut().zip(&*kept[slot].1) {
                for (sum, colour) in sum.iter_mut().zip(pixel) {
                    *sum += colour * part;
                }
            }
        }
        for (x, sum) in sums.iter().enumerate() {
            // 15 bits of the one axis and 7 of the other.
            put(x, y, u32::from_le_bytes(sum.map(|sum| ((sum + (1 << 21)) >> 22) as u8)));
        }
    }
    Ok(())
}

/// Asks for the memory a picture will need when it is unpacked. The crates that do
/// it ask in a way that ends the program, and they believe what is written in the
/// file: some hundred bytes can say that they are a picture of a million pixels
/// each way.
pub fn room_for(stream: &Stream<'_>) -> Result<(), PageError> {
    let mut bytes = memory(stream);
    for key in [SMASK, MASK] {
        if let Some(mask) = stream.dict().get::<Stream<'_>>(key) {
            bytes = bytes.saturating_add(memory(&mask));
        }
    }
    room(bytes)
}

/// How many bytes a picture may need while it is unpacked. The colours are in memory
/// twice for a moment, and a picture of ink has four of them.
fn memory(stream: &Stream<'_>) -> u64 {
    let dict = stream.dict();
    let side = |short: &[u8], long: &[u8]| dict.get::<u32>(short).or_else(|| dict.get::<u32>(long)).unwrap_or(0);
    let (width, height) = (u64::from(side(W, WIDTH)), u64::from(side(H, HEIGHT)));
    let mut pixels = width.saturating_mul(height);

    // A fax says once more how wide it is.
    let parameters = dict.get::<Object<'_>>(DP).or_else(|| dict.get::<Object<'_>>(DECODE_PARMS));
    let columns = |parameters: &Dict<'_>| parameters.get::<usize>(COLUMNS).unwrap_or(0) as u64;
    let columns = match parameters {
        Some(Object::Dict(parameters)) => columns(&parameters),
        Some(Object::Array(all)) => all.iter::<Dict<'_>>().map(|parameters| columns(&parameters)).max().unwrap_or(0),
        _ => 0,
    };
    pixels = pixels.max(columns.saturating_mul(height));

    // Two kinds have their size in themselves, and do not care about the other one.
    let own = match stream.filters()[..] {
        [Filter::JpxDecode] => jpeg_2000_values(&stream.raw_data()),
        [Filter::Jbig2Decode] => jbig2_pixels(&stream.raw_data()),
        _ => None,
    };
    pixels.max(own.unwrap_or(0)).saturating_mul(8)
}

fn number(bytes: &[u8], at: usize) -> Option<u64> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])))
}

/// How many values a JPEG 2000 has: its pixels, times the number of its colours.
fn jpeg_2000_values(data: &[u8]) -> Option<u64> {
    // The start of the picture and the size, which always comes first: a length and a
    // profile of two bytes each, then right, bottom, left, top, four more numbers for
    // the tiles, and the number of the colours.
    let at = data.windows(4).position(|marks| marks == [0xFF, 0x4F, 0xFF, 0x51])? + 8;
    let side = |number_at: usize, less_at: usize| {
        Some(number(data, at + number_at)?.saturating_sub(number(data, at + less_at)?))
    };
    let colours = data.get(at + 32..at + 34)?;
    let colours = u64::from(u16::from_be_bytes([colours[0], colours[1]]));
    Some(side(0, 8)?.saturating_mul(side(4, 12)?).saturating_mul(colours))
}

/// How many pixels the page of a JBIG2 has.
fn jbig2_pixels(data: &[u8]) -> Option<u64> {
    let mut at = 0_usize;
    loop {
        // A segment: its number, its kind, the segments it refers to and the page it is
        // on, and how long it is.
        let segment = number(data, at)?;
        let flags = *data.get(at + 4)?;
        let count = *data.get(at + 5)?;
        let (count, after) = if count >> 5 == 7 {
            let count = number(data, at + 5)? & 0x1FFF_FFFF;
            (count, 4 + (count + 1).div_ceil(8))
        } else {
            (u64::from(count >> 5), 1)
        };
        let reference = if segment <= 256 { 1 } else if segment <= 65536 { 2 } else { 4 };
        let page = if flags & 0x40 != 0 { 4 } else { 1 };
        let length_at = at.checked_add(5)?.checked_add(usize::try_from(after + count * reference + page).ok()?)?;
        let start = length_at.checked_add(4)?;
        if flags & 0x3F == 48 {
            return Some(number(data, start)?.saturating_mul(number(data, start.checked_add(4)?)?));
        }
        let length = number(data, length_at)?;
        // Only the last segment may leave open how long it is.
        if length == 0xFFFF_FFFF {
            return None;
        }
        at = start.checked_add(usize::try_from(length).ok()?)?;
    }
}
