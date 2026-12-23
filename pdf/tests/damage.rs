//! Documents that are damaged, or lie: nothing in them may end the program or keep
//! it busy for ever. What is drawn of them is not the matter here.

use std::fmt::Write as _;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use pdf::hayro_syntax::Pdf;
use pdf::{Cache, draw};

/// Longer than this no page may take, whatever is on it. Whoever waits for it can
/// stop it, but not in the middle of a step.
const LONGEST: Duration = Duration::from_secs(20);

/// The numbers of Marsaglia: the same ones each time for the same beginning.
struct Dice(u64);

impl Dice {
    fn throw(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Any number below that one.
    fn below(&mut self, end: usize) -> usize {
        (self.throw() % end.max(1) as u64) as usize
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// Where words that begin after a space, a bracket or a line begin and end.
fn words(file: &[u8], is_word: impl Fn(&[u8]) -> bool) -> Vec<(usize, usize)> {
    let ends = |byte: u8| byte.is_ascii_whitespace() || b"[]<>()".contains(&byte);
    let mut words = Vec::new();
    let mut begin = 0;
    for (at, byte) in file.iter().enumerate() {
        let is_end = ends(*byte);
        if is_end || *byte == b'/' {
            if begin < at && at - begin < 40 && is_word(&file[begin..at]) {
                words.push((begin, at));
            }
            begin = if is_end { at + 1 } else { at };
        }
    }
    words
}

const LIES: [&str; 20] = [
    "0", "1", "-1", "2", "0.00001", "-0.5", "255", "256", "4096", "65535", "65536", "100000", "2147483647", "-2147483648",
    "4294967295", "4294967296", "1e9", "99999999999999999999999999999999999999999", "0.5", "(x)",
];

/// The file with some damage, another one for each number.
fn damaged(file: &[u8], number: u64) -> Vec<u8> {
    let mut dice = Dice(number.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    dice.throw();
    let mut file = file.to_vec();
    let put = |file: &mut Vec<u8>, (begin, end): (usize, usize), with: &[u8]| {
        // In the same place if there is room, so that the table of the objects is still right.
        let mut with = with.to_vec();
        with.resize(with.len().max(end - begin), b' ');
        file.splice(begin..end, with);
    };
    for _ in 0..1 + dice.below(3) {
        match dice.below(8) {
            0 => {
                let end = dice.below(file.len());
                file.truncate(end);
            }
            1 => {
                for _ in 0..1 + dice.below(20) {
                    let at = dice.below(file.len());
                    if let Some(byte) = file.get_mut(at) {
                        *byte ^= 1 << dice.below(8);
                    }
                }
            }
            2 => {
                let (from, length) = (dice.below(file.len()), dice.below(200));
                let piece = file[from..(from + length).min(file.len())].to_vec();
                let to = dice.below(file.len());
                file.splice(to..to, piece);
            }
            3 | 4 => {
                let numbers = words(&file, |word| word.iter().all(|byte| b"0123456789.-".contains(byte)));
                if !numbers.is_empty() {
                    for _ in 0..1 + dice.below(3) {
                        let place = dice.one_of(&numbers);
                        put(&mut file, place, dice.one_of(&LIES).as_bytes());
                    }
                }
            }
            5 => {
                let names = words(&file, |word| word.len() > 1 && word[0] == b'/');
                if !names.is_empty() {
                    let (place, (begin, end)) = (dice.one_of(&names), dice.one_of(&names));
                    let other = file[begin..end].to_vec();
                    put(&mut file, place, &other);
                }
            }
            6 => {
                // One object in the place of another one: what is in it can be in itself.
                let references: Vec<usize> =
                    file.windows(4).enumerate().filter(|(_, four)| four == b" 0 R").map(|(at, _)| at).collect();
                if !references.is_empty() {
                    let digits = |file: &[u8], end: usize| {
                        end - file[..end].iter().rev().take_while(|byte| byte.is_ascii_digit()).count()
                    };
                    let (to, from) = (dice.one_of(&references), dice.one_of(&references));
                    let other = file[digits(&file, from)..from].to_vec();
                    let begin = digits(&file, to);
                    file.splice(begin..to, other);
                }
            }
            _ => {
                let operators = words(&file, |word| word.len() < 4 && word.iter().all(u8::is_ascii_alphabetic));
                if !operators.is_empty() {
                    let (place, (begin, end)) = (dice.one_of(&operators), dice.one_of(&operators));
                    let other = file[begin..end].to_vec();
                    put(&mut file, place, &other);
                }
            }
        }
        if file.is_empty() {
            break;
        }
    }
    file
}

/// Draws the first page, if there is one, and says what went wrong with it.
fn trouble(file: Vec<u8>, scale: f64) -> Option<String> {
    let begin = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let Ok(pdf) = Pdf::new(file) else { return };
        for page in pdf.pages().iter().take(2) {
            // Most of them are small, but some are damaged where their size is.
            let _ = draw(page, scale, &Cache::new(), &|| begin.elapsed() > LONGEST / 4);
        }
    }));
    match result {
        Err(panic) => Some(panic.downcast_ref::<String>().map_or_else(|| "it fell".into(), Clone::clone)),
        Ok(()) if begin.elapsed() > LONGEST => Some(format!("it took {:?}", begin.elapsed())),
        Ok(()) => None,
    }
}

fn samples() -> Vec<(String, Vec<u8>)> {
    let folder = std::env::var_os("PDF_SAMPLES")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/samples"), PathBuf::from);
    let mut samples: Vec<(String, Vec<u8>)> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "pdf"))
        .map(|path| (path.file_stem().unwrap().to_string_lossy().into_owned(), fs::read(&path).unwrap()))
        .collect();
    samples.sort();
    assert!(!samples.is_empty());
    samples
}

fn damage_everything(numbers: std::ops::Range<u64>, scale: f64) {
    let mut wrong = String::new();
    for (name, file) in samples() {
        for number in numbers.clone() {
            // If the program ends altogether, this says with which file.
            if numbers.end - numbers.start > 1000 && number % 100 == 0 {
                eprintln!("{name} {number}");
            }
            if let Some(trouble) = trouble(damaged(&file, number), scale) {
                writeln!(wrong, "{name}, damage {number}: {trouble}").unwrap();
            }
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn damaged_documents() {
    damage_everything(1..21, 0.5);
}

/// The same with many more, which takes a quarter of an hour: `PDF_DAMAGE` may say from
/// which number to which, as `6000-20000`, and `PDF_SAMPLES` where other documents are.
#[test]
#[ignore = "takes a quarter of an hour"]
fn much_more_damaged_documents() {
    let numbers = std::env::var("PDF_DAMAGE").unwrap_or_default();
    let (from, to) = numbers.split_once('-').map_or((1000, 6000), |(from, to)| (from.parse().unwrap(), to.parse().unwrap()));
    damage_everything(from..to, 0.5);
}

#[test]
fn documents_that_end_too_early() {
    let mut wrong = String::new();
    for (name, file) in samples() {
        for part in 0..12 {
            if let Some(trouble) = trouble(file[..file.len() * part / 12].to_vec(), 0.25) {
                writeln!(wrong, "{name}, {part} of 12: {trouble}").unwrap();
            }
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}
