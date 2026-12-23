//! The documents in `samples`, held against what another program shows of them. It
//! does not draw every edge and every letter like we do, so what is compared is how
//! much alike they are: over the whole page, and in the squares of eight by eight
//! pixels, where a thing that is missing or in the wrong place cannot hide.
//!
//! Every page was looked at beside its picture before its numbers were written
//! here. When one of them fails, both are put into a folder to be looked at again.

use std::fs;
use std::path::PathBuf;

use duffos_picture::{Picture, Size, decode};
use pdf::hayro_syntax::Pdf;
use pdf::{Cache, Sheet, draw};

const SQUARE: usize = 8;

/// The name; how far a colour of a pixel may be from the picture on average, in
/// hundredths of a step out of 255; and how far in the worst square, in steps. That is a
/// little more than it is. `colours`, `packed-pictures` and `reportlab-drawing` are far
/// off because of the four inks, which are worked out in the simplest way.
const PAGES: [(&str, u64, u64); 32] = [
    ("blend-modes", 227, 20),
    ("blend-modes-in-groups", 68, 7),
    ("chrome-article", 360, 28),
    ("chrome-boxes", 140, 32),
    ("chrome-letters", 393, 33),
    ("chrome-picture", 380, 34),
    ("colours", 941, 118),
    ("downwards", 190, 14),
    ("drawn-letters", 178, 23),
    ("fonts-inside", 64, 13),
    ("gradients", 296, 37),
    ("gradients-as-paint", 89, 50),
    ("groups", 33, 11),
    ("kinds-of-pictures", 803, 51),
    ("layers", 5, 3),
    ("lines", 143, 34),
    ("locked", 58, 9),
    ("locked-long-ago", 58, 9),
    ("masks", 65, 7),
    ("objects-packed-together", 126, 8),
    ("office-drawing", 51, 5),
    ("office-letter", 764, 23),
    ("packed-pictures", 1109, 95),
    ("pictures-in-other-sizes", 946, 44),
    ("reportlab-drawing", 377, 53),
    ("reportlab-fonts", 525, 13),
    ("reportlab-form", 39, 14),
    ("reportlab-report", 133, 13),
    ("reportlab-truetype", 193, 11),
    ("text-modes", 192, 11),
    ("tiles", 243, 17),
    ("turned-page", 95, 19),
];

fn sample(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples").join(name);
    fs::read(path).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn page(name: &str, scale: f64) -> Sheet {
    let pdf = Pdf::new(sample(&format!("{name}.pdf"))).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    draw(&pdf.pages()[0], scale, &Cache::new(), &|| false).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The mean over all colours in hundredths, and the worst square.
fn difference(ours: &Sheet, theirs: &Picture) -> (u64, u64) {
    let colours = |pixel: u32| pixel.to_be_bytes().map(i64::from);
    let (width, height) = (ours.width as usize, ours.height as usize);
    let (mut sum, mut worst) = (0, 0);
    for top in (0..height).step_by(SQUARE) {
        for left in (0..width).step_by(SQUARE) {
            // Of a square it matters which colour it has altogether. An edge that is a
            // little further to one side changes that a little.
            let (mut together, mut pixels) = ([0; 4], 0);
            for y in top..(top + SQUARE).min(height) {
                for x in left..(left + SQUARE).min(width) {
                    let at = y * width + x;
                    let (ours, theirs) = (colours(ours.pixels[at]), colours(theirs.pixels[at]));
                    for colour in 1..4 {
                        let far = ours[colour] - theirs[colour];
                        together[colour] += far;
                        sum += far.unsigned_abs();
                    }
                    pixels += 1;
                }
            }
            worst = together.iter().map(|sum: &i64| sum.unsigned_abs() / pixels).fold(worst, u64::max);
        }
    }
    (sum * 100 / (3 * (width * height) as u64), worst)
}

fn ppm(width: u32, height: u32, pixels: &[u32]) -> Vec<u8> {
    let mut file = format!("P6\n{width} {height}\n255\n").into_bytes();
    file.extend(pixels.iter().flat_map(|pixel| pixel.to_be_bytes().into_iter().skip(1)));
    file
}

#[test]
fn pages_look_like_in_another_program() {
    let mut wrong = Vec::new();
    for (name, mean, square) in PAGES {
        let ours = page(name, 1.0);
        let theirs = decode(&sample(&format!("{name}.seen.png")), Size { width: 1000, height: 1000 }).unwrap();
        assert_eq!((ours.width, ours.height), (theirs.width, theirs.height), "{name}");
        assert_eq!(ours.not_shown, 0, "{name}");

        let found = difference(&ours, &theirs);
        println!("{name}: {} hundredths, {} in the worst square", found.0, found.1);
        if found.0 > mean || found.1 > square {
            let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
            fs::write(folder.join(format!("{name}.ppm")), ppm(ours.width, ours.height, &ours.pixels)).unwrap();
            fs::write(folder.join(format!("{name}.seen.ppm")), ppm(theirs.width, theirs.height, &theirs.pixels)).unwrap();
            wrong.push(format!("{name} {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "not as they were: {wrong:?}, see {}", env!("CARGO_TARGET_TMPDIR"));
}
