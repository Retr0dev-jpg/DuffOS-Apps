//! What is true of the library as a whole: that the headers and the functions are about the same things, and that
//! it says what the C library of a Linux says, where the tests run on one.

use std::collections::BTreeSet;

/// The headers, and the sources that have functions for C in them.
const HEADERS: [(&str, &str); 12] = [
    ("assert.h", include_str!("../include/assert.h")),
    ("ctype.h", include_str!("../include/ctype.h")),
    ("errno.h", include_str!("../include/errno.h")),
    ("locale.h", include_str!("../include/locale.h")),
    ("math.h", include_str!("../include/math.h")),
    ("setjmp.h", include_str!("../include/setjmp.h")),
    ("signal.h", include_str!("../include/signal.h")),
    ("stdio.h", include_str!("../include/stdio.h")),
    ("stdlib.h", include_str!("../include/stdlib.h")),
    ("string.h", include_str!("../include/string.h")),
    ("time.h", include_str!("../include/time.h")),
    ("unistd.h", include_str!("../include/unistd.h")),
];
const SOURCES: [&str; 17] = [
    include_str!("character.rs"),
    include_str!("ending.rs"),
    include_str!("error.rs"),
    include_str!("jump.rs"),
    include_str!("locale.rs"),
    include_str!("math.rs"),
    include_str!("memory.rs"),
    include_str!("number/mod.rs"),
    include_str!("number/read.rs"),
    include_str!("print.rs"),
    include_str!("random.rs"),
    include_str!("signal.rs"),
    include_str!("sort.rs"),
    include_str!("stdio.rs"),
    include_str!("text.rs"),
    include_str!("thread.rs"),
    include_str!("time.rs"),
];
/// These are in the SDK, because the compiler for Rust counts on them.
const IN_THE_SDK: [&str; 5] = ["memcmp", "memcpy", "memmove", "memset", "strlen"];

/// Without what stands between `/*` and `*/`, and without the lines for the preprocessor.
fn declarations(header: &str) -> String {
    let mut code = String::new();
    let mut rest = header;
    while let Some(start) = rest.find("/*") {
        code.push_str(&rest[..start]);
        rest = &rest[start + rest[start..].find("*/").expect("a comment that ends") + 2..];
    }
    code.push_str(rest);
    code.lines().filter(|line| !line.starts_with('#')).collect::<Vec<_>>().join("\n")
}

/// The functions that a header declares: the name in front of the first bracket of each.
fn declared(header: &str) -> BTreeSet<String> {
    let code = declarations(header);
    // Structures and the types of functions are no functions.
    let functions = code.split(';').map(str::trim).filter(|line| line.contains('(') && !line.starts_with("typedef"));
    functions
        .map(|line| {
            // `void (*signal(int number, ...` has a bracket in front of its name.
            let front = line.trim_start_matches(|c| c != '(');
            let start = if front.starts_with("(*") { line.find("(*").unwrap() + 2 } else { 0 };
            let end = start + line[start..].find('(').unwrap();
            line[start..end].rsplit([' ', '*', '\n']).next().unwrap().to_owned()
        })
        .collect()
}

/// The functions for C in a source: those that are made with a macro, and those that name themselves.
fn defined(source: &str) -> BTreeSet<String> {
    let code = source.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
    let mut names = BTreeSet::new();
    let mut is_inside = false;
    let mut next_is_one = false;
    for line in code.lines() {
        let ends = line == "}";
        is_inside = (is_inside || ["exported! {", "variadic! {", "with_a_list! {"].contains(&line)) && !ends;
        next_is_one |= line.starts_with("#[cfg_attr(not(test), unsafe(");
        let name = line.trim_start().split_once("fn ").filter(|(front, _)| !front.contains("//"));
        let name = name.and_then(|(_, rest)| rest.split_once('(')).map(|(name, _)| name);
        // In a macro with four blanks in front: a function in a function belongs to nobody else.
        if let Some(name) = name
            && (is_inside && line.starts_with("    fn ") || !is_inside && next_is_one)
        {
            names.insert(name.to_owned());
            next_is_one = false;
        }
    }
    names
}

/// The functions of `math.rs`, whose names stand in rows: `acos acosf acosl = ...` and `f64: frexp ldexp ...;`.
fn numerical(source: &str) -> BTreeSet<String> {
    let rows = |start: &'static str, end: &'static str| {
        source.split(start).skip(1).map(move |part| part.split_once(end).unwrap().0)
    };
    let of_numbers = rows("\nfunctions! {", "\n}").flat_map(str::lines).filter_map(|line| line.split_once(" = "));
    let others = rows("\nothers! { f", ";").filter_map(|row| row.split_once(": ")).map(|(_, names)| names);
    of_numbers.map(|(names, _)| names).chain(others).flat_map(str::split_whitespace).map(str::to_owned).collect()
}

#[test]
fn the_headers_and_the_functions_are_about_the_same_things() {
    let declared: BTreeSet<String> = HEADERS.iter().flat_map(|(_, header)| declared(header)).collect();
    let mut defined: BTreeSet<String> = SOURCES.iter().flat_map(|source| defined(source)).collect();
    // The compiler calls this one by itself.
    assert!(defined.remove("__emutls_get_address"));
    // The name of this one begins with a capital letter, as no function of Rust does.
    assert!(defined.remove("end_at_once"));
    defined.insert("_Exit".to_owned());
    defined.extend(IN_THE_SDK.map(str::to_owned));
    defined.extend(numerical(include_str!("math.rs")));
    let missing: Vec<_> = declared.difference(&defined).collect();
    let not_said: Vec<_> = defined.difference(&declared).collect();
    assert!(missing.is_empty() && not_said.is_empty(), "declared only: {missing:?}\ndefined only: {not_said:?}");
    assert!(declared.len() > 250, "{}", declared.len());
}

/// The value of `#define NAME value` in a header.
fn value(header: &str, name: &str) -> Option<i64> {
    let header = HEADERS.iter().find(|(own, _)| *own == header).unwrap().1;
    let line = header.lines().find(|line| line.split_whitespace().take(2).eq(["#define", name]))?;
    line.split_whitespace().nth(2)?.parse().ok()
}

#[test]
fn the_numbers_in_the_headers_are_those_of_the_library() {
    for &(name, number) in crate::error::ALL {
        assert_eq!(value("errno.h", name), Some(number.into()), "{name}");
    }
    // Two of them are another name for one that is there, and no number.
    let names = HEADERS[2].1.lines().filter_map(|line| line.strip_prefix("#define ")?.split_whitespace().next());
    assert_eq!(names.filter(|name| value("errno.h", name).is_some()).count(), crate::error::ALL.len());
    assert_eq!(value("signal.h", "SIGABRT"), Some(crate::signal::SIGABRT.into()));
}

/// Numbers without order, and the same ones each time.
pub struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ self.0 >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ mixed >> 31
    }

    pub fn below(&mut self, end: u64) -> u64 {
        self.next() % end
    }

    pub fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len() as u64) as usize]
    }

    /// A floating-point number of one of the kinds that programs have, or that are hard to write.
    pub fn number(&mut self) -> f64 {
        let value = match self.below(8) {
            // Any bits at all: mostly very large and very small ones.
            0 | 1 => f64::from_bits(self.next()),
            // As people write them.
            2 | 3 => self.below(1_000_000_000) as f64 / 10f64.powi(self.below(12) as i32),
            // Halfway between two others, for few digits.
            4 => self.below(1 << 20) as f64 / f64::from(1 << self.below(12) as u32),
            // Whole ones.
            5 => (self.next() >> self.below(64)) as f64,
            // Around the powers of ten, where one digit more or less is needed.
            6 => 10f64.powi(self.below(40) as i32 - 20) * (1.0 + self.below(3) as f64 / 1e15 - 1e-15),
            // Fewer bits than others have.
            _ => f64::from_bits(self.next() >> (12 + self.below(52))),
        };
        if self.below(2) == 0 { -value } else { value }
    }
}

/// The C library of this machine has the last word where it is that of a Linux.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod compared {
    use std::ffi::{CStr, CString, c_char, c_int};

    use super::Chance;
    use crate::error;

    /// How many random values each function is tried with.
    const TIMES: usize = 100_000;

    unsafe extern "C" {
        fn snprintf(to: *mut c_char, bytes: usize, pattern: *const c_char, ...) -> c_int;
        fn strtod(text: *const c_char, end: *mut *mut c_char) -> f64;
        fn strtof(text: *const c_char, end: *mut *mut c_char) -> f32;
        fn strtol(text: *const c_char, end: *mut *mut c_char, base: c_int) -> i64;
        fn strtoul(text: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
        fn strftime(to: *mut c_char, bytes: usize, pattern: *const c_char, date: *const crate::time::Date) -> usize;
        fn gmtime_r(moment: *const i64, date: *mut crate::time::Date) -> *mut crate::time::Date;
        fn timegm(date: *mut crate::time::Date) -> i64;
        fn __errno_location() -> *mut c_int;
    }

    /// Room for the longest text: a number with 309 digits, and more behind the point than anybody asks for here.
    const ROOM: usize = 4096;

    /// What both libraries make of one pattern and its arguments.
    macro_rules! both_print {
        ($pattern:expr, $($argument:expr),*) => {{
            let (mut ours, mut theirs) = ([0u8; ROOM], [0u8; ROOM]);
            let pattern: &CStr = $pattern;
            let pattern = pattern.as_ptr();
            // SAFETY: the patterns of these tests want the arguments that are passed, and the room is what is said.
            let counts = unsafe {(
                crate::print::tests::ours()(ours.as_mut_ptr().cast(), ROOM, pattern, $($argument),*),
                snprintf(theirs.as_mut_ptr().cast(), ROOM, pattern, $($argument),*),
            )};
            let text = |room: &[u8; ROOM]| CStr::from_bytes_until_nul(room).unwrap().to_owned();
            let (ours, theirs) = (text(&ours), text(&theirs));
            assert_eq!(counts.0, counts.1, "{:?}: {ours:?}, and there {theirs:?}", $pattern);
            (ours, theirs)
        }};
    }

    /// Everything that can stand in front of the letter, by chance.
    fn spec(chance: &mut Chance, widths: u64, precisions: u64) -> String {
        let mut spec = "%".to_owned();
        for flag in ["-", "+", " ", "#", "0"] {
            if chance.below(4) == 0 {
                spec += flag;
            }
        }
        if chance.below(3) == 0 {
            spec += &(1 + chance.below(widths)).to_string();
        }
        match chance.below(4) {
            0 => {}
            1 => spec += ".",
            _ => spec += &format!(".{}", chance.below(precisions)),
        }
        spec
    }

    /// Whether a number like 999999.9 has one digit more when it is rounded to as many as `%g` shows. glibc 2.39 forgets the
    /// zeros that `#` asks for then, and writes `1.e+06` where the standard has `1.00000e+06`.
    fn becomes_a_power_of_ten(value: f64, front: &str) -> bool {
        let digits = front.split_once('.').map_or(6, |(_, digits)| digits.parse().unwrap_or(0).max(1));
        let power = |text: String| text.split_once('e').map_or(0, |(_, power)| power.parse().unwrap());
        let before: i32 = power(format!("{value:e}"));
        before + 1 == digits as i32 && power(format!("{value:.0$e}", digits - 1)) > before
    }

    #[test]
    fn printf_writes_floating_point_numbers_as_this_machine_does() {
        let mut chance = Chance(1);
        for _ in 0..TIMES {
            let value = match chance.below(100) {
                0 => chance.one_of(&[0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, f64::MAX, f64::MIN_POSITIVE]),
                _ => chance.number(),
            };
            // Mostly few digits, and sometimes more than there can be.
            let most = chance.one_of(&[8, 8, 20, 60, 1200]);
            let front = spec(&mut chance, 40, most);
            let letter = chance.one_of(&["e", "f", "g", "a", "E", "F", "G", "A"]);
            if front.contains('#') && "gG".contains(letter) && becomes_a_power_of_ten(value, &front) {
                continue;
            }
            let pattern = format!("{front}{letter}");
            let (ours, theirs) = both_print!(&CString::new(pattern.clone()).unwrap(), value);
            assert_eq!(ours, theirs, "{pattern} of {value:e}");
        }
    }

    #[test]
    fn printf_writes_whole_numbers_and_texts_as_this_machine_does() {
        let mut chance = Chance(2);
        for _ in 0..TIMES {
            let value = chance.next() >> chance.below(64);
            let value = if chance.below(2) == 0 { value.wrapping_neg() } else { value };
            let length = chance.one_of(&["hh", "h", "", "l", "ll", "j", "z", "t"]);
            let front = spec(&mut chance, 40, 30);
            let pattern = format!("<{front}{length}{}>%%", chance.one_of(&["d", "i", "u", "o", "x", "X"]));
            let (ours, theirs) = both_print!(&CString::new(pattern.clone()).unwrap(), value);
            assert_eq!(ours, theirs, "{pattern} of {value}");
            if value != 0 && front.contains('.') {
                continue;
            }
            let pattern = format!("{front}{}", chance.one_of(&["p", "c"]));
            let value = if pattern.ends_with('c') { 32 + value % 90 } else { value };
            let (ours, theirs) = both_print!(&CString::new(pattern.clone()).unwrap(), value);
            assert_eq!(ours, theirs, "{pattern} of {value}");
        }
        for _ in 0..1000 {
            let text = CString::new(vec![b'a'; chance.below(30) as usize]).unwrap();
            let (width, precision) = (chance.below(60) as c_int - 30, chance.below(40) as c_int - 5);
            let (ours, theirs) = both_print!(c"%*.*s|%-*s|%s", width, precision, text.as_ptr(), width, text.as_ptr(), text.as_ptr());
            assert_eq!(ours, theirs);
        }
        for wrong in [c"%y %k", c"100%% of %!", c"%5%", c"%s %.3s"] {
            let none = std::ptr::null::<c_char>();
            let (ours, theirs) = both_print!(wrong, none, none);
            assert_eq!(ours, theirs, "{wrong:?}");
        }
    }

    /// Has both libraries read a number, and compares what they say of it.
    fn read_both<T: Copy>(
        text: &CStr,
        ours: impl Fn(*const c_char, *mut *mut c_char) -> T,
        theirs: impl Fn(*const c_char, *mut *mut c_char) -> T,
        bits: impl Fn(T) -> u64,
    ) {
        let ask = |ask: &dyn Fn(*const c_char, *mut *mut c_char) -> T, number: *mut c_int| {
            let mut end = std::ptr::null_mut();
            // SAFETY: both numbers of errors are of this thread.
            unsafe { number.write(0) };
            let value = ask(text.as_ptr(), &raw mut end);
            // SAFETY: the same; and the end is in the text.
            unsafe { (bits(value), end.offset_from(text.as_ptr()), number.read()) }
        };
        // SAFETY: these say where the numbers are.
        let (own_number, number) = unsafe { (error::__errno_location(), __errno_location()) };
        assert_eq!(ask(&ours, own_number), ask(&theirs, number), "{text:?}");
    }

    /// All numbers that are none are the same one here.
    fn bits(value: f64) -> u64 {
        if value.is_nan() { f64::NAN.to_bits() } else { value.to_bits() }
    }

    fn read_floating(text: &str) {
        let text = CString::new(text).unwrap();
        // SAFETY: a text, and a place for its end.
        read_both(&text, |t, e| unsafe { crate::number::read::strtod(t, e) }, |t, e| unsafe { strtod(t, e) }, bits);
        read_both(
            &text,
            // SAFETY: the same.
            |t, e| unsafe { crate::number::read::strtof(t, e) },
            |t, e| unsafe { strtof(t, e) },
            |value| bits(value.into()),
        );
    }

    /// The number that is exactly in the middle between this one and the next, with all its digits.
    fn middle(value: f64) -> String {
        // One bit more than there is room for: the half of the last one, which the digits of both have in common.
        let (low, high) = (value.abs(), f64::from_bits(value.abs().to_bits() + 1));
        let digits = |value: f64| {
            let text = format!("{value:.1074}");
            let (whole, behind) = text.split_once('.').unwrap();
            format!("{whole:0>310}{behind}0").into_bytes()
        };
        let (low, high) = (digits(low), digits(high));
        let mut sum = vec![0u8; low.len()];
        let mut carry = 0;
        for index in (0..low.len()).rev() {
            let digit = low[index] - b'0' + high[index] - b'0' + carry;
            (sum[index], carry) = (digit % 10, digit / 10);
        }
        assert_eq!(carry, 0);
        let mut rest = 0;
        let half: String = sum.iter().map(|digit| {
            let digit = rest * 10 + digit;
            rest = digit % 2;
            char::from(b'0' + digit / 2)
        }).collect();
        format!("{}.{}", &half[..310], &half[310..])
    }

    /// One less in the last place.
    fn a_little_less(digits: &str) -> String {
        let last = digits.rfind(|digit| matches!(digit, '1'..='9')).unwrap();
        let (front, rest) = digits.split_at(last);
        let digit = char::from(rest.as_bytes()[0] - 1);
        format!("{front}{digit}{}", rest[1..].replace('0', "9"))
    }

    #[test]
    fn strtod_and_strtof_read_what_this_machine_reads() {
        let mut chance = Chance(3);
        for _ in 0..TIMES {
            let value = chance.number();
            let digits = chance.below(20) as usize;
            let mut text = match chance.below(12) {
                0..=3 => format!("{value:e}"),
                4..=6 => format!("{value:.digits$e}"),
                7 => format!("{:.digits$}", value % 1e20),
                // With numbers of a `float`, which have fewer digits.
                8 => format!("{:e}", value as f32),
                9 => {
                    let (whole, behind) = (chance.next() >> chance.below(64), chance.next() >> chance.below(64));
                    format!("0x{whole:x}.{behind:X}p{}", chance.below(2400) as i64 - 1200)
                }
                10 => format!("0X{:x}", chance.next()),
                _ => format!("{}.{}e{}", chance.next(), chance.next(), chance.below(700) as i64 - 350),
            };
            // What may stand around it, or in the wrong place.
            if chance.below(4) == 0 {
                text = format!("{}{text}", chance.one_of(&[" ", "\t\n +", "+", "  -", "--", "00", "e", "."]));
            }
            if chance.below(4) == 0 {
                text += chance.one_of(&["e", "e+", "p-", "x", ".5", "E5", " 1", "f", "0000"]);
            }
            read_floating(&text);
        }
        // Those that are the hardest: a digit more or less, hundreds of places behind the point, makes another number.
        for _ in 0..2000 {
            let value = f64::from_bits(chance.next() % 0x7FE0_0000_0000_0000);
            let middle = middle(value);
            read_floating(&middle);
            read_floating(&format!("{middle}000000001"));
            read_floating(&a_little_less(&middle));
        }
        // (`strtof("0x1.000001p-150")` is not here: glibc 2.39 loses its last bit and answers zero, where the
        // nearest number is 2^-149. The tests of `number::read` have it.)
        for text in [
            "", " ", "-", "+.", ".", "e5", ".e5", "0", "-0", "0x", "0x.", "0x.p1", "0xg", "1e", "1e+", "inf", "-Infinity", "infinit",
            "INFINITY1", "nan", "NAN(12_ab)", "nan(", "nan(-)", "1e400", "-1e400", "1e-400", "4.9406564584124654e-324", "5e-324",
            "2.4703282292062327e-324", "2.4703282292062328e-324", "2.2250738585072011e-308", "2.2250738585072014e-308",
            "0x1p-1074", "0x1p-1075", "0x1.8p-1075", "0x1.fffffffffffff8p1023", "0x1.fffffffffffff7p1023", "0x1p1024",
            "0x0.8p-1022", "0x1p99999999999999999999", "0x0p99999999999999999999", "1e99999999999999999999", "0e99999999999999999999",
            "1e-99999999999999999999", "0x1p-149", "0x1p-150", "0x1.8p-150", "1.7976931348623158e308", "1.7976931348623159e308",
            "3.4028235677973366e38", "3.4028235e38", "1.17549435e-38", "1.17549421e-38", "\u{b}\u{c}1", "\u{a0}1",
        ] {
            read_floating(text);
        }
    }

    #[test]
    fn strtol_and_strtoul_read_what_this_machine_reads() {
        let mut chance = Chance(4);
        for _ in 0..TIMES {
            let base = chance.one_of(&[0, 0, 2, 8, 10, 10, 16, 16, 36, 7]);
            let value = chance.next() >> chance.below(64);
            let mut text = match chance.below(5) {
                0 => format!("{value:#x}"),
                1 => format!("0{value:o}"),
                2 => format!("{value}{}", chance.below(1000)),
                3 => format!("0X{value:X}"),
                _ => value.to_string(),
            };
            if chance.below(3) == 0 {
                text = format!("{}{text}", chance.one_of(&[" ", "-", "+", "\n-", "- ", "0x", "z"]));
            }
            text += chance.one_of(&["", "", "8", "z", ".", " 1", "x"]);
            read_whole(&text, base);
        }
        let large = ["9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809"];
        for text in ["", "-", "0x", "0xg", "0", "08", " +7", "18446744073709551615", "18446744073709551616", "-1"].into_iter().chain(large) {
            [0, 10, 16].into_iter().for_each(|base| read_whole(text, base));
        }
    }

    fn read_whole(text: &str, base: c_int) {
        let text = CString::new(text).unwrap();
        // SAFETY: a text, and a place for its end.
        read_both(&text, |t, e| unsafe { crate::number::read::strtol(t, e, base) }, |t, e| unsafe { strtol(t, e, base) }, |v| v as u64);
        // SAFETY: the same.
        read_both(&text, |t, e| unsafe { crate::number::read::strtoul(t, e, base) }, |t, e| unsafe { strtoul(t, e, base) }, |v| v);
    }

    #[test]
    fn dates_are_those_of_this_machine() {
        let mut chance = Chance(5);
        for turn in 0..TIMES {
            // The days around the ends of years, those of today, and those of years with four digits. Nobody agrees on
            // how others are written.
            let moment = match chance.below(3) {
                0 => (chance.below(400) as i64 - 200) * 31_556_952 + chance.below(10 * 86_400) as i64 - 5 * 86_400,
                1 => chance.below(1 << 33) as i64,
                _ => chance.below(284_012_524_800) as i64 - 30_610_224_000,
            };
            let mut theirs = crate::time::Date::NONE;
            // SAFETY: a number, and room for a date; what comes back from ours is a date until the next call.
            let ours = unsafe {
                gmtime_r(&raw const moment, &raw mut theirs);
                *crate::time::gmtime(&raw const moment)
            };
            assert!(ours.is_the_same(&theirs), "{moment}: {ours:?}, and there {theirs:?}");
            assert_eq!(crate::time::moment_of(&ours), moment);

            // `%Z` is not among them: universal time is UTC here and GMT there.
            let letters = b"aAbBcCdDeFgGhHIjmMnprRStTuUVwWxXyYz%";
            let pattern: String = (0..4).map(|_| format!("%{} ", char::from(chance.one_of(letters)))).collect();
            let pattern = CString::new(format!("{pattern}%Ey%Od")).unwrap();
            let (mut room, mut other) = ([0u8; 200], [0u8; 200]);
            // As much room as there is, or too little.
            let bytes = if turn % 10 == 0 { chance.below(60) as usize } else { 200 };
            // SAFETY: room of that many bytes, a pattern and a date.
            let (count, other_count) = unsafe {
                (
                    crate::time::strftime(room.as_mut_ptr().cast(), bytes, pattern.as_ptr(), &raw const ours),
                    strftime(other.as_mut_ptr().cast(), bytes, pattern.as_ptr(), &raw const theirs),
                )
            };
            assert_eq!(count, other_count, "{pattern:?} of {moment}");
            assert_eq!(room[..count], other[..count], "{pattern:?} of {moment}");
        }
        for _ in 0..TIMES {
            // Any moment whose year has room, also before our time.
            let moment = chance.next() as i64 >> (8 + chance.below(40));
            let mut theirs = crate::time::Date::NONE;
            // SAFETY: as above.
            unsafe {
                gmtime_r(&raw const moment, &raw mut theirs);
                assert!((*crate::time::gmtime(&raw const moment)).is_the_same(&theirs), "{moment}: {theirs:?}");
            }
            // Dates that are out of order: the 400th day, the -7th month.
            let mut any = |most: u64| chance.below(2 * most) as c_int - most as c_int;
            let mut date = crate::time::Date::of([any(5000), any(40), any(800), any(200), any(5000), any(100_000)]);
            let moment = crate::time::moment_of(&date);
            // SAFETY: a date of the same layout.
            assert_eq!(moment, unsafe { timegm(&raw mut date) });
        }
    }
}

/// There is nothing to compare with on this machine: its C library is another one, with other habits.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
#[test]
fn the_comparison_with_the_c_library_of_a_linux_is_left_out() {
    println!("left out: this machine is no Linux with glibc");
}
