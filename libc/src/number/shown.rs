//! Writing floating-point numbers the ways that `printf` has: `%f`, `%e`, `%g` and `%a`.

use core::fmt;

use super::{MOST_DIGITS, Text, in_powers_of_ten};

/// How a number is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// `%f`: 1234.500000
    Fixed,
    /// `%e`: 1.234500e+03
    Exponent,
    /// `%g`: one of the two, whichever is shorter, without zeros at the end.
    Shorter,
    /// `%a`: the bits as they are, in base 16.
    Hexadecimal,
}

/// A number without its sign, in three parts, so that nobody needs memory for a million zeros.
pub struct Written<'a> {
    pub digits: &'a [u8],
    /// How many zeros come behind the digits.
    pub zeros: usize,
    /// What comes then: the exponent.
    pub end: &'a [u8],
}

/// The most digits behind the point that a `double` can have which are not zero.
const MOST_BEHIND: usize = 1074;
/// The most bytes that the digits and the end can have: 309 digits, the point, and the digits behind that.
pub const MOST_BYTES: usize = 309 + 1 + MOST_BEHIND + 8;
/// How many digits there are behind the point if nobody says.
const USUAL: usize = 6;

/// The bits of a `double` that are behind the point, and as digits in base 16.
const FRACTION_BITS: u32 = 52;
const FRACTION_DIGITS: usize = 13;

/// A row of bytes that something is written into, one behind the other.
struct Row<'a> {
    room: &'a mut [u8; MOST_BYTES],
    used: usize,
}

impl Row<'_> {
    fn put(&mut self, byte: u8) {
        self.room[self.used] = byte;
        self.used += 1;
    }

    fn put_all(&mut self, bytes: &[u8]) {
        self.room[self.used..self.used + bytes.len()].copy_from_slice(bytes);
        self.used += bytes.len();
    }

    /// Takes the zeros at the end away, and the point if nothing is behind it any more. There is a
    /// point in it.
    fn trim(&mut self) {
        while self.room[self.used - 1] == b'0' {
            self.used -= 1;
        }
        if self.room[self.used - 1] == b'.' {
            self.used -= 1;
        }
    }
}

/// Writes the number, which is not negative. `other_form` is what `#` stands for: a point even if nothing is behind it, and
/// with `%g` the zeros at the end.
pub fn written(
    value: f64,
    shape: Shape,
    precision: Option<usize>,
    other_form: bool,
    capital: bool,
    room: &mut [u8; MOST_BYTES],
) -> Written<'_> {
    if !value.is_finite() {
        let digits: &[u8] = match (value.is_nan(), capital) {
            (true, false) => b"nan",
            (true, true) => b"NAN",
            (false, false) => b"inf",
            (false, true) => b"INF",
        };
        return Written { digits, zeros: 0, end: b"" };
    }
    match shape {
        Shape::Fixed => fixed(value, precision.unwrap_or(USUAL), other_form, room),
        Shape::Exponent => exponent(value, precision.unwrap_or(USUAL), other_form, capital, room),
        Shape::Shorter => shorter(value, precision.unwrap_or(USUAL).max(1), other_form, capital, room),
        Shape::Hexadecimal => hexadecimal(value, precision, other_form, capital, room),
    }
}

fn fixed(value: f64, precision: usize, other_form: bool, room: &mut [u8; MOST_BYTES]) -> Written<'_> {
    let behind = precision.min(MOST_BEHIND);
    let mut text = Text { room, used: 0 };
    let _ = fmt::write(&mut text, format_args!("{value:.behind$}"));
    let used = text.used;
    let mut row = Row { room, used };
    if precision == 0 && other_form {
        row.put(b'.');
    }
    let Row { room, used } = row;
    Written { digits: &room[..used], zeros: precision - behind, end: b"" }
}

/// Splits what is in the row at `end`, where the exponent begins.
fn parts(row: Row<'_>, zeros: usize, end: usize) -> Written<'_> {
    let Row { room, used } = row;
    let (digits, end) = room[..used].split_at(end);
    Written { digits, zeros, end }
}

/// Writes a letter and an exponent, which has `least` digits or more.
fn put_power(row: &mut Row<'_>, letter: u8, power: i32, least: u32) {
    row.put(letter);
    row.put(if power < 0 { b'-' } else { b'+' });
    let power = power.unsigned_abs();
    let mut place = 1000;
    while place > 0 {
        if power >= place || place < 10u32.pow(least) {
            row.put(b'0' + (power / place % 10) as u8);
        }
        place /= 10;
    }
}

fn exponent(value: f64, precision: usize, other_form: bool, capital: bool, room: &mut [u8; MOST_BYTES]) -> Written<'_> {
    let behind = precision.min(MOST_DIGITS - 1);
    let (used, power) = in_powers_of_ten(value, behind, room);
    let mut row = Row { room, used };
    if precision == 0 && other_form {
        row.put(b'.');
    }
    let end = row.used;
    put_power(&mut row, if capital { b'E' } else { b'e' }, power, 2);
    parts(row, precision - behind, end)
}

fn shorter(value: f64, precision: usize, other_form: bool, capital: bool, room: &mut [u8; MOST_BYTES]) -> Written<'_> {
    // The digits are the same ones in both forms, since both have so many of them.
    let behind = precision.min(MOST_DIGITS) - 1;
    let mut digits = [0; MOST_DIGITS + 8];
    let (used, power) = in_powers_of_ten(value, behind, &mut digits);
    // Without the point, which is the second byte if there is one.
    if used > 1 {
        digits.copy_within(2..used, 1);
    }
    let digits = &digits[..behind + 1];
    // Zeros that are not in `digits`, which only `#` wants to see.
    let zeros = if other_form { precision - digits.len() } else { 0 };
    let mut row = Row { room, used: 0 };
    let is_fixed = power >= -4 && i64::from(power) < precision as i64;
    if is_fixed && power < 0 {
        row.put_all(b"0.");
        (1..-power).for_each(|_| row.put(b'0'));
        row.put_all(digits);
    } else {
        // So many digits are in front of the point. There are that many: no number is as large as 10^309.
        let whole = if is_fixed { power as usize + 1 } else { 1 };
        row.put_all(&digits[..whole]);
        row.put(b'.');
        row.put_all(&digits[whole..]);
    }
    if !other_form {
        row.trim();
    }
    let end = row.used;
    if !is_fixed {
        put_power(&mut row, if capital { b'E' } else { b'e' }, power, 2);
    }
    parts(row, zeros, end)
}

fn hexadecimal(value: f64, precision: Option<usize>, other_form: bool, capital: bool, room: &mut [u8; MOST_BYTES]) -> Written<'_> {
    let bits = value.to_bits();
    let (fraction, exponent) = (bits & ((1 << FRACTION_BITS) - 1), (bits >> FRACTION_BITS) as i32);
    // The digit in front of the point is among the bits here, as the lowest one of what is above the fraction.
    let (mut digits, power) = match (exponent, fraction) {
        (0, 0) => (0, 0),
        (0, _) => (fraction, -1022),
        _ => (fraction | 1 << FRACTION_BITS, exponent - 1023),
    };
    // Without a precision everything there is, but for the zeros at the end.
    let (wanted, trims) = match precision {
        Some(precision) => (precision, false),
        None => (FRACTION_DIGITS, true),
    };
    let behind = wanted.min(FRACTION_DIGITS);
    let gone = 4 * (FRACTION_DIGITS - behind) as u32;
    if gone > 0 {
        // To the nearest, and to the even one if it is halfway.
        let (rest, half) = (digits & ((1 << gone) - 1), 1 << (gone - 1));
        digits >>= gone;
        if rest > half || rest == half && digits & 1 == 1 {
            digits += 1;
        }
    }
    let letters: &[u8; 16] = if capital { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let digit = |place: usize| letters[(digits >> (4 * place)) as usize & 15];
    let mut row = Row { room, used: 0 };
    row.put(digit(behind));
    row.put(b'.');
    (0..behind).rev().for_each(|place| row.put(digit(place)));
    if trims {
        row.trim();
    } else if behind == 0 {
        row.used -= 1;
    }
    if other_form && row.used == 1 {
        row.put(b'.');
    }
    let end = row.used;
    put_power(&mut row, if capital { b'P' } else { b'p' }, power, 1);
    parts(row, wanted - behind, end)
}
