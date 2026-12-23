use super::ToRgb;

#[derive(Debug, Clone)]
pub(crate) struct DeviceCmyk;

// DuffOS has no library for profiles of colors, so this is the simple formula: what each
// ink and the black leave of the white. Real inks are duller than that.
impl ToRgb for DeviceCmyk {
    fn convert(&self, input: &[u8], output: &mut [u8]) -> Option<()> {
        for (input, output) in input
            .as_chunks::<4>()
            .0
            .iter()
            .zip(output.as_chunks_mut::<3>().0)
        {
            let [c, m, y, k] = input.map(|ink| 255 - u32::from(ink));
            *output = [c, m, y].map(|left| ((left * k + 127) / 255) as u8);
        }

        Some(())
    }
}
