//! The ways to blend that do not look at each colour for itself: they take the
//! brightness from one of two colours, and what kind of colour it is from the other.
//!
//! `tiny-skia` 0.12 has them as well, but where a colour comes out darker than black
//! it cuts that off instead of making the whole colour greyer, as the standard says:
//! dark places came out too bright, and in the wrong colour.

use hayro_interpret::BlendMode;

/// Red, green and blue, from 0 to 1. In between they may be beyond that.
type Colour = [f32; 3];

/// Makes a colour out of the one that is laid on top and the one below it.
pub type Blend = fn(Colour, Colour) -> Colour;

/// If it is one of these ways: how it is done.
pub fn of(mode: BlendMode) -> Option<Blend> {
    Some(match mode {
        BlendMode::Hue => |over, under| bright_as(strong_as(over, under), under),
        BlendMode::Saturation => |over, under| bright_as(strong_as(under, over), under),
        BlendMode::Color => bright_as,
        BlendMode::Luminosity => |over, under| bright_as(under, over),
        _ => return None,
    })
}

/// Lays a pixel over another. Both are multiplied with how much they cover, as they
/// are everywhere here. What covers only a part is blended as far as both are there.
pub fn lay(over: u32, under: &mut u32, blend: Blend) {
    let parts = |pixel: u32| {
        let [red, green, blue, cover] = pixel.to_le_bytes().map(|part| f32::from(part) / 255.0);
        ([red, green, blue], cover)
    };
    let ((over, over_cover), (below, below_cover)) = (parts(over), parts(*under));
    if over_cover == 0.0 {
        return;
    }
    let both = over_cover * below_cover;
    let blended = if both > 0.0 {
        blend(over.map(|part| part / over_cover), below.map(|part| part / below_cover))
    } else {
        over
    };
    let mut pixel = [0; 4];
    for (index, blended) in blended.into_iter().enumerate() {
        let part = over[index] * (1.0 - below_cover) + below[index] * (1.0 - over_cover) + blended * both;
        pixel[index] = (part * 255.0 + 0.5) as u8;
    }
    pixel[3] = ((over_cover + below_cover - both) * 255.0 + 0.5) as u8;
    *under = u32::from_le_bytes(pixel);
}

fn brightness([red, green, blue]: Colour) -> f32 {
    0.3 * red + 0.59 * green + 0.11 * blue
}

fn least_and_most([red, green, blue]: Colour) -> (f32, f32) {
    (red.min(green).min(blue), red.max(green).max(blue))
}

/// The colour with the brightness of another one. If a part of it is then beyond
/// black or white, all of it goes towards the grey of that brightness until it is not.
fn bright_as(colour: Colour, other: Colour) -> Colour {
    let bright = brightness(other);
    let more = bright - brightness(colour);
    let colour = colour.map(|part| part + more);
    let (least, most) = least_and_most(colour);
    let mut keep = 1.0_f32;
    if least < 0.0 {
        keep = keep.min(bright / (bright - least));
    }
    if most > 1.0 {
        keep = keep.min((1.0 - bright) / (most - bright));
    }
    colour.map(|part| (bright + (part - bright) * keep).clamp(0.0, 1.0))
}

/// The colour with its parts as far from one another as those of another one.
fn strong_as(colour: Colour, other: Colour) -> Colour {
    let (least, most) = least_and_most(colour);
    let (other_least, other_most) = least_and_most(other);
    if most <= least {
        return [0.0; 3];
    }
    colour.map(|part| (part - least) * (other_most - other_least) / (most - least))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Colour = [0.1, 0.1, 0.1];
    const ORANGE: Colour = [1.0, 0.6, 0.0];

    fn same(one: Colour, other: Colour) -> bool {
        one.iter().zip(other).all(|(one, other)| (one - other).abs() < 0.001)
    }

    #[test]
    fn a_dark_colour_is_the_same_colour() {
        // Orange as dark as that is what it was, in smaller parts.
        let part = 0.1 / brightness(ORANGE);
        let blend = of(BlendMode::Luminosity).unwrap();
        assert!(same(blend(DARK, ORANGE), ORANGE.map(|colour| colour * part)));
        assert!(same(of(BlendMode::Color).unwrap()(ORANGE, DARK), ORANGE.map(|colour| colour * part)));
        assert!(of(BlendMode::Multiply).is_none());
    }

    #[test]
    fn grey_has_no_hue_and_no_strength() {
        let grey = [brightness(ORANGE); 3];
        for mode in [BlendMode::Hue, BlendMode::Saturation, BlendMode::Color] {
            assert!(same(of(mode).unwrap()(DARK, ORANGE), grey));
        }
        // And with its own hue and strength a colour stays as it is.
        for mode in [BlendMode::Hue, BlendMode::Saturation, BlendMode::Color, BlendMode::Luminosity] {
            assert!(same(of(mode).unwrap()(ORANGE, ORANGE), ORANGE));
        }
    }

    #[test]
    fn what_covers_a_part_is_blended_in_part() {
        let blend = of(BlendMode::Luminosity).unwrap();
        // Over nothing it is as it came, and nothing over it changes nothing.
        let half = u32::from_le_bytes([0x40, 0x20, 0x00, 0x80]);
        let mut under = 0;
        lay(half, &mut under, blend);
        assert_eq!(under, half);
        lay(0, &mut under, blend);
        assert_eq!(under, half);
        // White over black is white as far as it goes.
        let mut under = u32::from_le_bytes([0, 0, 0, 0xFF]);
        lay(u32::from_le_bytes([0x80; 4]), &mut under, blend);
        assert_eq!(under.to_le_bytes(), [0x80, 0x80, 0x80, 0xFF]);
    }
}
