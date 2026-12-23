//! What the crates taken over make of a page, step by step, without drawing it:
//! they have to go on doing what they did before they were changed.

mod common;

use std::sync::{Arc, Mutex};

use common::Paper;
use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::kurbo::{Affine, BezPath, Rect, Shape};
use hayro_interpret::pattern::Pattern;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageData, ImageDrawProps,
    InterpreterCache, InterpreterSettings, Paint, SoftMask, interpret_page,
};

/// Writes down what it is told to draw.
#[derive(Default)]
struct Steps(Vec<String>);

fn mode(mode: &DrawMode) -> String {
    match mode {
        DrawMode::Fill(rule) => format!("fill {rule:?}"),
        DrawMode::Stroke(line) => format!("stroke {} {:?}", line.line_width, line.dash_array),
        DrawMode::FillAndStroke(..) => "both".into(),
        DrawMode::Invisible => "unseen".into(),
    }
}

fn paint(paint: &Paint<'_>) -> String {
    match paint {
        Paint::Color(color) => format!("{:?}", color.to_rgba().to_rgba8()),
        Paint::Pattern(pattern) => match &**pattern {
            Pattern::Shading(shading) => {
                // Three pixels from left to right through the middle of the page.
                let mut colours = Vec::new();
                let row = Rect::new(0.0, 50.0, 99.0, 51.0);
                shading.encode().sample_texture(row, 1.0, |[r, g, b, a]| {
                    colours.push([r, g, b, a].map(|part| (part * 255.0).round() as u8));
                });
                format!("gradient {:?} {:?} {:?}", colours[1], colours[49], colours[97])
            }
            Pattern::Tiling(tiling) => {
                let mut inside = Steps::default();
                tiling.interpret(&mut inside, Affine::IDENTITY);
                format!("tiles {}x{} of [{}]", tiling.x_step, tiling.y_step, inside.0.join("; "))
            }
        },
    }
}

fn place(area: Rect) -> String {
    let [left, top, right, bottom] = [area.x0, area.y0, area.x1, area.y1].map(f64::round);
    format!("{left} {top} {right} {bottom}")
}

impl<'a> Device<'a> for Steps {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, how: &DrawMode) {
        let area = place((props.transform * path).bounding_box());
        let mask = if props.soft_mask.is_some() { ", masked" } else { "" };
        self.0.push(format!("{} {} at {area}{mask}", mode(how), paint(&props.paint)));
    }

    fn push_clip_path(&mut self, clip: &ClipPath) {
        self.0.push(format!("only in {}", place(clip.path.bounding_box())));
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        mask: Option<SoftMask<'a>>,
        blend_mode: BlendMode,
        isolated: bool,
        knockout: bool,
    ) {
        let mask = mask.map(|mask| {
            let mut inside = Steps::default();
            mask.interpret(&mut inside);
            format!("{:?} of [{}]", mask.mask_type(), inside.0.join("; "))
        });
        self.0.push(format!("group {opacity} {mask:?} {blend_mode:?} {isolated} {knockout}"));
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, how: &DrawMode) {
        let (mut text, mut area) = (String::new(), None::<Rect>);
        for glyph in run.glyphs() {
            text += &glyph.as_unicode().map_or("?".into(), |unicode| match unicode {
                hayro_interpret::hayro_cmap::BfString::Char(letter) => letter.to_string(),
                hayro_interpret::hayro_cmap::BfString::String(letters) => letters,
            });
            match &**glyph {
                Glyph::Outline(outline) => {
                    let outline = props.transform * glyph.transform() * outline.outline();
                    let this = outline.bounding_box();
                    area = Some(area.map_or(this, |area| area.union(this)));
                }
                Glyph::Type3(drawn) => {
                    drawn.interpret(self, props.transform, glyph.transform(), &props.paint);
                }
            }
        }
        let area = area.map_or("nowhere".into(), place);
        self.0.push(format!("{} {} {text:?} at {area}", mode(how), paint(&props.paint)));
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let area = Rect::new(0.0, 0.0, image.width().into(), image.height().into());
        let area = place(props.transform.transform_rect_bbox(area));
        match image {
            Image::Stencil(stencil) => stencil.with_stencil(
                |cover, colour| self.0.push(format!("stencil {:?} {} at {area}", cover.data, paint(colour))),
                None,
            ),
            Image::Raster(raster) => raster.with_rgba(
                |pixels, alpha| {
                    let data = match pixels {
                        ImageData::Rgb(pixels) => pixels.data,
                        ImageData::Luma(pixels) => pixels.data,
                    };
                    let alpha = alpha.map(|alpha| alpha.data);
                    self.0.push(format!("image {data:?} {alpha:?} at {area}"));
                },
                None,
            ),
        }
    }

    fn pop_clip(&mut self) {
        self.0.push("everywhere".into());
    }

    fn pop_transparency_group(&mut self) {
        self.0.push("group ends".into());
    }
}

/// The steps of the first page, which has 100 points each way, and the warnings.
fn steps_and_warnings(file: Vec<u8>) -> (Vec<String>, Vec<String>) {
    let pdf = Pdf::new(file).expect("it is a document");
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let sink = warnings.clone();
    let settings = InterpreterSettings {
        warning_sink: Arc::new(move |warning| sink.lock().unwrap().push(format!("{warning:?}"))),
        ..Default::default()
    };
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        Affine::IDENTITY,
        Rect::new(0.0, 0.0, 100.0, 100.0),
        &cache,
        pdf.xref(),
        settings,
    );
    let mut steps = Steps::default();
    interpret_page(&pdf.pages()[0], &mut context, &mut steps);
    let warnings = warnings.lock().unwrap().clone();
    (steps.0, warnings)
}

fn steps(paper: Paper, content: &str) -> Vec<String> {
    let (steps, warnings) = steps_and_warnings(paper.finish(content));
    assert_eq!(warnings, [""; 0]);
    steps
}

#[test]
fn colours_and_lines() {
    let paper = Paper::new(100.0, 100.0, "");
    // Red, a green out of inks, half black; a dashed line; a clip that is no rectangle.
    let content = "1 0 0 rg 10 10 20 20 re f  1 0 1 0 k 40 40 10 10 re f*  0 0 0 0.5 k 0 0 5 5 re f
        q 60 60 m 90 60 l 60 90 l h W n  0 0 1 RG 3 w [6 2] 0 d 60 60 m 90 90 l S Q
        0 g 0 0 1 1 re f";
    assert_eq!(
        steps(paper, content),
        [
            "fill NonZero [255, 0, 0, 255] at 10 10 30 30",
            "fill EvenOdd [0, 255, 0, 255] at 40 40 50 50",
            "fill NonZero [127, 127, 127, 255] at 0 0 5 5",
            "only in 60 60 90 90",
            "stroke 3 [6.0, 2.0] [0, 0, 255, 255] at 60 60 90 90",
            "everywhere",
            "fill NonZero [0, 0, 0, 255] at 0 0 1 1",
        ]
    );
}

#[test]
fn text_of_a_font_that_is_not_in_the_file() {
    let mut paper = Paper::new(100.0, 100.0, "/Resources << /Font << /F 4 0 R >> >>");
    paper.object("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    let content = "BT /F 20 Tf 10 50 Td (Hi) Tj 0 -30 Td 3 Tr [(d) -500 (u)] TJ ET";
    assert_eq!(
        steps(paper, content),
        [
            // The capitals of Helvetica are 718 thousandths high.
            "fill NonZero [0, 0, 0, 255] \"Hi\" at 12 50 28 64",
            "unseen [0, 0, 0, 255] \"du\" at 11 20 41 34",
        ]
    );
}

#[test]
fn a_letter_that_is_a_drawing() {
    let mut paper = Paper::new(100.0, 100.0, "/Resources << /Font << /F 4 0 R >> >>");
    paper.object(
        "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 1000 1000] /FontMatrix [0.001 0 0 0.001 0 0]
            /FirstChar 97 /LastChar 97 /Widths [1000] /Encoding << /Differences [97 /square] >>
            /CharProcs << /square 5 0 R >> >>",
    );
    paper.stream("", "1000 0 0 0 1000 1000 d1 0 0 500 500 re f");
    assert_eq!(
        steps(paper, "0 0 1 rg BT /F 10 Tf 20 20 Td (aa) Tj ET"),
        [
            "fill NonZero [0, 0, 255, 255] at 20 20 25 25",
            "fill NonZero [0, 0, 255, 255] at 30 20 35 25",
            "fill NonZero [0, 0, 255, 255] \"□□\" at nowhere",
        ]
    );
}

#[test]
fn gradients_and_tiles() {
    let resources = "/Resources << /Pattern << /G 4 0 R /T 5 0 R >> >>";
    let mut paper = Paper::new(100.0, 100.0, resources);
    paper.object(
        "<< /PatternType 2 /Shading << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 99 0]
            /Function << /FunctionType 2 /Domain [0 1] /C0 [1 0 0] /C1 [0 0 1] /N 1 >> >> >>",
    );
    paper.stream(
        "/PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 5 5] /XStep 6 /YStep 7 /Resources << >>",
        "0 1 0 rg 0 0 3 3 re f",
    );
    let content = "/Pattern cs /G scn 0 0 100 100 re f /T scn 0 0 50 50 re f";
    let steps = steps(paper, content);
    let [gradient, tiles] = &steps[..] else { panic!("{steps:?}") };
    assert_eq!(
        gradient,
        "fill NonZero gradient [251, 0, 4, 255] [127, 0, 128, 255] [4, 0, 251, 255] at 0 0 100 100"
    );
    assert_eq!(
        tiles,
        "fill NonZero tiles 6x7 of [only in 0 0 5 5; fill NonZero [0, 255, 0, 255] at 0 0 3 3; everywhere] at 0 0 50 50"
    );
}

#[test]
fn groups_and_masks() {
    let resources = "/Resources << /ExtGState << /M 4 0 R >> /XObject << /X 6 0 R >> >>";
    let mut paper = Paper::new(100.0, 100.0, resources);
    paper.object("<< /ca 0.5 /BM /Multiply /SMask << /S /Luminosity /G 5 0 R >> >>");
    let form = "/Type /XObject /Subtype /Form /BBox [0 0 100 100]";
    paper.stream(&format!("{form} /Group << /S /Transparency /CS /DeviceGray >>"), "1 g 0 0 50 100 re f");
    paper.stream(&format!("{form} /Group << /S /Transparency /I true >>"), "1 0 0 rg 10 10 80 80 re f");
    let mask = "Luminosity of [group 1 None Normal false false; only in 0 0 100 100; \
        fill NonZero [255, 255, 255, 255] at 0 0 50 100; everywhere; group ends]";
    assert_eq!(
        steps(paper, "/M gs /X Do 0 0 1 rg 1 1 1 1 re f"),
        [
            &format!("group 0.5 Some({mask:?}) Multiply true false"),
            "only in 0 0 100 100",
            "fill NonZero [255, 0, 0, 255] at 10 10 90 90",
            "everywhere",
            "group ends",
            "fill NonZero [0, 0, 255, 128] at 1 1 2 2, masked",
        ]
    );
}

#[test]
fn pictures() {
    let resources = "/Resources << /XObject << /P 4 0 R /S 6 0 R >> >>";
    let mut paper = Paper::new(100.0, 100.0, resources);
    let picture = "/Type /XObject /Subtype /Image /Filter /ASCIIHexDecode";
    let sized = format!("{picture} /Width 2 /Height 1");
    paper.stream(
        &format!("{sized} /BitsPerComponent 8 /ColorSpace /DeviceCMYK /SMask 5 0 R"),
        "FF000000 00FF0080>",
    );
    paper.stream(&format!("{sized} /BitsPerComponent 8 /ColorSpace /DeviceGray"), "40 C0>");
    paper.stream(&format!("{sized} /BitsPerComponent 1 /ImageMask true"), "40>");
    assert_eq!(
        steps(paper, "q 20 0 0 10 5 5 cm /P Do Q 0 1 0 rg q 20 0 0 10 50 50 cm /S Do Q"),
        [
            "group 1 None Normal false false",
            "image [0, 255, 255, 127, 0, 127] Some([64, 192]) at 5 5 25 15",
            "group ends",
            "group 1 None Normal false false",
            "stencil [255, 0] [0, 255, 0, 255] at 50 50 70 60",
            "group ends",
        ]
    );
}

#[test]
fn what_cannot_be_shown_is_said() {
    let resources = "/Resources << /Font << /F 4 0 R >> /XObject << /P 5 0 R >> >>";
    let mut paper = Paper::new(100.0, 100.0, resources);
    paper.object("<< /Type /Font /Subtype /Type0 /BaseFont /Unknown /Encoding /Identity-H >>");
    paper.stream(
        "/Type /XObject /Subtype /Image /Width 9 /Height 9 /BitsPerComponent 8 /ColorSpace /DeviceGray
            /Filter /DCTDecode",
        "no JPEG",
    );
    let (steps, warnings) = steps_and_warnings(paper.finish("BT /F 9 Tf (a) Tj ET q 9 0 0 9 0 0 cm /P Do Q"));
    assert_eq!(warnings, ["UnsupportedFont", "ImageDecodeFailure"]);
    assert_eq!(steps.last().map(String::as_str), Some("group ends"));
}
