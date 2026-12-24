//! Pages of a few lines, of which every pixel can be said beforehand.

mod common;

use std::cell::Cell;

use common::Paper;
use pdf::hayro_syntax::Pdf;
use pdf::{Cache, MOST_PIXELS, PageError, Sheet, draw, size};

const WHITE: u32 = 0xFFFF_FFFF;
const BLACK: u32 = 0xFF00_0000;
const RED: u32 = 0xFFFF_0000;
const GREEN: u32 = 0xFF00_FF00;
const BLUE: u32 = 0xFF00_00FF;

fn try_scaled(file: Vec<u8>, scale: f64) -> Result<Sheet, PageError> {
    draw(&Pdf::new(file).unwrap().pages()[0], scale, &Cache::new(), &|| false)
}

fn drawn(file: Vec<u8>) -> Sheet {
    try_scaled(file, 1.0).unwrap()
}

/// A page of so many pixels each way, with this on it.
fn simple(side: u32, content: &str) -> Sheet {
    let sheet = drawn(Paper::new(side.into(), side.into(), "").finish(content));
    assert_eq!((sheet.width, sheet.height, sheet.pixels.len()), (side, side, (side * side) as usize));
    sheet
}

fn at(sheet: &Sheet, x: u32, y: u32) -> u32 {
    sheet.pixels[(y * sheet.width + x) as usize]
}

fn row(sheet: &Sheet, y: u32) -> &[u32] {
    &sheet.pixels[(y * sheet.width) as usize..][..sheet.width as usize]
}

/// How many pixels have a colour, and the first and last of them each way: the left
/// one, the top one, the right one and the bottom one.
fn found(sheet: &Sheet, colour: u32) -> (usize, [u32; 4]) {
    let (mut count, mut sides) = (0, [u32::MAX, u32::MAX, 0, 0]);
    for (index, _) in sheet.pixels.iter().enumerate().filter(|(_, pixel)| **pixel == colour) {
        let (x, y) = (index as u32 % sheet.width, index as u32 / sheet.width);
        sides = [sides[0].min(x), sides[1].min(y), sides[2].max(x), sides[3].max(y)];
        count += 1;
    }
    (count, sides)
}

fn grey(part: u32) -> u32 {
    0xFF00_0000 + part * 0x01_0101
}

#[test]
fn the_page_begins_at_the_bottom() {
    let sheet = simple(10, "1 0 0 rg 0 0 3 2 re f 0 0 1 rg 9 9 1 1 re f");
    assert_eq!(found(&sheet, RED), (6, [0, 8, 2, 9]));
    assert_eq!(found(&sheet, BLUE), (1, [9, 0, 9, 0]));
    assert_eq!(found(&sheet, WHITE).0, 93);
    assert_eq!(sheet.not_shown, 0);
}

#[test]
fn a_page_that_is_turned_or_begins_elsewhere() {
    // The same corner of the paper each time, after a quarter turn more.
    for (turn, corner) in [(0, [0, 5]), (90, [0, 0]), (180, [9, 0]), (270, [5, 9]), (-90, [5, 9]), (360, [0, 5])] {
        let paper = Paper::new(10.0, 6.0, &format!("/Rotate {turn}"));
        let sheet = drawn(paper.finish("1 0 0 rg 0 0 1 1 re f"));
        let turned = turn % 180 != 0;
        assert_eq!((sheet.width, sheet.height), if turned { (6, 10) } else { (10, 6) }, "{turn}");
        assert_eq!(found(&sheet, RED), (1, [corner[0], corner[1], corner[0], corner[1]]), "{turn}");
    }
    // Only what is in the smaller box is shown, wherever that is.
    let paper = Paper::new(100.0, 100.0, "/CropBox [40 -5 50 15]");
    let sheet = drawn(paper.finish("1 0 0 rg 0 0 41 200 re f"));
    assert_eq!((sheet.width, sheet.height), (10, 15));
    assert_eq!(found(&sheet, RED), (15, [0, 0, 0, 14]));
}

#[test]
fn the_edge_of_a_rectangle_is_exact() {
    // A quarter of a pixel to the left and a half above.
    let sheet = simple(8, "0 g 1.75 2 3.25 3.5 re f");
    assert_eq!(row(&sheet, 4), [WHITE, grey(191), BLACK, BLACK, BLACK, WHITE, WHITE, WHITE]);
    let half = grey(127);
    assert_eq!(row(&sheet, 2)[2..5], [half; 3]);
    assert_eq!(at(&sheet, 1, 2), grey(223));
    assert_eq!(found(&sheet, BLACK), (9, [2, 3, 4, 5]));
}

#[test]
fn a_thin_line_has_whole_pixels() {
    // As a line, as a line without a width, and as a rectangle.
    for content in ["0.2 w 1 3 m 9 3 l S", "0 w 1 3 m 9 3 l S", "1 2.9 8 0.2 re f", "1 3.6 8 0.3 re f", "0.2 w 1 3 m 9 3 l S 1 3 m 9 3 l S"] {
        let sheet = simple(10, content);
        let (count, [left, top, right, bottom]) = found(&sheet, BLACK);
        assert_eq!((count, left, right, top), (8, 1, 8, bottom), "{content}");
        assert_eq!(found(&sheet, WHITE).0, 92, "{content}");
    }
    // Down the page as well, and also when the page is on its side.
    let paper = Paper::new(10.0, 10.0, "/Rotate 90");
    let sheet = drawn(paper.finish("0.1 w 2 J 5 1 m 5 9 l S"));
    let (count, [_, top, _, bottom]) = found(&sheet, BLACK);
    assert_eq!((count, top), (8, bottom));
    // Something small is no line: it is as pale as it is small.
    assert_eq!(found(&simple(10, "4.25 4.25 0.5 0.5 re f"), grey(191)), (1, [4, 5, 4, 5]));
}

#[test]
fn lines_with_ends_and_dashes() {
    let line = |ends: &str| found(&simple(20, &format!("4 w {ends} 5 10 m 15 10 l S")), BLACK);
    assert_eq!(line("0 J"), (40, [5, 8, 14, 11]));
    assert_eq!(line("2 J"), (56, [3, 8, 16, 11]));
    assert_eq!(line("0 J [2 3] 0 d"), (16, [5, 8, 11, 11]));
    assert_eq!(line("0 J [2 3] 1 d"), (16, [5, 8, 14, 11]));
    // Dashes without a length are none, and no more are drawn than can be seen.
    assert_eq!(line("0 J [0] 0 d"), (40, [5, 8, 14, 11]));
    assert_eq!(line("0 J [0.001 0.001] 0 d"), (40, [5, 8, 14, 11]));
    // A line that goes nowhere is a dot, but only with round ends.
    for (path, round) in [("10 10 m 10 10 l S", true), ("10 10 m h S", true), ("10 10 m 10 10 l S", false), ("10 10 m h S", false)] {
        let sheet = simple(20, &format!("8 w {} J {path}", u8::from(round)));
        assert_eq!(at(&sheet, 10, 10), if round { BLACK } else { WHITE }, "{path}");
        assert_eq!(at(&sheet, 6, 6), WHITE, "{path}");
    }
}

#[test]
fn a_curve_of_many_parts_keeps_its_dashes() {
    // As a program draws the line of a diagram: the more parts, the smaller they are.
    let black = |parts: u32, dashes: &str| {
        let points = (0..=parts).map(|part| {
            let x = f64::from(part) / f64::from(parts);
            format!("{:.3} {:.3} {} ", 20.0 + 260.0 * x, 150.0 + 100.0 * (9.0 * x).sin(), if part == 0 { "m" } else { "l" })
        });
        let sheet = simple(300, &format!("3 w {dashes} {} S", points.collect::<String>()));
        sheet.pixels.iter().filter(|pixel| **pixel & 0xFF < 0x80).count()
    };
    for parts in [100, 1000, 10_000] {
        let (whole, dashed) = (black(parts, ""), black(parts, "[6 6] 0 d"));
        assert!((45 * whole / 100..55 * whole / 100).contains(&dashed), "{parts}: {dashed} of {whole}");
    }
}

#[test]
fn what_is_filled_of_an_outline() {
    let two = "1 1 8 8 re 3 3 4 4 re";
    assert_eq!(found(&simple(10, &format!("{two} f")), BLACK).0, 64);
    assert_eq!(found(&simple(10, &format!("{two} f*")), BLACK).0, 48);
    // The same as a clip, and a clip in a clip.
    let sheet = simple(10, &format!("{two} W* n 1 0 0 rg 0 0 5 10 re W n 0 0 10 10 re f"));
    assert_eq!(found(&sheet, RED), (24, [1, 1, 4, 8]));
    // Nothing of it is left behind `Q`.
    let sheet = simple(10, "q 2 2 2 2 re W n 1 0 0 rg 0 0 10 10 re f Q 0 0 1 rg 0 0 1 1 re f");
    assert_eq!((found(&sheet, RED).0, found(&sheet, BLUE).0), (4, 1));
    // A clip that nothing can go through.
    let sheet = simple(10, "2 2 1 1 re W n 7 7 1 1 re W n 0 0 10 10 re f 5 w 0 0 m 10 10 l S");
    assert_eq!(found(&sheet, WHITE).0, 100);
}

#[test]
fn a_clip_through_the_middle_of_pixels_lets_them_through() {
    // Two pictures beside each other, each in a clip of its own: nothing may be seen
    // between them.
    let sheet = simple(10, "q 0 0 4.5 10 re W n 1 0 0 rg 0 0 10 10 re f Q q 4.5 0 5.5 10 re W n 0 0 1 rg 0 0 10 10 re f Q");
    assert_eq!((found(&sheet, RED).0, found(&sheet, BLUE).0), (40, 60));
}

#[test]
fn colours_that_shine_through() {
    let states = "/Resources << /ExtGState << /Half << /ca 0.5 >> /Times << /BM /Multiply >> /None << /ca 0 >> >> >>";
    let page = |content: &str| drawn(Paper::new(4.0, 4.0, states).finish(content));
    assert_eq!(at(&page("/Half gs 1 0 0 rg 0 0 4 4 re f"), 0, 0), 0xFFFF_7F7F);
    assert_eq!(at(&page("0 1 1 rg 0 0 4 4 re f /Times gs 1 0 1 rg 0 0 4 4 re f"), 0, 0), BLUE);
    assert_eq!(at(&page("/None gs 0 0 4 4 re f"), 0, 0), WHITE);
    // The four inks: what each takes away, and what black leaves of it.
    assert_eq!(at(&page("1 0 0 0 k 0 0 4 4 re f"), 0, 0), 0xFF00_FFFF);
    assert_eq!(at(&page("0 1 1 0 k 0 0 4 4 re f"), 0, 0), RED);
    assert_eq!(at(&page("0 0 0 1 k 0 0 4 4 re f"), 0, 0), BLACK);
    assert_eq!(at(&page("0 0 0.6 0.4 k 0 0 4 4 re f"), 0, 0), 0xFF99_993D);
}

#[test]
fn a_group_is_laid_down_as_one() {
    let mut paper = Paper::new(6.0, 6.0, "/Resources << /ExtGState << /Half << /ca 0.5 >> >> /XObject << /Group 4 0 R >> >>");
    paper.stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 6 6] /Group << /S /Transparency >>",
        "0 0 1 rg 0 0 4 4 re f 1 0 0 rg 2 2 4 4 re f",
    );
    let sheet = drawn(paper.finish("/Half gs /Group Do"));
    // Where both are the upper one hides the lower one, and is no stronger for it.
    assert_eq!(found(&sheet, 0xFFFF_7F7F), (16, [2, 0, 5, 3]));
    assert_eq!(found(&sheet, 0xFF7F_7FFF).0, 12);
}

#[test]
fn a_soft_mask_is_as_strong_as_it_is_bright() {
    // With and without the colours its brightness is meant in, which should be said.
    for colours in ["/CS /DeviceGray", ""] {
        let states = "/Resources << /ExtGState << /Masked << /SMask << /S /Luminosity /G 4 0 R >> >> /Not << /SMask /None >> >> >>";
        let mut paper = Paper::new(6.0, 6.0, states);
        paper.stream(
            &format!("/Type /XObject /Subtype /Form /BBox [0 0 6 6] /Group << /S /Transparency {colours} >>"),
            "1 g 0 0 2 6 re f 0.5 g 2 0 2 6 re f",
        );
        let sheet = drawn(paper.finish("/Masked gs 1 0 0 rg 0 0 6 6 re f /Not gs 0 0 1 rg 5 0 1 1 re f"));
        assert_eq!(row(&sheet, 5), [RED, RED, 0xFFFF_7F7F, 0xFFFF_7F7F, WHITE, BLUE], "{colours}");
    }
}

/// A picture of two by two pixels, red and green above blue and black.
fn picture(paper: &mut Paper, entries: &str) {
    paper.stream(
        &format!("/Type /XObject /Subtype /Image /Width 2 /Height 2 /BitsPerComponent 8 /ColorSpace /DeviceRGB {entries}"),
        [255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0],
    );
}

const PICTURE: &str = "/Resources << /XObject << /Picture 4 0 R >> >>";

#[test]
fn the_pixels_of_a_picture_that_is_enlarged_are_squares() {
    // Turned over and round; and what is where in the four corners then.
    for (place, corners) in [
        ("10 0 0 10 1 1", [RED, GREEN, BLUE, BLACK]),
        ("-10 0 0 10 11 1", [GREEN, RED, BLACK, BLUE]),
        ("10 0 0 -10 1 11", [BLUE, BLACK, RED, GREEN]),
        ("0 10 -10 0 11 1", [GREEN, BLACK, RED, BLUE]),
        ("0 -10 10 0 1 11", [BLUE, RED, BLACK, GREEN]),
    ] {
        let mut paper = Paper::new(12.0, 12.0, PICTURE);
        picture(&mut paper, "");
        let sheet = drawn(paper.finish(format!("{place} cm /Picture Do")));
        for (corner, sides) in corners.into_iter().zip([[1, 1, 5, 5], [6, 1, 10, 5], [1, 6, 5, 10], [6, 6, 10, 10]]) {
            assert_eq!(found(&sheet, corner), (25, sides), "{place}");
        }
    }
}

#[test]
fn a_picture_that_is_made_smaller_is_the_mean_of_its_pixels() {
    let mut paper = Paper::new(4.0, 4.0, PICTURE);
    picture(&mut paper, "");
    let sheet = drawn(paper.finish("1 0 0 1 2 2 cm /Picture Do"));
    let (count, sides) = found(&sheet, 0xFF40_4040);
    assert_eq!((count, sides, found(&sheet, WHITE).0), (1, [2, 1, 2, 1], 15));
}

#[test]
fn a_mask_says_what_is_seen_of_a_picture() {
    let mut paper = Paper::new(4.0, 4.0, PICTURE);
    picture(&mut paper, "/SMask 5 0 R");
    paper.stream(
        "/Type /XObject /Subtype /Image /Width 1 /Height 2 /BitsPerComponent 8 /ColorSpace /DeviceGray",
        [255, 0],
    );
    let sheet = drawn(paper.finish("4 0 0 4 0 0 cm /Picture Do"));
    assert_eq!((at(&sheet, 0, 0), at(&sheet, 3, 0), at(&sheet, 0, 3), at(&sheet, 3, 3)), (RED, GREEN, WHITE, WHITE));
}

#[test]
fn a_picture_with_nothing_in_it_is_counted() {
    let size = "/Width 2 /Height 2";
    for (entries, data, not_shown) in [
        (format!("{size} /BitsPerComponent 8 /ColorSpace /DeviceGray"), "1234", 0),
        // No data at all, some that are not what they say, a number of bits there is not. The
        // interpreter warns of some of them and says nothing of the others.
        (format!("{size} /BitsPerComponent 8 /ColorSpace /DeviceGray"), "", 1),
        (format!("{size} /ImageMask true"), "", 1),
        (format!("{size} /BitsPerComponent 8 /ColorSpace /DeviceGray /Filter /FlateDecode"), "1234", 1),
        (format!("{size} /BitsPerComponent 8 /ColorSpace /DeviceGray /Filter /DCTDecode"), "1234", 1),
        (format!("{size} /BitsPerComponent 17 /ColorSpace /DeviceGray"), "123456789", 1),
    ] {
        let mut paper = Paper::new(4.0, 4.0, PICTURE);
        paper.stream(&format!("/Type /XObject /Subtype /Image {entries}"), data);
        let sheet = drawn(paper.finish("4 0 0 4 0 0 cm /Picture Do"));
        assert_eq!(sheet.not_shown, not_shown, "{entries}");
        assert_eq!(found(&sheet, WHITE).0 == 16, not_shown == 1, "{entries}");
    }
}

#[test]
fn what_is_to_be_drawn_and_is_not_there_is_counted() {
    let red = "1 0 0 rg 0 0 10 10 re f";
    let elsewhere = |file: Vec<u8>, from: &str, to: &str| {
        let at = file.windows(from.len()).position(|bytes| bytes == from.as_bytes()).unwrap();
        let mut file = file;
        file[at..at + to.len()].copy_from_slice(to.as_bytes());
        drawn(file)
    };
    let sheet = elsewhere(Paper::new(10.0, 10.0, "").finish(red), "/Contents 4", "/Contents 9");
    assert_eq!((found(&sheet, WHITE).0, sheet.not_shown), (100, 1));

    // In two pieces, of which one is there.
    let mut paper = Paper::new(10.0, 10.0, "");
    paper.object("[5 0 R 9 0 R]");
    let sheet = elsewhere(paper.finish(red), "/Contents 5", "/Contents 4");
    assert_eq!((found(&sheet, RED).0, sheet.not_shown), (100, 1));
    // A page that is to be empty.
    assert_eq!(simple(10, "").not_shown, 0);
}

#[test]
fn a_gradient_or_tiles_that_cannot_be_read_are_counted() {
    let resources = "/Resources << /Shading << /S 4 0 R >> /Pattern << /P 5 0 R /T 6 0 R >> >>";
    let page = |content: &str, function: &str| {
        let mut paper = Paper::new(10.0, 10.0, resources);
        let shading = format!("<< /ShadingType 2 /ColorSpace /DeviceGray /Coords [0 0 10 0] /Function {function} >>");
        paper.object(&shading);
        paper.object(&format!("<< /PatternType 2 /Shading {shading} >>"));
        paper.object("<< /PatternType 1 >>");
        drawn(paper.finish(content)).not_shown
    };
    let right = "<< /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1 >>";
    let wrong = "<< /FunctionType 9 /Domain [0 1] >>";
    let all = "0 0 10 10 re f";
    assert_eq!((page("/S sh", right), page("/S sh", wrong), page("/Other sh", right)), (0, 1, 1));
    let filled = format!("/Pattern cs /P scn {all}");
    assert_eq!((page(&filled, right), page(&filled, wrong)), (0, 1));
    assert_eq!(page(&format!("/Pattern cs /T scn {all}"), right), 1);
    assert_eq!(page("/Pattern CS /T SCN 0 0 10 10 re S", right), 1);
}

#[test]
fn a_round_gradient_is_round_in_its_middle() {
    let shading = "<< /ShadingType 3 /ColorSpace /DeviceGray /Coords [20 20 0 20 20 10] \
        /Function << /FunctionType 2 /Domain [0 1] /C0 [0] /C1 [0.5] /N 1 >> >>";
    let mut paper = Paper::new(40.0, 40.0, "/Resources << /Shading << /Round 4 0 R >> >>");
    paper.object(shading);
    let sheet = drawn(paper.finish("/Round sh"));
    for y in 0..40 {
        for x in 0..40 {
            let pixel = at(&sheet, x, y);
            assert_eq!(pixel, at(&sheet, 39 - x, y), "{x} {y}");
            assert_eq!(pixel, at(&sheet, x, 39 - y), "{x} {y}");
        }
    }
    assert_eq!(1600 - found(&sheet, WHITE).0, 316);
}

const LETTERS: &str = "/Resources << /Font << /Text << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >>";

#[test]
fn the_same_letter_is_the_same_every_time() {
    let content = "BT /Text 12 Tf 10 20 Td (HeHe) Tj 0 -13 Td (HeHe) Tj ET";
    let file = Paper::new(60.0, 40.0, LETTERS).finish(content);
    let pdf = Pdf::new(file).unwrap();
    let cache = Cache::new();
    let sheets = [(); 3].map(|()| draw(&pdf.pages()[0], 1.0, &cache, &|| false).unwrap().pixels);
    // With the letters of the page before, and from the first line to the second one.
    assert!(sheets[0] == sheets[1] && sheets[1] == sheets[2]);
    let line = |top: usize| &sheets[0][top * 60..][..12 * 60];
    assert!(line(10) == line(23));
    assert!(line(10).iter().any(|pixel| pixel & 0xFF < 0x40));
}

#[test]
fn letters_of_all_sizes_are_where_they_belong() {
    // As large as the page and larger, and as small as a pixel. The letter is as high as
    // seven tenths of its size.
    for (letter_size, height) in [(100, 70), (300, 210), (1000, 300), (2000, 300)] {
        let sheet = drawn(Paper::new(300.0, 300.0, LETTERS).finish(format!("BT /Text {letter_size} Tf -{} 0 Td (H) Tj ET", letter_size / 10)));
        let (_, [_, top, _, bottom]) = found(&sheet, BLACK);
        assert!((300 - top).abs_diff(height) < 5 * height / 100, "{letter_size}: {top}");
        assert_eq!(bottom, 299);
    }
    let sheet = drawn(Paper::new(300.0, 300.0, LETTERS).finish("BT /Text 1 Tf 100 100 Td (HHHHHHHHHH) Tj ET"));
    let (_, [left, top, right, bottom]) = {
        let mut sheet = sheet;
        sheet.pixels.iter_mut().for_each(|pixel| *pixel = if *pixel == WHITE { WHITE } else { BLACK });
        found(&sheet, BLACK)
    };
    assert_eq!((left, top, bottom), (100, 199, 199));
    assert!((106..109).contains(&right), "{right}");
}

#[test]
fn a_letter_drawn_by_the_document_is_all_in_the_colour_of_the_text() {
    let font = "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 1 1] /FontMatrix [1 0 0 1 0 0] /FirstChar 97 /LastChar 97 \
        /Widths [1] /Encoding << /Differences [97 /a] >> /Resources << >> /CharProcs << /a 4 0 R >> >>";
    let mut paper = Paper::new(20.0, 20.0, &format!("/Resources << /Font << /Drawn {font} >> >>"));
    paper.stream("", "1 0 0 0 1 1 d1 0.2 w 0.3 0.3 0.4 0.4 re S 0 0 0.1 0.1 re f");
    let sheet = drawn(paper.finish("1 0 0 rg 0 0 1 RG BT /Drawn 20 Tf (a) Tj ET"));
    assert_eq!(found(&sheet, RED), (12 * 12 - 4 * 4 + 4, [0, 4, 15, 19]));
    assert_eq!(found(&sheet, BLUE).0, 0);
}

#[test]
fn nothing_on_the_page() {
    assert_eq!(found(&simple(10, ""), WHITE).0, 100);
    // Neither do things that are not there stop what comes behind them.
    let sheet = simple(10, "/No gs /No Do /No sh BT /No 12 Tf (text) Tj ET Q Q Q 1 0 0 rg 0 0 1 1 re f");
    assert_eq!(found(&sheet, RED).0, 1);
}

#[test]
fn pages_of_all_sizes() {
    let page = |width: f64, height: f64, scale: f64| {
        let file = Paper::new(width, height, "").finish("1 0 0 rg 0 0 9999999 9999999 re f");
        let pdf = Pdf::new(file).unwrap();
        let size = size(&pdf.pages()[0], scale);
        let sheet = draw(&pdf.pages()[0], scale, &Cache::new(), &|| false);
        let drawn = sheet.map(|sheet| {
            assert_eq!(found(&sheet, RED).0, sheet.pixels.len());
            (sheet.width, sheet.height)
        });
        assert_eq!(drawn, size);
        size
    };
    let most = f64::from(MOST_PIXELS);
    assert_eq!(page(595.0, 842.0, 1.0), Ok((595, 842)));
    assert_eq!(page(595.3, 841.9, 1.5), Ok((893, 1263)));
    assert_eq!(page(100.0, 100.0, 0.001), Ok((1, 1)));
    assert_eq!(page(most, 3.0, 1.0), Ok((MOST_PIXELS, 3)));
    assert_eq!(page(most / 2.0, 1.0, 2.0), Ok((MOST_PIXELS, 2)));
    for (width, height, scale) in [(most + 1.0, 3.0, 1.0), (3.0, most + 1.0, 1.0), (10.0, 10.0, 1e9), (10.0, 10.0, f64::INFINITY), (10.0, 10.0, f64::NAN)] {
        assert_eq!(page(width, height, scale), Err(PageError::TooLarge), "{width} {height} {scale}");
    }
    // However large a page says it is, it can be drawn small enough.
    assert_eq!(page(1e6, 1e6, 0.001), Ok((1000, 1000)));
    let plan = Paper::new(100.0, 50.0, "/UserUnit 4").finish("1 0 0 rg 0 0 50 50 re f");
    let sheet = try_scaled(plan, 1.0).unwrap();
    assert_eq!((sheet.width, sheet.height, found(&sheet, RED).0), (400, 200, 200 * 200));
    // A page without a size is as large as a sheet of paper.
    assert!(page(0.0, 0.0, 1.0).is_ok_and(|(width, height)| width > 500 && height > 700));
}

#[test]
fn whoever_asked_can_change_his_mind() {
    // Ten times ten times ten and so on, twelve times: a year would not be enough.
    let mut paper = Paper::new(100.0, 100.0, "/Resources << /XObject << /X 4 0 R >> >>");
    for deep in 0..12 {
        let next = format!("/Resources << /XObject << /X {} 0 R >> >>", 5 + deep);
        paper.stream(&format!("/Type /XObject /Subtype /Form /BBox [0 0 100 100] {next}"), "/X Do ".repeat(10));
    }
    paper.stream("/Type /XObject /Subtype /Form /BBox [0 0 100 100]", "1 0 0 rg 0 0 100 100 re f");
    let pdf = Pdf::new(paper.finish("/X Do")).unwrap();
    let steps = Cell::new(0);
    let stop = || {
        steps.set(steps.get() + 1);
        steps.get() > 5000
    };
    assert_eq!(draw(&pdf.pages()[0], 1.0, &Cache::new(), &stop).err(), Some(PageError::Stopped));
    // It asks a few times more on the way out, but not for what is left.
    assert!(steps.get() < 5200, "{}", steps.get());
}
