use super::device_cmyk::DeviceCmyk;
use super::lab::lab_to_rgb;
use super::{ToLuma, ToRgb};

// DuffOS has no library for profiles of colors. How many components a profile is for says
// which of the simple color spaces stands in for it, as the standard allows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ICCProfile {
    Gray,
    Rgb,
    Lab,
    Cmyk,
}

impl ICCProfile {
    pub(super) fn new(profile: &[u8], number_components: usize) -> Option<Self> {
        // Where a profile says what it is for.
        let is_lab = profile.get(16..20) == Some(b"Lab ");

        match number_components {
            1 => Some(Self::Gray),
            3 if is_lab => Some(Self::Lab),
            3 => Some(Self::Rgb),
            4 => Some(Self::Cmyk),
            _ => None,
        }
    }

    pub(super) fn number_components(&self) -> usize {
        match self {
            Self::Gray => 1,
            Self::Rgb | Self::Lab => 3,
            Self::Cmyk => 4,
        }
    }

    pub(super) fn is_srgb(&self) -> bool {
        *self == Self::Rgb
    }

    pub(super) fn is_lab(&self) -> bool {
        *self == Self::Lab
    }
}

impl ToRgb for ICCProfile {
    fn convert(&self, input: &[u8], output: &mut [u8]) -> Option<()> {
        match self {
            Self::Gray => {
                for (input, output) in input.iter().zip(output.as_chunks_mut::<3>().0) {
                    *output = [*input; 3];
                }
            }
            Self::Rgb => output.get_mut(..input.len())?.copy_from_slice(input),
            Self::Lab => {
                for (input, output) in input
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(output.as_chunks_mut::<3>().0)
                {
                    *output = lab_to_rgb(*input);
                }
            }
            Self::Cmyk => DeviceCmyk.convert(input, output)?,
        }

        Some(())
    }
}

impl ToLuma for ICCProfile {
    fn to_luma(&self, _: &mut [u8]) -> Option<()> {
        (*self == Self::Gray).then_some(())
    }
}
