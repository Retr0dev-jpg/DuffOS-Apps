//! Numbers in texts, both ways: [`read`] makes numbers of them, for `strtod` and `strtol`, and [`shown`]
//! writes floating-point numbers, for `printf`.
//!
//! What a decimal number is in base 2 and the other way round is a matter of exact arithmetic with
//! hundreds of digits. `core` does it, and does it exactly, and here it is only told what the digits are, and how many
//! are wanted. What it does not know is numbers in base 16, and what C wants around the digits.

pub mod read;
pub mod shown;

use core::ffi::c_int;
use core::fmt;

/// A text of limited length that `core` writes a number into.
struct Text<'a> {
    room: &'a mut [u8],
    used: usize,
}

impl fmt::Write for Text<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.used + text.len();
        self.room.get_mut(self.used..end).ok_or(fmt::Error)?.copy_from_slice(text.as_bytes());
        self.used = end;
        Ok(())
    }
}

/// The most digits that a `double` can have, from the first that is not zero to the last: what is asked for behind
/// them is zeros.
const MOST_DIGITS: usize = 767;

/// Writes a number that is not negative with one digit in front of the point and `behind` ones after it, no
/// more than [`MOST_DIGITS`] together, and exactly, but for the last one, which is rounded: to the even
/// one if it is halfway. Returns the digits, with the point if there is one, and by which power of ten.
fn in_powers_of_ten(value: f64, behind: usize, room: &mut [u8]) -> (usize, i32) {
    let mut text = Text { room, used: 0 };
    let _ = fmt::write(&mut text, format_args!("{value:.behind$e}"));
    let used = text.used;
    let mark = room[..used].iter().rposition(|byte| *byte == b'e').unwrap_or(used);
    let power = core::str::from_utf8(&room[(mark + 1).min(used)..used]).ok().and_then(|power| power.parse().ok());
    (mark, power.unwrap_or(0))
}

/// What comes of a division: the layout of C's `div_t`, and with `i64` that of `ldiv_t` and `lldiv_t`.
#[repr(C)]
pub struct Divided<T> {
    quotient: T,
    rest: T,
}

exported! {
    fn abs(number: c_int) -> c_int {
        number.wrapping_abs()
    }

    fn labs(number: i64) -> i64 {
        number.wrapping_abs()
    }

    fn llabs(number: i64) -> i64 {
        number.wrapping_abs()
    }

    fn div(number: c_int, by: c_int) -> Divided<c_int> {
        Divided { quotient: number / by, rest: number % by }
    }

    fn ldiv(number: i64, by: i64) -> Divided<i64> {
        Divided { quotient: number / by, rest: number % by }
    }

    fn lldiv(number: i64, by: i64) -> Divided<i64> {
        Divided { quotient: number / by, rest: number % by }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divisions_go_towards_zero() {
        // SAFETY: nobody divides by zero, or the smallest number by minus one.
        unsafe {
            let (Divided { quotient, rest }, Divided { quotient: long, rest: long_rest }) = (div(-7, 2), ldiv(7, -2));
            assert_eq!((quotient, rest, long, long_rest), (-3, -1, -3, 1));
            assert_eq!((abs(-5), labs(-5), llabs(5)), (5, 5, 5));
        }
    }
}
