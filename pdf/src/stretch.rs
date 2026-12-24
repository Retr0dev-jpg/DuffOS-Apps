//! A drawn page in another size: until it is there in the size that is wanted, or for
//! good if there is no memory for that.

use alloc::vec::Vec;

/// How many parts there are between two pixels.
const PARTS: i64 = 256;

/// Between which two pixels something is, and how near to the second one.
type Between = (usize, usize, u32);

/// A part of what a picture would be with another size.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part {
    /// The size that the whole would have.
    pub whole: (i32, i32),
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// Writes this part to `part`, row after row. `pixels` are those of the picture as it is,
/// in rows of `width`, of four bytes each.
pub fn stretch(pixels: &[u32], width: usize, wanted: Part, part: &mut Vec<u32>) {
    part.clear();
    let height = pixels.len().checked_div(width).unwrap_or(0);
    if width == 0 || height == 0 || wanted.whole.0 <= 0 || wanted.whole.1 <= 0 {
        return;
    }
    let columns: Vec<Between> = (0..wanted.width).map(|x| between(wanted.left + x, wanted.whole.0, width)).collect();
    part.reserve(columns.len() * wanted.height.max(0) as usize);
    for y in 0..wanted.height {
        let (above, below, down) = between(wanted.top + y, wanted.whole.1, height);
        let (above, below) = (&pixels[above * width..][..width], &pixels[below * width..][..width]);
        part.extend(columns.iter().map(|&(left, right, across)| {
            let upper = mixed(above[left], above[right], across);
            let lower = mixed(below[left], below[right], across);
            mixed(upper, lower, down)
        }));
    }
}

/// Where the middle of a pixel of the new size is in the old one.
fn between(at: i32, new: i32, old: usize) -> Between {
    let (new, old) = (i64::from(new), old as i64);
    let place = ((2 * i64::from(at) + 1) * old * PARTS / (2 * new) - PARTS / 2).clamp(0, (old - 1) * PARTS);
    let first = place / PARTS;
    (first as usize, (first + 1).min(old - 1) as usize, (place % PARTS) as u32)
}

/// Two pixels mixed, byte for byte, with `part` of 256 of the second one.
fn mixed(one: u32, other: u32, part: u32) -> u32 {
    if one == other || part == 0 {
        return one;
    }
    // Two bytes at a time, each with room above it.
    const EVERY_OTHER: u32 = 0x00FF_00FF;
    let mix = |one: u32, other: u32| (one & EVERY_OTHER) * (256 - part) + (other & EVERY_OTHER) * part;
    (mix(one, other) >> 8 & EVERY_OTHER) | (mix(one >> 8, other >> 8) & !EVERY_OTHER)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(pixels: &[u32], width: usize, size: (i32, i32)) -> Vec<u32> {
        let mut part = Vec::new();
        stretch(pixels, width, Part { whole: size, left: 0, top: 0, width: size.0, height: size.1 }, &mut part);
        part
    }

    #[test]
    fn the_same_size_is_the_same_picture() {
        let picture: Vec<u32> = (0..12).map(|number| number * 0x0101_0305).collect();
        assert_eq!(whole(&picture, 4, (4, 3)), picture);
    }

    #[test]
    fn what_is_between_two_pixels_is_mixed() {
        assert_eq!(whole(&[0xFF00_0000, 0xFFFF_FFFF], 2, (4, 1)), [0xFF00_0000, 0xFF3F_3F3F, 0xFFBF_BFBF, 0xFFFF_FFFF]);
        assert_eq!(whole(&[0xFF10_2030, 0xFF10_2030], 1, (3, 5)), [0xFF10_2030; 15]);
    }

    #[test]
    fn a_part_is_what_the_whole_has_there() {
        let picture: Vec<u32> = (0..48u32).map(|number| number.wrapping_mul(0x9E37_79B9)).collect();
        let size = (19, 14);
        let all = whole(&picture, 8, size);
        let mut part = Vec::new();
        stretch(&picture, 8, Part { whole: size, left: 5, top: 3, width: 7, height: 6 }, &mut part);
        let wanted: Vec<u32> = (3..9).flat_map(|y| all[y * 19 + 5..][..7].to_vec()).collect();
        assert_eq!(part, wanted);
    }

    #[test]
    fn nothing_and_a_page_as_large_as_it_gets() {
        assert_eq!(whole(&[], 0, (4, 4)), []);
        assert_eq!(whole(&[7], 1, (0, 4)), []);
        let mut part = Vec::new();
        let end = Part { whole: (i32::MAX, i32::MAX), left: i32::MAX - 1, top: i32::MAX - 1, width: 1, height: 1 };
        stretch(&[1, 2, 3, 4], 2, end, &mut part);
        assert_eq!(part, [4]);
    }
}
