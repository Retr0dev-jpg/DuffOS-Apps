// A test has the standard library, whose numbers can do this by themselves.
#[cfg(not(test))]
use std::float::Float;
use super::ToRgb;
use hayro_syntax::object::Dict;
use hayro_syntax::object::dict::keys::RANGE;

// The white point is taken for that of the screen. That is what adapting the colors to it
// comes to, up to the last few steps of 255.
#[derive(Debug, Clone)]
pub(crate) struct Lab {
    pub(super) range: [f32; 4],
}

impl Lab {
    pub(super) fn new(dict: &Dict<'_>) -> Option<Self> {
        let range = dict
            .get::<[f32; 4]>(RANGE)
            .unwrap_or([-100.0, 100.0, -100.0, 100.0]);

        Some(Self { range })
    }
}

impl ToRgb for Lab {
    fn convert(&self, input: &[u8], output: &mut [u8]) -> Option<()> {
        for (input, output) in input
            .as_chunks::<3>()
            .0
            .iter()
            .zip(output.as_chunks_mut::<3>().0)
        {
            *output = lab_to_rgb(*input);
        }

        Some(())
    }

    fn convert_in_place(&self, input: &mut [u8]) -> Option<()> {
        for pixel in input.as_chunks_mut::<3>().0 {
            *pixel = lab_to_rgb(*pixel);
        }

        Some(())
    }
}

// The bytes stand for 0 to 100 and twice for -128 to 127, as `ColorSpace::component_ranges`
// says it.
pub(super) fn lab_to_rgb([l, a, b]: [u8; 3]) -> [u8; 3] {
    const WHITE: [f32; 3] = [0.95047, 1.0, 1.08883];

    let y = (f32::from(l) / 2.55 + 16.0) / 116.0;
    let x = y + (f32::from(a) - 128.0) / 500.0;
    let z = y - (f32::from(b) - 128.0) / 200.0;
    let [x, y, z] = [x, y, z].map(|t| {
        if t > 6.0 / 29.0 {
            t * t * t
        } else {
            (t - 4.0 / 29.0) * 108.0 / 841.0
        }
    });
    let (x, y, z) = (x * WHITE[0], y * WHITE[1], z * WHITE[2]);

    [
        3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
        -0.969_266 * x + 1.8760108 * y + 0.0415560 * z,
        0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
    ]
    .map(|light| {
        let light = light.clamp(0.0, 1.0);
        let shown = if light <= 0.0031308 {
            12.92 * light
        } else {
            1.055 * light.powf(1.0 / 2.4) - 0.055
        };

        (shown * 255.0 + 0.5) as u8
    })
}
