//! Documents that ask for more than there is: the memory they take is counted by the
//! allocator, and more than a gigabyte is not to be had. Whatever asks for more in the
//! ordinary way ends the program, and with it these tests.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::time::{Duration, Instant};

use common::Paper;
use pdf::hayro_syntax::Pdf;
use pdf::hayro_syntax::object::{Object, Stream};
use pdf::{Cache, PageError, Sheet, draw};

thread_local! {
    /// What is in use, and the most that was, both since the last beginning. Each
    /// test has a thread of its own, so they do not count for each other.
    static USED: Cell<usize> = const { Cell::new(0) };
    static MOST: Cell<usize> = const { Cell::new(0) };
    /// How much there is of it altogether.
    static THERE: Cell<usize> = const { Cell::new(PLENTY) };
}

struct Counter;

#[global_allocator]
static COUNTER: Counter = Counter;

// SAFETY: every call goes on to the allocator of the system as it came. What is
// counted beside it are numbers of the thread that need no memory of their own.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if USED.get().wrapping_add(layout.size()).cast_signed() > THERE.get().cast_signed() {
            return ptr::null_mut();
        }
        // SAFETY: the caller keeps to the rules for this very call.
        let memory = unsafe { System.alloc(layout) };
        if !memory.is_null() {
            USED.set(USED.get().wrapping_add(layout.size()));
            // What a test had before it began to count may go in between, and then
            // less than nothing is in use.
            MOST.set(MOST.get().max(USED.get().cast_signed().max(0).cast_unsigned()));
        }
        memory
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(memory, layout) };
        USED.set(USED.get().wrapping_sub(layout.size()));
    }
}

const MIB: usize = 1 << 20;
const PLENTY: usize = 1 << 30;
/// A program has 256 KiB for its stack, and not all of it is left when it begins to draw.
const STACK_BYTES: usize = 160 << 10;

/// The first page in a scale, and the most memory that was in use for it.
fn drawn(file: Vec<u8>, scale: f64) -> (Result<Sheet, PageError>, usize) {
    drawn_in(PLENTY, file, scale)
}

/// The same when there is only so much memory.
fn drawn_in(there: usize, file: Vec<u8>, scale: f64) -> (Result<Sheet, PageError>, usize) {
    USED.set(0);
    MOST.set(0);
    THERE.set(there);
    let sheet = {
        let pdf = Pdf::new(file).unwrap();
        draw(&pdf.pages()[0], scale, &Cache::new(), &|| false)
    };
    THERE.set(PLENTY);
    (sheet, MOST.get())
}

fn sample(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples").join(name);
    fs::read(path).unwrap_or_else(|error| panic!("{name}: {error}"))
}

const PICTURE: &str = "/Resources << /XObject << /Picture 4 0 R >> >>";

/// A page with one picture, of which only this is said.
fn with_picture(entries: &str, data: &[u8]) -> Vec<u8> {
    let mut paper = Paper::new(100.0, 100.0, PICTURE);
    paper.stream(&format!("/Type /XObject /Subtype /Image {entries}"), data);
    paper.finish("1 0 0 rg 0 0 10 10 re f 80 0 0 80 10 10 cm /Picture Do")
}

#[test]
fn pictures_that_say_they_are_large() {
    // Some bytes that nobody can unpack; they are not looked at before there is room.
    let data = [0x5A; 64];
    let mut jpeg_2000 = vec![0xFF, 0x4F, 0xFF, 0x51, 0, 41, 0, 0];
    for number in [1_000_000_u32, 1_000_000, 0, 0, 1_000_000, 1_000_000, 0, 0] {
        jpeg_2000.extend(number.to_be_bytes());
    }
    jpeg_2000.extend([0, 1, 7, 1, 1]);
    // Two of the segments of a JBIG2: the page and a picture on it.
    let mut jbig2 = vec![0, 0, 0, 0, 48, 0, 1, 0, 0, 0, 19];
    jbig2.extend([1_000_000_u32, 1_000_000, 0, 0].iter().flat_map(|number| number.to_be_bytes()));
    jbig2.extend([0; 3]);
    let size = "/Width 1000000 /Height 1000000";
    for (entries, data) in [
        (format!("{size} /BitsPerComponent 8 /ColorSpace /DeviceRGB"), &data[..]),
        (format!("{size} /BitsPerComponent 1 /ColorSpace /DeviceGray"), &data),
        (format!("{size} /BitsPerComponent 1 /ImageMask true"), &data),
        (format!("{size} /BitsPerComponent 8 /ColorSpace /DeviceGray /Filter /FlateDecode"), &data),
        (format!("{size} /BitsPerComponent 8 /ColorSpace /DeviceGray /Filter /DCTDecode"), &data),
        (format!("{size} /BitsPerComponent 1 /ColorSpace /DeviceGray /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 8 >>"), &data),
        ("/Width 8 /Height 100000 /BitsPerComponent 1 /ColorSpace /DeviceGray /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 10000000 >>".into(), &data),
        ("/Width 8 /Height 8 /Filter /JPXDecode".into(), &jpeg_2000),
        ("/Width 8 /Height 8 /BitsPerComponent 1 /ColorSpace /DeviceGray /Filter /JBIG2Decode".into(), &jbig2),
        ("/Width 4294967295 /Height 4294967295 /BitsPerComponent 16 /ColorSpace /DeviceCMYK".into(), &data),
    ] {
        let (sheet, most) = drawn(with_picture(&entries, data), 1.0);
        let sheet = sheet.unwrap();
        assert_eq!(sheet.not_shown, 1, "{entries}");
        assert!(most < 2 * MIB, "{entries}: {most}");
        // What is beside it is there.
        assert_eq!(sheet.pixels[99 * 100], 0xFFFF_0000, "{entries}");
    }

    // A mask that lies, on a picture that does not.
    let mut paper = Paper::new(100.0, 100.0, PICTURE);
    paper.stream("/Type /XObject /Subtype /Image /Width 8 /Height 8 /BitsPerComponent 8 /ColorSpace /DeviceGray /SMask 5 0 R", [7; 64]);
    paper.stream("/Type /XObject /Subtype /Image /Width 900000 /Height 900000 /BitsPerComponent 8 /ColorSpace /DeviceGray", [7; 64]);
    let (sheet, most) = drawn(paper.finish("80 0 0 80 10 10 cm /Picture Do"), 1.0);
    assert_eq!(sheet.unwrap().not_shown, 1);
    assert!(most < 2 * MIB);
}

#[test]
fn a_page_does_not_take_more_than_it_may() {
    let page = |scale: f64| {
        let pixels = 288.0 * scale;
        4 * (pixels * pixels) as usize
    };
    for name in ["tiles.pdf", "masks.pdf", "groups.pdf", "gradients.pdf", "pictures-in-other-sizes.pdf", "office-drawing.pdf", "chrome-boxes.pdf"] {
        for scale in [1.0, 4.0] {
            let (sheet, most) = drawn(sample(name), scale);
            assert!(sheet.is_ok());
            println!("{name} x {scale}: {} KiB, {} of them for the page", most / 1024, page(scale) / 1024);
            assert!(most < 5 * page(scale) + 24 * MIB, "{name} x {scale}: {most}");
        }
    }
}

/// Things that are each as large as the page, in one another.
fn nested(deep: usize, entries: &str, content: &str) -> Vec<u8> {
    let mut paper = Paper::new(1000.0, 1000.0, "/Resources << /XObject << /X 4 0 R >> >>");
    for index in 0..deep {
        let next = 5 + index;
        paper.stream(
            &format!(
                "/Type /XObject /Subtype /Form /BBox [0 0 1000 1000] {entries} /Resources << /XObject << /X {next} 0 R >> \
                 /ExtGState << /Half << /ca 0.5 >> >> >>"
            ),
            content,
        );
    }
    paper.stream("/Type /XObject /Subtype /Form /BBox [0 0 1000 1000]", "0 0 1000 1000 re f");
    paper.finish("/X Do")
}

#[test]
fn layers_upon_layers() {
    // Each of these groups needs a layer of 64 MiB, and there may be 256 MiB of them.
    let group = "/Group << /S /Transparency /I true >>";
    let content = "/Half gs 0 0 1000 1000 re f /X Do";
    let (sheet, _) = drawn(nested(2, group, content), 4.096);
    assert!(sheet.is_ok());
    let (sheet, most) = drawn(nested(20, group, content), 4.096);
    assert_eq!(sheet.err(), Some(PageError::NoMemory));
    assert!(most < 64 * MIB + 256 * MIB + 8 * MIB, "{most}");
    // As small pages they are none.
    assert!(drawn(nested(20, group, content), 0.5).0.is_ok());
}

#[test]
fn there_is_too_little_memory() {
    let file = || nested(3, "/Group << /S /Transparency /I true >>", "/Half gs 0 0 1000 1000 re f /X Do");
    let (whole, enough) = drawn(file(), 1.0);
    let whole = whole.unwrap();
    let mut refused = 0;
    // The document itself takes less than this, and so do the crates from outside.
    for there in (MIB..enough + 3 * MIB).step_by(enough / 60) {
        let (sheet, _) = drawn_in(there, file(), 1.0);
        match sheet {
            Ok(sheet) => assert!(sheet.pixels == whole.pixels),
            Err(error) => {
                assert_eq!(error, PageError::NoMemory);
                refused += 1;
            }
        }
    }
    assert!((40..62).contains(&refused), "{refused}");
}

/// Nothing may ask for memory in the ordinary way that is not there: with it these tests
/// would end. `most` is what the page needs when there is enough.
fn with_less_and_less(what: &str, file: &dyn Fn() -> Vec<u8>, scale: f64) {
    let (whole, enough) = drawn(file(), scale);
    let whole = whole.unwrap_or_else(|error| panic!("{what}: {error}"));
    assert_eq!(whole.not_shown, 0, "{what}");
    let mut less = [0; 3];
    // The document itself takes a little more than its file.
    let least = file().len() * 5 / 4 + MIB / 2;
    for there in (least..enough + 3 * MIB).step_by(enough / 25) {
        match drawn_in(there, file(), scale).0 {
            Ok(sheet) if sheet.not_shown == 0 => {
                assert!(sheet.pixels == whole.pixels, "{what}, {there}");
                less[0] += 1;
            }
            Ok(sheet) => {
                assert_eq!(sheet.not_shown, 1, "{what}, {there}");
                less[1] += 1;
            }
            Err(error) => {
                assert_eq!(error, PageError::NoMemory, "{what}, {there}");
                less[2] += 1;
            }
        }
    }
    println!("{what}: {} KiB, whole, in part and not at all {less:?}", enough / 1024);
    assert!(less[0] > 0 && less[1] > 0, "{what}: {less:?}");
}

#[test]
fn there_is_too_little_memory_for_a_picture() {
    // All kinds of colours and ways to write them, which take more or less memory on the way.
    let pixels = 700 * 700;
    let ink = "/DeviceCMYK 5 0 R";
    for (entries, bytes) in [
        ("/BitsPerComponent 8 /ColorSpace /DeviceGray", pixels),
        ("/BitsPerComponent 8 /ColorSpace /DeviceRGB", 3 * pixels),
        ("/BitsPerComponent 8 /ColorSpace /DeviceRGB /Mask [0 1 0 1 0 1]", 3 * pixels),
        ("/BitsPerComponent 8 /ColorSpace /DeviceRGB /SMask 6 0 R", 3 * pixels),
        ("/BitsPerComponent 16 /ColorSpace /DeviceRGB", 6 * pixels),
        ("/BitsPerComponent 8 /ColorSpace /DeviceCMYK /Mask [0 1 0 1 0 1 0 1]", 4 * pixels),
        ("/BitsPerComponent 16 /ColorSpace /DeviceCMYK", 8 * pixels),
        ("/BitsPerComponent 1 /ColorSpace [/Indexed /DeviceRGB 1 <FF000000FF00>]", 88 * 700),
        (&format!("/BitsPerComponent 8 /ColorSpace [/DeviceN [/A /B /C] {ink}]"), 3 * pixels),
        (&format!("/BitsPerComponent 8 /ColorSpace [/DeviceN [/A /B /C /D /E /F /G /H] {ink}]"), 8 * pixels),
        ("/BitsPerComponent 1 /ImageMask true", 88 * 700),
    ] {
        for hexadecimal in [false, true] {
            // So that nearly every pixel has another colour.
            let mut colour = 1_u32;
            let data: Vec<u8> = (0..bytes)
                .map(|_| {
                    colour = colour.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    (colour >> 16) as u8
                })
                .collect();
            let (data, filter) = if hexadecimal {
                (data.iter().fold(String::new(), |all, byte| all + &format!("{byte:02x}")).into_bytes(), "/Filter /ASCIIHexDecode")
            } else {
                (data, "")
            };
            let file = || {
                let mut paper = Paper::new(100.0, 100.0, PICTURE);
                paper.stream(&format!("/Type /XObject /Subtype /Image /Width 700 /Height 700 {filter} {entries}"), &data);
                paper.stream("/FunctionType 4 /Domain [0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1] /Range [0 1 0 1 0 1 0 1]", "{ 0.5 }");
                paper.stream("/Type /XObject /Subtype /Image /Width 700 /Height 700 /BitsPerComponent 8 /ColorSpace /DeviceGray", vec![200; pixels]);
                paper.finish("1 0 0 rg 0 0 10 10 re f 80 0 0 80 10 10 cm /Picture Do")
            };
            with_less_and_less(&format!("{entries} {filter}"), &file, 1.0);
        }
    }
}

/// A gray JPEG in one colour. `mark` stands before its size, `end` behind its colours.
fn jpeg(mark: &[u8], (width, height): (u16, u16), end: &[u8]) -> Vec<u8> {
    let piece = |kind: u8, inside: &[u8]| [&[0xFF, kind], &(inside.len() as u16 + 2).to_be_bytes()[..], inside].concat();
    let ([left, right], [above, below]) = (width.to_be_bytes(), height.to_be_bytes());
    // One code of one bit each: for no difference to the last colour, and for no more of it.
    let codes = [&[0x00, 1][..], &[0; 16], &[0x10, 1], &[0; 16]].concat();
    [
        &[0xFF, 0xD8],
        &piece(0xDB, &[&[0][..], &[1; 64]].concat())[..],
        mark,
        &piece(0xC0, &[8, above, below, left, right, 1, 1, 0x11, 0])[1..],
        &piece(0xC4, &codes),
        &piece(0xDA, &[1, 1, 0x00, 0, 63, 0]),
        &[0; 64],
        end,
        &[0xFF, 0xD9],
    ]
    .concat()
}

/// The beginning of a JPEG 2000: its size, that of its tiles, and how often it was halved.
fn jpeg_2000(side: u32, tile: u32, halves: u8) -> Vec<u8> {
    let mut all = vec![0xFF, 0x4F, 0xFF, 0x51, 0, 41, 0, 0];
    for number in [side, side, 0, 0, tile, tile, 0, 0] {
        all.extend(number.to_be_bytes());
    }
    all.extend([0, 1, 7, 1, 1]);
    all.extend([0xFF, 0x52, 0, 12, 0, 0, 0, 1, 0, halves, 4, 4, 0, 1]);
    all.extend([0xFF, 0x5C, 0, 4 + 3 * halves, 0x40]);
    all.extend(vec![0x40; 1 + 3 * usize::from(halves)]);
    // The first of its tiles, with nothing in it.
    all.extend([0xFF, 0x90, 0, 10, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0x93, 0xFF, 0xD9]);
    all
}

/// The same with a small one before it, in a box that nobody reads.
fn boxed_jpeg_2000(side: u32) -> Vec<u8> {
    let of = |kind: &[u8], inside: &[u8]| [&(inside.len() as u32 + 8).to_be_bytes()[..], kind, inside].concat();
    let size = [&side.to_be_bytes()[..], &side.to_be_bytes(), &[0, 1, 7, 7, 0, 0]].concat();
    let header = [of(b"ihdr", &size), of(b"colr", &[1, 0, 0, 0, 0, 0, 17])].concat();
    [
        of(b"jP  ", &[0x0D, 0x0A, 0x87, 0x0A]),
        of(b"ftyp", b"jp2 \0\0\0\0jp2 "),
        of(b"jp2h", &header),
        of(b"free", &jpeg_2000(8, 8, 0)),
        of(b"jp2c", &jpeg_2000(side, side, 0)),
    ]
    .concat()
}

/// A piece of a JBIG2. Without a length it ends where it says so itself.
fn segment(number: u32, kind: u8, inside: &[u8], has_length: bool) -> Vec<u8> {
    let length = if has_length { inside.len() as u32 } else { u32::MAX };
    [&number.to_be_bytes()[..], &[kind, 0, 1], &length.to_be_bytes(), inside].concat()
}

/// Two sides and what comes after them, which is nothing.
fn sides(width: u32, height: u32, rest: usize) -> Vec<u8> {
    [&width.to_be_bytes()[..], &height.to_be_bytes(), &vec![0; rest]].concat()
}

#[test]
fn pictures_that_hide_how_large_they_are() {
    const LARGE: u32 = 60_000;
    const OPEN: u32 = u32::MAX;
    let gray = "/ColorSpace /DeviceGray /BitsPerComponent 8";
    let shown = |filter: &str, side: u32, data: &[u8]| {
        let mut paper = Paper::new(64.0, 64.0, PICTURE);
        paper.stream(&format!("/Type /XObject /Subtype /Image /Width {side} /Height {side} {gray} /Filter {filter}"), data);
        let sheet = drawn(paper.finish("64 0 0 64 0 0 cm /Picture Do"), 1.0).0.unwrap();
        assert!(sheet.not_shown <= 1, "{filter}: {}", sheet.not_shown);
        sheet.not_shown == 0
    };

    let fax = |parameters: &str| {
        let mut paper = Paper::new(64.0, 64.0, PICTURE);
        let entries = "/Type /XObject /Subtype /Image /Width 1 /Height 1000000 /BitsPerComponent 1 /ColorSpace /DeviceGray";
        paper.stream(&format!("{entries} /Filter /CCITTFaxDecode {parameters}"), vec![0x55; 1000]);
        drawn(paper.finish("64 0 0 64 0 0 cm /Picture Do"), 1.0).0.unwrap().not_shown
    };
    assert_eq!((fax(""), fax("/DecodeParms << /Columns 65000 >>"), fax("/DecodeParms << /Columns 1 >>")), (1, 1, 0));

    let (small, large) = ((64, 64), (LARGE as u16, LARGE as u16));
    let height = [0xFF, 0xDC, 0, 4, 0xF0, 0];
    assert!(shown("/DCTDecode", 64, &jpeg(&[0xFF], small, &[])));
    // This one is cut to what the document says.
    assert!(shown("/DCTDecode", 64, &jpeg(&[0xFF], large, &[])));
    assert!(!shown("/DCTDecode", 64, &jpeg(&[0xFF, 0], large, &[])));
    assert!(!shown("/DCTDecode", 64, &jpeg(&[0xFF], (large.0, 0), &height)));

    assert!(shown("/JPXDecode", 64, &jpeg_2000(64, 64, 3)));
    assert!(shown("/JPXDecode", 64, &boxed_jpeg_2000(64)));
    assert!(!shown("/JPXDecode", 64, &jpeg_2000(LARGE, LARGE, 0)));
    assert!(!shown("/JPXDecode", 64, &boxed_jpeg_2000(LARGE)));
    // Small when it has been halved, but every tile of it is written down.
    assert!(!shown("/JPXDecode", 64, &jpeg_2000(1 << 24, 1 << 12, 20)));
    assert!(!shown("/JPXDecode", 64, &jpeg_2000(1 << 20, 1 << 12, 14)));

    let page = |number: u32, width: u32, height: u32| segment(number, 48, &sides(width, height, 11), true);
    let end = |last: u32| segment(9, 50, &last.to_be_bytes(), true);
    let region = |width: u32, height: u32| segment(3, 36, &sides(width, height, 26), true);
    // Two bytes that mean the end are among its places, and then they are the end.
    let open = segment(2, 38, &[&sides(8, 8, 10)[..], &[0xFF, 0xAC, 0, 0, 0, 0, 0, 0], &[0, 0xFF, 0xAC, 0, 0, 0, 8]].concat(), false);
    for (is_shown, pieces) in [
        (true, vec![page(1, 64, 64)]),
        (true, vec![page(1, 64, OPEN), end(63)]),
        (true, vec![page(1, 64, 64), open.clone(), end(63)]),
        (false, vec![page(1, LARGE, LARGE)]),
        (false, vec![page(1, 64, 64), page(0, LARGE, LARGE)]),
        (false, vec![page(1, LARGE, OPEN), end(LARGE)]),
        (false, vec![page(1, 64, 64), region(LARGE, LARGE)]),
        (false, vec![page(1, 64, 64), open, page(0, LARGE, LARGE)]),
    ] {
        assert_eq!(shown("/JBIG2Decode", 64, &pieces.concat()), is_shown, "{pieces:?}");
    }
}

#[test]
fn there_is_too_little_memory_for_a_line() {
    for (part, count) in [("5 5 l 495 480 l ", 2_000), ("400 900 -300 -200 250 250 c ", 300)] {
        for way in ["", "1 J 1 j", "[40 40] 0 d", "1 J 60 w"] {
            let file = || Paper::new(500.0, 500.0, "").finish(format!("q {way} 0 0 m {}S Q", part.repeat(count)));
            with_less_and_less(&format!("{count} times {part} {way}"), &file, 1.0);
        }
    }
}

#[test]
fn colours_that_take_for_ever_to_work_out() {
    // A colour out of sixteen inks, which lies between two samples of each: that would be
    // 65,536 of them for every pixel.
    let begin = Instant::now();
    const SIDE: usize = 256;
    let inks = "/Ink ".repeat(16);
    let mut paper = Paper::new(256.0, 256.0, PICTURE);
    let mut pixels = vec![0x40; SIDE * SIDE * 16];
    for (index, pixel) in pixels.as_chunks_mut::<16>().0.iter_mut().enumerate() {
        pixel[0] = index as u8;
        pixel[1] = (index >> 8) as u8;
        pixel[15] = if index % SIDE < SIDE / 2 { 0x20 } else { 0xE0 };
    }
    paper.stream(
        &format!("/Type /XObject /Subtype /Image /Width {SIDE} /Height {SIDE} /BitsPerComponent 8 /ColorSpace [/DeviceN [{inks}] /DeviceGray 5 0 R]"),
        pixels,
    );
    // It is white where there is more than the half of the last ink.
    let samples = [vec![0; 1 << 15], vec![0xFF; 1 << 15]].concat();
    let sides = "2 ".repeat(16);
    paper.stream(&format!("/FunctionType 0 /Domain [{}] /Range [0 1] /Size [{sides}] /BitsPerSample 8", "0 1 ".repeat(16)), samples);
    let sheet = drawn(paper.finish("256 0 0 256 0 0 cm /Picture Do"), 1.0).0.unwrap();
    let half = |colour: u32| sheet.pixels.iter().filter(|pixel| **pixel == colour).count();
    assert_eq!((sheet.not_shown, half(0xFF00_0000), half(0xFFFF_FFFF)), (0, SIDE * SIDE / 2, SIDE * SIDE / 2));

    // A formula of a million steps for each place of a gradient.
    let mut paper = Paper::new(256.0, 256.0, "/Resources << /Shading << /S << /ShadingType 1 /ColorSpace /DeviceGray /Domain [0 256 0 256] /Function 4 0 R >> >> >>");
    paper.stream("/FunctionType 4 /Domain [0 256 0 256] /Range [0 1]", format!("{{ pop 256 div {} }}", "dup sin add ".repeat(350_000)));
    assert_eq!(drawn(paper.finish("/S sh"), 1.0).0.unwrap().not_shown, 1);
    assert!(begin.elapsed() < Duration::from_secs(20), "{:?}", begin.elapsed());
}

#[test]
fn masks_and_tiles_that_are_many_and_large() {
    // All of them together would need two gigabytes in this scale. They are kept only as long
    // as nothing else needs the memory.
    const MANY: usize = 30;
    let page = |kind: &str, entry: &dyn Fn(usize) -> String| {
        let all: String = (0..MANY).map(|index| format!("/N{index} {} ", entry(4 + index))).collect();
        Paper::new(1000.0, 1000.0, &format!("/Resources << /{kind} << {all} >> >>"))
    };
    let mut masks = page("ExtGState", &|object| format!("<< /SMask << /S /Alpha /G {object} 0 R >> >>"));
    let mut tiles = page("Pattern", &|object| format!("{object} 0 R"));
    let (mut masked, mut tiled) = (String::new(), String::from("/Pattern cs "));
    for index in 0..MANY {
        masks.stream("/Type /XObject /Subtype /Form /BBox [0 0 1000 1000] /Group << /S /Transparency >>", "0 0 1000 1000 re f");
        let side = 900 + index;
        tiles.stream(
            &format!("/PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 {side} {side}] /XStep {side} /YStep {side} /Resources << >>"),
            "1 0 0 rg 0 0 1000 1000 re f",
        );
        write!(masked, "/N{index} gs 1 0 0 rg {} 0 20 1000 re f ", 20 * index).unwrap();
        write!(tiled, "/N{index} scn {} 0 20 1000 re f ", 20 * index).unwrap();
    }
    for (file, what) in [(masks.finish(masked), "masks"), (tiles.finish(tiled), "tiles")] {
        let (sheet, most) = drawn(file, 4.0);
        let sheet = sheet.unwrap_or_else(|error| panic!("{what}: {error}"));
        assert_eq!(sheet.not_shown, 0, "{what}");
        assert_eq!(sheet.pixels.iter().filter(|pixel| **pixel == 0xFFFF_0000).count(), 4 * 20 * MANY * 4000, "{what}");
        assert!(most < (64 + 256 + 8) * MIB, "{what}: {} MiB", most / MIB);
    }
}

#[test]
fn a_line_of_very_many_large_letters() {
    // More than there is room for among the letters that are kept, and all of them are wanted
    // at the same time.
    let letters: String = (0..2500_u32)
        .map(|index| format!("<{:02x}> {} ", 48 + index % 75, index * index % 101))
        .collect();
    let font = "/Resources << /Font << /Text << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >>";
    let file = Paper::new(300.0, 300.0, font).finish(format!("BT 0.9 0.4 -0.4 0.9 50 50 Tm /Text 120 Tf [{letters}] TJ ET 1 0 0 rg 0 0 1 1 re f"));
    let (sheet, most) = drawn(file, 1.0);
    let sheet = sheet.unwrap();
    assert_eq!((sheet.not_shown, sheet.pixels[299 * 300]), (0, 0xFFFF_0000));
    assert!(most < 40 * MIB, "{} MiB", most / MIB);
}

#[test]
fn tiles_and_dashes_without_number() {
    let pattern = |entries: &str| format!("/PatternType 1 /PaintType 1 /TilingType 1 /Resources << >> {entries}");
    for entries in [
        // A tile of nearly nothing, over and over; one that is far larger than its step;
        // one as large as a country; and steps of all kinds.
        "/BBox [0 0 1 1] /XStep 0.00001 /YStep 0.00001",
        "/BBox [0 0 1000 1000] /XStep 0.01 /YStep 0.01",
        "/BBox [0 0 1e9 1e9] /XStep 1e9 /YStep 1e9",
        "/BBox [-1e9 -1e9 1e9 1e9] /XStep 1 /YStep 1",
        "/BBox [0 0 10 10] /XStep 0 /YStep 0",
        "/BBox [0 0 10 10] /XStep -10 /YStep 1e30",
        "/BBox [0 0 0 0] /XStep 10 /YStep 10",
        "/BBox [10 10 0 0] /XStep 10 /YStep 10",
        "/BBox [0 0 10 10] /XStep 10 /YStep 10 /Matrix [0 0 0 0 0 0]",
        "/BBox [0 0 10 10] /XStep 10 /YStep 10 /Matrix [1e-9 0 0 1e-9 0 0]",
        "/BBox [0 0 10 10] /XStep 10 /YStep 10 /Matrix [1e9 0 0 1e9 0 0]",
        "/BBox [0 0 10 10] /XStep 10 /YStep 10 /Matrix [1 1 1 1 0 0]",
        "/BBox [0 0 1e-30 1e30] /XStep 1e-30 /YStep 1e30",
    ] {
        let mut paper = Paper::new(500.0, 500.0, "/Resources << /Pattern << /Tiles 4 0 R >> >>");
        paper.stream(&pattern(entries), "1 0 0 rg 0 0 5 5 re f");
        let (sheet, most) = drawn(paper.finish("/Pattern cs /Tiles scn 0 0 500 500 re f 0 0 1 rg 0 0 1 1 re f"), 1.0);
        let sheet = sheet.unwrap();
        assert_eq!(sheet.pixels[499 * 500], 0xFF00_00FF, "{entries}");
        assert!(most < 40 * MIB, "{entries}: {most}");
    }

    for dashes in ["[1e-7 1e-7] 0 d", "[1e-3] 1e30 d", "[1e30 1e-30] -1e30 d", "[0 0 0 1e-4] 0 d", "[1 -1] 0 d", "[0.02] 0 d"] {
        for line in ["0 10 m 500 10 l S", "-1e9 10 m 1e9 10 l S", "0 0 500 500 re S", "0 0 m 1e30 0 -1e30 500 500 500 c S"] {
            let (sheet, most) = drawn(Paper::new(500.0, 500.0, "").finish(format!("{dashes} {line} [] 0 d {line}")), 1.0);
            assert!(sheet.is_ok());
            assert!(most < 80 * MIB, "{dashes} {line}: {most}");
        }
    }
}

#[test]
fn numbers_as_large_as_they_get() {
    let mut numbers = vec!["0", "1", "-1", "0.5", "1e5", "-32768", "8191.99", "1e9", "-1e9", "1e19", "-3e38", "3e38", "1e-38", "250.1"];
    numbers.reverse();
    // All kinds of outlines with numbers of all kinds, after a matrix of the same ones.
    let mut dice = 1_usize;
    let mut number = || {
        dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
        numbers[(dice >> 8) % numbers.len()]
    };
    let mut content = String::new();
    for round in 0..3000 {
        let mut put = |count: usize, operator: &str| {
            for _ in 0..count {
                write!(content, "{} ", number()).unwrap();
            }
            content.push_str(operator);
            content.push(' ');
        };
        content_round(round, &mut put);
        if round % 100 == 99 {
            let (sheet, _) = drawn(Paper::new(500.0, 500.0, "").finish(&content), 1.0);
            assert!(sheet.is_ok(), "{round}");
            content.clear();
        }
    }
}

#[test]
fn outlines_of_very_many_lines() {
    // Packed, a file has to say very little for it. What is too much is left out, and
    // counted; the rest of the page is there.
    let few = [("0 0 l 500 500 l ", 2_000), ("9 10 -4 10 5 10 c ", 10_000)];
    let many = [("0 0 l 500 500 l ", 300_000), ("900 1000 -400 1000 500 10 c ", 60_000)];
    for (outlines, not_shown) in [(few, 0), (many, 1)] {
        for (lines, count) in outlines {
            for operator in ["f", "S", "W n 0 0 500 500 re f", "[5 3] 0 d 0.1 w S"] {
                let content = format!("q 0 0 m {}{operator} Q 1 0 0 rg 0 0 1 1 re f", lines.repeat(count));
                let (sheet, most) = drawn(Paper::new(500.0, 500.0, "").finish(content), 2.0);
                let sheet = sheet.unwrap();
                assert_eq!(sheet.not_shown, not_shown, "{count} times {lines}{operator}");
                assert_eq!(sheet.pixels[999 * 1000], 0xFFFF0000, "{count} times {lines}{operator}");
                assert!(most < 300 * MIB, "{count} times {lines}{operator}: {} MiB", most / MIB);
            }
        }
    }
}

fn content_round(round: usize, put: &mut impl FnMut(usize, &str)) {
    put(0, "q");
    if round.is_multiple_of(3) {
        put(6, "cm");
    }
    put(1, "w");
    put(1, "M");
    if round.is_multiple_of(5) {
        put(2, "re W n");
    }
    put(2, "m");
    match round % 4 {
        0 => put(2, "l"),
        1 => put(6, "c"),
        2 => put(4, "v"),
        _ => put(4, "re"),
    }
    put(6, "c");
    put(2, "l");
    put(0, ["f", "S", "B*", "b", "s"][round % 5]);
    put(0, "Q");
}

/// The longest stream a sample has under that name, unpacked.
fn stream(name: &str, key: &[u8]) -> Vec<u8> {
    let pdf = Pdf::new(sample(name)).unwrap();
    let streams = pdf.objects().into_iter().filter_map(|object| {
        let Object::Dict(dict) = object else { return None };
        Some(dict.get::<Stream<'_>>(key)?.decoded_data().ok()?.to_vec())
    });
    streams.max_by_key(Vec::len).unwrap()
}

/// A page with letters of a font that has this program.
fn with_font(key: &str, program: &[u8], font: &str, about: &str) -> Vec<u8> {
    let mut paper = Paper::new(300.0, 100.0, "/Resources << /Font << /Text 6 0 R >> >>");
    paper.stream("/Subtype /Type1C", program);
    paper.object(&format!("<< /Type /FontDescriptor /FontName /Text /Flags 32 /FontBBox [0 0 1000 1000] /{key} 4 0 R {about} >>"));
    paper.object(&format!("<< /Type /Font /BaseFont /Text /FontDescriptor 5 0 R {font} >>"));
    paper.finish("BT /Text 30 Tf 10 50 Td (Letters eiha) Tj 0 -30 Td <00010002000300480049> Tj 2 Tr (Letters) Tj ET 1 0 0 rg 0 0 1 1 re f")
}

const SIMPLE: &str = "/Subtype /TrueType /FirstChar 32 /LastChar 34 /Widths [300 300 300] /Encoding /WinAnsiEncoding";

/// Text beside a red pixel. The text may be anything, but the pixel is to be there.
fn text_is_no_trouble(file: Vec<u8>, what: &str) -> Sheet {
    let (sheet, most) = drawn(file, 1.0);
    let sheet = sheet.unwrap_or_else(|error| panic!("{what}: {error}"));
    assert_eq!(sheet.pixels[99 * 300], 0xFFFF_0000, "{what}");
    assert!(most < 64 * MIB, "{what}: {most}");
    sheet
}

#[test]
fn fonts_that_are_not_what_they_say() {
    let true_type = stream("downwards.pdf", b"FontFile2");
    let type_1 = stream("fonts-inside.pdf", b"FontFile");
    let compact = stream("fonts-inside.pdf", b"FontFile3");
    for (program, name) in [(&true_type, "TrueType"), (&type_1, "Type 1"), (&compact, "CFF"), (&vec![0; 5000], "zeros"), (&vec![], "nothing")] {
        for key in ["FontFile", "FontFile2", "FontFile3"] {
            for kind in ["/Subtype /Type1", "/Subtype /TrueType", "/Subtype /MMType1", "/Subtype /Type3", "/Subtype /No", ""] {
                text_is_no_trouble(with_font(key, program, kind, ""), &format!("{name} as {key}, {kind}"));
            }
        }
    }
    // It is told that the letters are others, but there are letters.
    let sheet = text_is_no_trouble(with_font("FontFile2", &[0; 100], SIMPLE, ""), "zeros");
    assert!(sheet.pixels.iter().filter(|pixel| **pixel == 0xFF00_0000).count() > 100);
}

#[test]
fn fonts_with_damage() {
    let mut dice = 7_usize;
    let mut below = |end: usize| {
        dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
        (dice >> 8) % end
    };
    for (name, inner, key, kind) in [
        ("downwards.pdf", "FontFile2", "FontFile2", SIMPLE),
        ("fonts-inside.pdf", "FontFile", "FontFile", "/Subtype /Type1"),
        ("fonts-inside.pdf", "FontFile3", "FontFile3", "/Subtype /Type1"),
    ] {
        let program = stream(name, inner.as_bytes());
        for round in 0..150 {
            let mut program = program.clone();
            if round % 3 == 0 {
                program.truncate(below(program.len()));
            }
            for _ in 0..below(12) {
                // Most of what can go wrong is said at the beginning, where the tables are.
                let near = if below(2) == 0 { 400 } else { program.len() };
                let at = below(near.min(program.len()).max(1));
                let with = [0, 0xFF, 0x7F, 0x80, below(256) as u8][below(5)];
                program.iter_mut().skip(at).take(1 + below(4)).for_each(|byte| *byte = with);
            }
            text_is_no_trouble(with_font(key, &program, kind, ""), &format!("{name} {inner}, damage {round}"));
        }
    }
}

#[test]
fn fonts_that_lie_about_their_letters() {
    let program = stream("downwards.pdf", b"FontFile2");
    for font in [
        "/Subtype /TrueType /FirstChar 32 /LastChar 4294967295 /Widths [300]",
        "/Subtype /TrueType /FirstChar -5 /LastChar -10 /Widths []",
        "/Subtype /TrueType /FirstChar 2147483647 /LastChar 0 /Widths [1 2 3]",
        "/Subtype /TrueType /FirstChar 60 /LastChar 128 /Widths [-1e30 1e30 0 1e-30 (x) /y null]",
        "/Subtype /TrueType /FirstChar 0 /LastChar 255 /Widths 5 0 R /Encoding 6 0 R",
        "/Subtype /TrueType /Encoding << /BaseEncoding /No /Differences [1000000 /a -5 /b /c 255 /d /e /f /g] >>",
        "/Subtype /Type3 /FontMatrix [0 0 0 0 0 0] /CharProcs << /a 4 0 R >> /Encoding << /Differences [97 /a] >>",
        "/Subtype /Type3 /FontMatrix [1e30 0 0 1e30 0 0] /CharProcs << /a 4 0 R /e 6 0 R >> /Encoding << /Differences [97 /a 101 /e] >>",
        "/Subtype /Type0 /Encoding /Identity-H /DescendantFonts [6 0 R]",
        "/Subtype /Type0 /Encoding /Identity-H /DescendantFonts []",
    ] {
        text_is_no_trouble(with_font("FontFile2", &program, font, ""), font);
    }

    // The fonts with many letters: ranges of all sizes, for the widths and for which
    // letter is meant.
    let inner = |more: &str| format!("/Subtype /CIDFontType2 /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> {more}");
    for more in [
        "/W [0 4294967295 500]",
        "/W [0 2147483647 500 5 1 3 7 [1 2 3] 9]",
        "/W [1 [1e30 -1e30] 65535 [7]] /DW 1e30",
        "/W2 [0 65535 -1000 500 880 0 [1 2 3 4 5]] /DW2 [1e30 1e30]",
        "/W [6 0 R] /W2 [6 0 R 6 0 R]",
        "/CIDToGIDMap 4 0 R",
        "/CIDToGIDMap 6 0 R",
    ] {
        for way in ["Identity-H", "Identity-V", "No-Such-Way", "UniJIS-UTF16-H"] {
            let mut paper = Paper::new(300.0, 100.0, "/Resources << /Font << /Text 7 0 R >> >>");
            paper.stream("", &program);
            paper.object("<< /Type /FontDescriptor /FontName /Text /Flags 4 /FontFile2 4 0 R >>");
            paper.object(&format!("<< /Type /Font /BaseFont /Text /FontDescriptor 5 0 R {} >>", inner(more)));
            paper.object(&format!("<< /Type /Font /Subtype /Type0 /BaseFont /Text /Encoding /{way} /DescendantFonts [6 0 R] >>"));
            let file = paper.finish("BT /Text 30 Tf 10 50 Td <00010002000300480049FFFF> Tj ET 1 0 0 rg 0 0 1 1 re f");
            text_is_no_trouble(file, &format!("{more}, {way}"));
        }
    }
}

#[test]
fn tables_of_letters_without_end() {
    let program = stream("downwards.pdf", b"FontFile2");
    let wide = "<00000000> <FFFFFFFF>";
    for table in [
        format!("1 begincodespacerange {wide} endcodespacerange 1 begincidrange {wide} 0 endcidrange"),
        format!("1 begincodespacerange <00> <FF> endcodespacerange 1 begincidrange {wide} 4294967295 endcidrange 1 beginbfrange {wide} <0041> endbfrange"),
        "1 begincodespacerange <0000> <FFFF> endcodespacerange 1 begincidrange <FFFF> <0000> 5 endcidrange 1 begincidchar <01> 99999999999 endcidchar".into(),
        "4294967295 begincidrange 4294967295 begincodespacerange endcidrange".into(),
        "/6 usecmap 7 0 R usecmap".into(),
    ] {
        let mut paper = Paper::new(300.0, 100.0, "/Resources << /Font << /Text 8 0 R >> >>");
        paper.stream("", &program);
        paper.object("<< /Type /FontDescriptor /FontName /Text /Flags 4 /FontFile2 4 0 R >>");
        paper.object("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Text /CIDSystemInfo << /Registry (A) /Ordering (B) /Supplement 0 >> /FontDescriptor 5 0 R >>");
        paper.stream("/Type /CMap /CMapName /Own /UseCMap 7 0 R", &table);
        paper.object("<< /Type /Font /Subtype /Type0 /BaseFont /Text /Encoding 7 0 R /ToUnicode 7 0 R /DescendantFonts [6 0 R] >>");
        let file = paper.finish("BT /Text 30 Tf 10 50 Td <00010002000300480049FFFF> Tj ET 1 0 0 rg 0 0 1 1 re f");
        text_is_no_trouble(file, &table);
    }
}

/// Everything that can be in itself, many times deeper than it has to be. The name says
/// what it is.
fn deep_things() -> Vec<(&'static str, Vec<u8>)> {
    const DEEP: usize = 2000;
    let page = |resources: &str| Paper::new(100.0, 100.0, &format!("/Resources << {resources} >>"));
    // The next one in line. The last one is in the first one again.
    let next = |index: usize| 4 + (index + 1) % DEEP;
    let mut all = Vec::new();

    for (name, group) in [("forms", ""), ("groups", "/Group << /S /Transparency /I true >>")] {
        let mut paper = page("/XObject << /X 4 0 R >>");
        for index in 0..DEEP {
            let resources = format!("/Resources << /XObject << /X {} 0 R >> /ExtGState << /Half << /ca 0.5 >> >> >>", next(index));
            paper.stream(&format!("/Type /XObject /Subtype /Form /BBox [0 0 100 100] {group} {resources}"), "q /Half gs 0 0 50 50 re W n /X Do Q");
        }
        all.push((name, paper.finish("/X Do")));
    }

    let mut paper = page("/Pattern << /P 4 0 R >>");
    for index in 0..DEEP {
        let resources = format!("/Resources << /Pattern << /P {} 0 R >> >>", next(index));
        paper.stream(
            &format!("/PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 50 50] /XStep 50 /YStep 50 {resources}"),
            "/Pattern cs /P scn 0 0 40 40 re f",
        );
    }
    all.push(("tiles", paper.finish("/Pattern cs /P scn 0 0 100 100 re f")));

    let mut paper = page("/ExtGState << /G << /SMask << /S /Alpha /G 4 0 R >> >> >>");
    for index in 0..DEEP {
        let resources = format!("/Resources << /ExtGState << /G << /SMask << /S /Luminosity /G {} 0 R >> >> >> >>", next(index));
        paper.stream(&format!("/Type /XObject /Subtype /Form /BBox [0 0 100 100] /Group << /S /Transparency /CS /DeviceGray >> {resources}"), "1 g /G gs 0 0 50 50 re f");
    }
    all.push(("masks", paper.finish("/G gs 0 0 100 100 re f")));

    let mut paper = page("/Font << /F 4 0 R >>");
    for index in (0..DEEP).step_by(2) {
        paper.object(&format!(
            "<< /Type /Font /Subtype /Type3 /FontBBox [0 0 1 1] /FontMatrix [1 0 0 1 0 0] /FirstChar 97 /LastChar 97 /Widths [1] \
             /Encoding << /Differences [97 /a] >> /Resources << /Font << /F {} 0 R >> >> /CharProcs << /a {} 0 R >> >>",
            next(index + 1),
            5 + index
        ));
        paper.stream("", "1 0 d0 BT /F 1 Tf (a) Tj ET");
    }
    all.push(("letters", paper.finish("BT /F 90 Tf (a) Tj ET")));

    // In the instructions, in an object, and what is written in other ones.
    let brackets = format!("{} {}", "[".repeat(100_000), "]".repeat(100_000));
    all.push(("lists", page("").finish(format!("{brackets} TJ 0 0 10 10 re f"))));
    let dictionaries = format!("{} 1 {}", "<< /A ".repeat(100_000), ">>".repeat(100_000));
    all.push(("dictionaries", page("").finish(format!("/P {dictionaries} BDC 0 0 10 10 re f EMC"))));
    let mut paper = page("/XObject << /X 4 0 R >>");
    paper.object(&brackets);
    all.push(("an object", paper.finish("/X Do 0 0 10 10 re f")));

    let shading = |function: usize| format!("/Shading << /S << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 100 0] /Function {function} 0 R >> >>");
    let mut paper = page(&shading(4));
    for index in 0..DEEP {
        paper.object(&format!("<< /FunctionType 3 /Domain [0 1] /Bounds [] /Encode [0 1] /Functions [{} 0 R] >>", next(index)));
    }
    all.push(("functions", paper.finish("/S sh")));
    let mut paper = page(&shading(4));
    let program = format!("{{ {} 0 {} }}", "{".repeat(50_000), "} if".repeat(50_000));
    paper.stream("/FunctionType 4 /Domain [0 1] /Range [0 1 0 1 0 1]", program);
    all.push(("a function with a program", paper.finish("/S sh")));

    for (name, space) in [("indexed colours", "[/Indexed @ 1 <0000>]"), ("inks", "[/Separation /Ink @ 5 0 R]"), ("colours of a pattern", "[/Pattern @]"), ("profiles", "[/ICCBased 5 0 R]")] {
        let mut paper = page("/ColorSpace << /C 4 0 R >>");
        for index in 0..DEEP {
            paper.object(&space.replace('@', &format!("{} 0 R", next(index))));
        }
        all.push((name, paper.finish("/C cs 0 0 50 50 re f")));
    }

    let mut paper = Paper::new(100.0, 100.0, "/Resources << /Properties << /P << /Type /OCMD /VE 4 0 R >> >> >>");
    for index in 0..DEEP {
        paper.object(&format!("[/Not {} 0 R]", next(index)));
    }
    all.push(("layers", paper.finish("/OC /P BDC 0 0 50 50 re f EMC")));
    all
}

#[test]
fn a_small_stack_is_enough() {
    for (name, file) in deep_things() {
        println!("{name}");
        let draw = move || drawn(file, 1.0).0.map(|sheet| sheet.pixels.len());
        let thread = std::thread::Builder::new().stack_size(STACK_BYTES).spawn(draw).unwrap();
        let sheet = thread.join().unwrap();
        assert!(matches!(sheet, Ok(10_000) | Err(PageError::NoMemory)), "{name}: {sheet:?}");
    }
}
