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
    BITS_PER_COMPONENT, BPC, COLUMNS, D, DECODE, DECODE_PARMS, DP, H, HEIGHT, IM, IMAGE_MASK, MASK, SMASK, W, WIDTH,
};
use hayro_interpret::hayro_syntax::object::{Array, Dict, Object, Stream};
use hayro_interpret::{Image, ImageData, LumaData};
use pdf_lite::float::Float;

use crate::PageError;
use crate::layer::part_of_pixel;
use crate::memory::{Block, Space};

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

/// Asks for the memory a picture will need when it is unpacked for a size of so many pixels.
/// The crates that do it ask in a way that ends the program, and they believe what is
/// written in the file: some hundred bytes can say that they are a picture of a million
/// pixels each way.
pub fn room_for(image: &Image<'_, '_>, wanted: (u32, u32), space: &Space) -> Result<(), PageError> {
    // A mask has no colours but one, which stays as it is.
    let nothing = |_| 0;
    let (stream, picture) = match image {
        Image::Stencil(stencil) => (stencil.stream(), Need::of(stencil.stream(), Some(1), nothing, wanted)),
        Image::Raster(raster) => {
            let for_colours = |pixels| raster.conversion_size(pixels);
            (raster.stream(), Need::of(raster.stream(), raster.num_components(), for_colours, wanted))
        }
    };
    let mask = [SMASK, MASK].iter().find_map(|key| stream.dict().get::<Stream<'_>>(key));
    // The mask is unpacked when the picture is there already.
    let mask = mask.map_or(0, |mask| picture.in_the_end.saturating_add(Need::of(&mask, Some(1), nothing, wanted).at_most));
    space.room(picture.at_most.max(mask))
}

/// How many bytes a picture needs, while it is unpacked and when it has been.
struct Need {
    at_most: u64,
    in_the_end: u64,
}

impl Need {
    /// `count` is how many values a pixel has, if the document says it, and `for_colours`
    /// how many bytes it takes to make colours of the screen out of so many pixels.
    fn of(stream: &Stream<'_>, count: Option<u8>, for_colours: impl Fn(u64) -> u64, wanted: (u32, u32)) -> Self {
        let dict = stream.dict();
        let number = |short: &[u8], long: &[u8]| dict.get::<u32>(short).or_else(|| dict.get::<u32>(long));
        let side = |short: &[u8], long: &[u8]| u64::from(number(short, long).unwrap_or(0));
        let (width, height) = (side(W, WIDTH), side(H, HEIGHT));
        let mut pixels = width.saturating_mul(height);
        let filters = stream.filters();
        // Where the document does not say it the picture does, or it is grey.
        let count = count.unwrap_or(1);
        // Some kinds say in themselves what they are. That can only be seen of one that is not
        // packed once more.
        let data = stream.raw_data();
        let own = (filters.len() == 1).then_some(&*data);

        // What is there while it is unpacked, what is left of that, and whether it has a byte
        // for each value then.
        let (unpacking, unpacked, in_bytes) = match filters.last() {
            Some(Filter::DctDecode) => {
                // Without its own word for it, the most it can be.
                let own = own.and_then(jpeg).unwrap_or(Jpeg { count: 4, times: 3, pixels });
                pixels = pixels.max(own.pixels);
                let values = pixels.saturating_mul(own.count.max(count.into()));
                (values.saturating_mul(own.times), values, true)
            }
            Some(Filter::JpxDecode) => {
                let values = own.and_then(|data| jpeg_2000_values(data, wanted)).unwrap_or(pixels.saturating_mul(4));
                pixels = values;
                (values.saturating_mul(8), values, true)
            }
            Some(Filter::Jbig2Decode) => {
                let (page, all) = own.and_then(jbig2_pixels).unwrap_or((pixels, pixels));
                pixels = page;
                (page.saturating_add(all / 8), page, true)
            }
            Some(Filter::CcittFaxDecode) => {
                // A fax says once more how wide it is.
                pixels = pixels.max(columns(dict).saturating_mul(height));
                (pixels, pixels, true)
            }
            _ => {
                let is_stencil = dict.get::<bool>(IM).or_else(|| dict.get::<bool>(IMAGE_MASK)).unwrap_or(false);
                let bits = number(BPC, BITS_PER_COMPONENT).map_or(if is_stencil { 1 } else { 8 }, u64::from);
                let row = width.saturating_mul(count.into()).saturating_mul(bits).div_ceil(8);
                let bytes = row.saturating_add(1).saturating_mul(height);
                // What is unpacked is copied into twice the memory whenever it is full.
                let times = u64::from(!filters.is_empty());
                (bytes.saturating_mul(1 + 2 * times), bytes.saturating_mul(1 + times), bits == 8)
            }
        };

        // Then each value gets a byte, a mask is made out of the colours that shine through, and
        // the colours become those of the screen. What is locked was copied to unlock it.
        let values = pixels.saturating_mul(count.into());
        let is_the_same = in_bytes && dict.get::<Array<'_>>(D).or_else(|| dict.get::<Array<'_>>(DECODE)).is_none();
        let has_key = dict.get::<Array<'_>>(MASK).is_some();
        let steps = [
            (!is_the_same).then_some(values),
            has_key.then_some(values.saturating_mul(2).saturating_add(pixels)),
            Some(for_colours(pixels)),
        ];
        let packed = data.len() as u64;
        let in_the_end = steps.into_iter().flatten().fold(unpacked, u64::saturating_add).saturating_add(packed);
        Self { at_most: unpacking.saturating_add(packed).max(in_the_end), in_the_end }
    }
}

/// How many pixels a row of a fax has, as it says itself.
fn columns(dict: &Dict<'_>) -> u64 {
    const UNLESS_SAID: usize = 1728;
    let columns = |parameters: &Dict<'_>| parameters.get::<usize>(COLUMNS).unwrap_or(UNLESS_SAID) as u64;
    match dict.get::<Object<'_>>(DP).or_else(|| dict.get::<Object<'_>>(DECODE_PARMS)) {
        Some(Object::Dict(parameters)) => columns(&parameters),
        Some(Object::Array(all)) => {
            all.iter::<Dict<'_>>().map(|parameters| columns(&parameters)).max().unwrap_or(UNLESS_SAID as u64)
        }
        _ => UNLESS_SAID as u64,
    }
}

fn number(bytes: &[u8], at: usize) -> Option<u64> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])))
}

fn short(bytes: &[u8], at: usize) -> Option<u64> {
    let bytes = bytes.get(at..at.checked_add(2)?)?;
    Some(u64::from(u16::from_be_bytes([bytes[0], bytes[1]])))
}

/// What a JPEG says of itself.
#[derive(Debug, PartialEq)]
struct Jpeg {
    /// How many values a pixel has.
    count: u64,
    /// How many bytes each of them takes while it is unpacked. That is one if the picture
    /// comes from the top to the bottom. If it comes again and again, better each time,
    /// it is kept as it was packed until it is there.
    times: u64,
    /// How many pixels it may have, even if the document says less.
    pixels: u64,
}

/// Goes through a JPEG as `zune-jpeg` does.
fn jpeg(data: &[u8]) -> Option<Jpeg> {
    const NO_HEIGHT: [u8; 4] = [0xFF, 0xDC, 0, 4];
    let mut at = 2;
    let (mut frame, mut is_plain) = (None, true);
    loop {
        // Between two pieces there may be anything, and before their kind zeros or more
        // of the same.
        at += data.get(at..)?.iter().position(|byte| *byte == 0xFF)? + 1;
        while matches!(*data.get(at)?, 0x00 | 0xFF) {
            is_plain &= data[at] != 0x00;
            at += 1;
        }
        let (kind, inside) = (data[at], at + 3);
        is_plain &= !matches!(kind, 0x01 | 0xD8 | 0xD9);
        match kind {
            0xC0..=0xCF if ![0xC4, 0xC8, 0xCC].contains(&kind) => {
                let (height, width) = (short(data, inside + 1)?, short(data, inside + 3)?);
                // A JPEG that is larger than the document says is cut to that by
                // `hayro-syntax`. It does not find the size if it is hidden, nor a height
                // that is only told at the end.
                let pixels = if height == 0 {
                    let told = data.windows(6).filter(|bytes| bytes.starts_with(&NO_HEIGHT));
                    width * told.filter_map(|bytes| short(bytes, 4)).max().unwrap_or(0)
                } else if is_plain {
                    0
                } else {
                    width * height
                };
                frame = Some((u64::from(*data.get(inside + 5)?), kind == 0xC0 || kind == 0xC1, pixels));
            }
            // Here the colours begin: all of them together, or one after the other.
            0xDA => {
                let (count, is_whole, pixels) = frame?;
                let is_together = u64::from(*data.get(inside)?) == count;
                return Some(Jpeg { count, times: if is_whole && is_together { 1 } else { 3 }, pixels });
            }
            _ => {}
        }
        at = (at + 1).checked_add(short(data, at + 1)? as usize)?;
    }
}

/// How many values a JPEG 2000 has when it is unpacked for a size of so many pixels.
fn jpeg_2000_values(data: &[u8], wanted: (u32, u32)) -> Option<u64> {
    const START: [u8; 4] = [0xFF, 0x4F, 0xFF, 0x51];
    // Before it there may be something that only looks like it.
    let starts = data.windows(4).enumerate().filter(|(_, bytes)| *bytes == START);
    starts.filter_map(|(at, _)| jpeg_2000_values_from(data, at, wanted)).max()
}

/// The same of the one that begins there: its pixels, times the number of its colours. If
/// only a smaller size is wanted, not all of it is unpacked.
fn jpeg_2000_values_from(data: &[u8], at: usize, wanted: (u32, u32)) -> Option<u64> {
    // A tile is numbered with two bytes, and is written down for each colour.
    const MOST_TILES: u64 = 0xFFFF;
    const FOR_TILE: u64 = 64;
    // The size always comes first: a length and a profile of two bytes each, then right,
    // bottom, left, top, the same of the first tile but its size before its place, and the
    // number of the colours.
    let start = at + 2;
    let side = |at: usize, less_at: usize| {
        Some(number(data, start + at)?.saturating_sub(number(data, start + less_at)?))
    };
    let (width, height, colours) = (side(6, 14)?, side(10, 18)?, short(data, start + 38)?);
    let tiles = |all: u64, one_at: usize| Some(all.div_ceil(number(data, start + one_at)?.max(1)));
    let tiles = tiles(side(6, 30)?, 22)?.saturating_mul(tiles(side(10, 34)?, 26)?);
    if tiles > MOST_TILES {
        return Some(u64::MAX);
    }

    // Behind it is said how often each of the colours was halved. As many halves can be
    // left out as all of them have.
    let (mut at, mut halves) = (start, None);
    while let Some(kind) = short(data, at).filter(|kind| *kind != 0xFF90) {
        // These say nothing, not even how long they are.
        if matches!(kind, 0xFF30..=0xFF3F) {
            at += 2;
            continue;
        }
        let of_one = if colours < 257 { 6 } else { 7 };
        let told = match kind {
            0xFF52 => data.get(at + 9),
            0xFF53 => data.get(at + of_one),
            _ => None,
        };
        if let Some(told) = told {
            halves = Some(halves.unwrap_or(u32::MAX).min(u32::from(*told)));
        }
        let Some(length) = short(data, at + 2) else { break };
        at += 2 + length as usize;
    }
    // Numbers of colours in a table cannot be halved: then it is all of it.
    let has_table = data.windows(4).any(|bytes| bytes == b"pclr");
    let fits = |side: u64, wanted: u32| (side / u64::from(wanted.max(1))).checked_ilog2().unwrap_or(0);
    let fits = if has_table { 0 } else { fits(width, wanted.0).min(fits(height, wanted.1)) };
    let halves = halves.unwrap_or(0).min(fits);
    let half = |side: u64| side.div_ceil(1 << halves);
    Some(half(width).saturating_mul(half(height)).saturating_add(tiles * FOR_TILE).saturating_mul(colours))
}

/// How many pixels the page of a JBIG2 has, and how many it has together with everything
/// that is laid on it.
fn jbig2_pixels(data: &[u8]) -> Option<(u64, u64)> {
    const OPEN: u64 = 0xFFFF_FFFF;
    let (mut at, mut page, mut others, mut stripes) = (0, None, 0_u64, 0_u64);
    // It ends where nothing more can be read. What has been found until then counts.
    while let Some((kind, inside)) = jbig2_segment(data, at) {
        at = inside.end;
        // The page, and all kinds of pictures on it, begin with their size.
        let size = number(data, inside.start).zip(number(data, inside.start + 4));
        match (kind, size) {
            (4..=7 | 20..=23 | 36..=43, Some((across, down))) => {
                others = others.saturating_add(across.saturating_mul(down));
            }
            // If there is more than one, any of them can be the one that counts.
            (48, Some((across, down))) => {
                let (widest, highest, is_open) = page.unwrap_or((0, 0, false));
                let height = if down == OPEN { 0 } else { down };
                page = Some((across.max(widest), height.max(highest), is_open || down == OPEN));
            }
            // A page that leaves open how high it is ends with its last stripe.
            (50, _) => stripes = stripes.max(number(data, inside.start).unwrap_or(0).saturating_add(1)),
            _ => {}
        }
    }
    page.map(|(width, height, is_open)| {
        let pixels = width.saturating_mul(if is_open { height.max(stripes) } else { height });
        (pixels, others.saturating_add(pixels))
    })
}

/// The kind of the segment that begins there, and where its data are.
fn jbig2_segment(data: &[u8], at: usize) -> Option<(u8, Range<usize>)> {
    // Its number, its kind, the segments it refers to and the page it is on, and how long
    // it is.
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
    let length_at = (at + 5).checked_add(usize::try_from(after + count * reference + page).ok()?)?;
    let start = length_at.checked_add(4)?;
    let length = match number(data, length_at)? {
        // Then two bytes say where it ends, and the number of its rows comes after them.
        // Behind the size and the flags are places in the picture, which can look the same.
        0xFFFF_FFFF => {
            let flags = *data.get(start.checked_add(17)?)?;
            let (places, end) = match flags & 0x17 {
                flags if flags & 1 != 0 => (0, [0x00, 0x00]),
                0x00 => (8, [0xFF, 0xAC]),
                0x10 => (24, [0xFF, 0xAC]),
                _ => (2, [0xFF, 0xAC]),
            };
            let searched = data.get(start + 18 + places..)?;
            18 + places + searched.windows(2).position(|bytes| bytes == end)? + 6
        }
        length => usize::try_from(length).ok()?,
    };
    Some((flags & 0x3F, start..start.checked_add(length)?))
}
