//! Reading numbers out of texts: `strtod`, `strtol` and the others.
//!
//! None of them looks further into the text than it has to, also not for its end: a program can go through
//! a text of a million numbers with them.

use core::ffi::{c_char, c_int};
use core::ops::Neg;

use super::{MOST_DIGITS, in_powers_of_ten};
use crate::character::is_space;
use crate::error::{self, EINVAL, ERANGE};

/// A text that ends with a zero byte, read from the front.
#[derive(Clone, Copy)]
struct Text {
    start: *const u8,
    at: usize,
}

impl Text {
    /// The byte that comes next. It stays there.
    fn peek(&self) -> u8 {
        // SAFETY: whoever makes a `Text` promises a text that ends with a zero byte, and nobody goes on
        // behind one: `skip` is called for bytes that somebody has seen to be something else.
        unsafe { self.start.add(self.at).read() }
    }

    fn skip(&mut self) {
        self.at += 1;
    }

    fn takes(&mut self, wanted: impl Fn(u8) -> bool) -> bool {
        // A zero byte is the end, whoever wants it.
        let next = self.peek();
        let found = next != 0 && wanted(next);
        if found {
            self.skip();
        }
        found
    }

    /// Takes this word, however its letters are written, or nothing of it. `word` has small letters only.
    fn takes_word(&mut self, word: &[u8]) -> bool {
        let start = self.at;
        let found = word.iter().all(|letter| self.takes(|byte| byte.to_ascii_lowercase() == *letter));
        if !found {
            self.at = start;
        }
        found
    }

    /// Takes blanks and a sign, and says whether that was a minus.
    fn begin(&mut self) -> bool {
        while self.takes(is_space) {}
        let is_negative = self.peek() == b'-';
        self.takes(|byte| matches!(byte, b'-' | b'+'));
        is_negative
    }

    /// The bytes from `from` to `to`, which is not behind where it is.
    fn between(&self, from: usize, to: usize) -> &[u8] {
        // SAFETY: all of them were read, and nobody changes them as long as this is used.
        unsafe { core::slice::from_raw_parts(self.start.add(from), to.min(self.at) - from) }
    }
}

// --- Floating-point numbers -----------------------------------------------------------------

/// The two kinds of floating-point numbers.
trait Floating: Copy + Neg<Output = Self> + core::str::FromStr {
    /// The bits that a number has from its first one on, and the lowest power of two one of them can be.
    const PRECISE_BITS: u32;
    const LOWEST: i32;
    const INFINITE: Self;
    const NAN: Self;
    /// This many times two to the power of `LOWEST`, or that with more: the bits are where the format
    /// has them, and what is carried over from the fraction makes the exponent larger by itself.
    fn from_parts(exponent: u32, fraction: u64) -> Self;
    fn wide(self) -> f64;
}

macro_rules! floating {
    ($kind:ty, $bits:ty) => {
        impl Floating for $kind {
            const PRECISE_BITS: u32 = <$kind>::MANTISSA_DIGITS;
            const LOWEST: i32 = <$kind>::MIN_EXP - <$kind>::MANTISSA_DIGITS as i32;
            const INFINITE: Self = <$kind>::INFINITY;
            const NAN: Self = <$kind>::NAN;
            fn from_parts(exponent: u32, fraction: u64) -> Self {
                Self::from_bits(((exponent as $bits) << (Self::PRECISE_BITS - 1)) + fraction as $bits)
            }
            fn wide(self) -> f64 {
                self.into()
            }
        }
    };
}
floating!(f32, u32);
floating!(f64, u64);

/// What was read, where it ends, and whether the number is too large or too small for its kind.
struct Found<F> {
    value: F,
    end: usize,
    is_out_of_range: bool,
}

/// Reads a number as `strtod` does. Where there is none it ends where it begins.
fn floating<F: Floating>(start: *const u8) -> Found<F> {
    let mut text = Text { start, at: 0 };
    let is_negative = text.begin();
    let (value, is_out_of_range) = if text.takes_word(b"inf") {
        text.takes_word(b"inity");
        (F::INFINITE, false)
    } else if text.takes_word(b"nan") {
        // Letters in brackets may follow. What they mean is nobody's business, and here nothing.
        let mut with_letters = text;
        if with_letters.takes(|byte| byte == b'(') {
            while with_letters.takes(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {}
            if with_letters.takes(|byte| byte == b')') {
                text = with_letters;
            }
        }
        (F::NAN, false)
    } else if let Some((value, end)) = hexadecimal(text) {
        text.at = end;
        value
    } else if let Some((value, end)) = decimal(text) {
        text.at = end;
        value
    } else {
        return Found { value: F::from_parts(0, 0), end: 0, is_out_of_range: false };
    };
    Found { value: if is_negative { -value } else { value }, end: text.at, is_out_of_range }
}

/// Takes digits, with a point among them if there is one, and shows each of them, with whether it is behind the
/// point. Says whether there was any.
fn digits(text: &mut Text, is_digit: impl Fn(u8) -> bool, mut each: impl FnMut(u8, bool)) -> bool {
    let (mut any, mut behind) = (false, false);
    loop {
        let next = text.peek();
        if is_digit(next) {
            any = true;
            each(next, behind);
        } else if next == b'.' && !behind {
            behind = true;
        } else {
            break;
        }
        text.skip();
    }
    any
}

/// Takes an exponent behind this letter, if there is a whole one. One that no number has is as good as a million.
fn power(text: &mut Text, letter: u8) -> i64 {
    let mut ahead = *text;
    if !ahead.takes(|byte| byte.eq_ignore_ascii_case(&letter)) {
        return 0;
    }
    let is_negative = ahead.peek() == b'-';
    ahead.takes(|byte| matches!(byte, b'-' | b'+'));
    let mut value = 0i64;
    let mut any = false;
    while ahead.peek().is_ascii_digit() {
        value = (value * 10 + i64::from(ahead.peek() - b'0')).min(1 << 40);
        any = true;
        ahead.skip();
    }
    if !any {
        return 0;
    }
    *text = ahead;
    if is_negative { -value } else { value }
}

/// A number in base 10, and where it ends.
fn decimal<F: Floating>(mut text: Text) -> Option<((F, bool), usize)> {
    let start = text.at;
    let mut is_zero = true;
    if !digits(&mut text, |byte| byte.is_ascii_digit(), |digit, _| is_zero &= digit == b'0') {
        return None;
    }
    let digits_end = text.at;
    let ten = power(&mut text, b'e');
    // These are digits, a point and an exponent, which `core` reads as they are.
    let written = core::str::from_utf8(text.between(start, text.at)).ok();
    let value: F = written.and_then(|written| written.parse().ok()).unwrap_or(F::NAN);
    let wide = value.wide();
    // A number with fewer bits than others have is worth an error if some were lost.
    let is_too_small = || wide < smallest::<F>() && !is_exactly(wide, text.between(start, digits_end), ten);
    let is_out_of_range = !is_zero && (wide.is_infinite() || is_too_small());
    Some(((value, is_out_of_range), text.at))
}

/// The smallest number that has all of its bits.
fn smallest<F: Floating>() -> f64 {
    F::from_parts(1, 0).wide()
}

/// Whether a number is exactly the one that these digits stand for, with a point among them and this
/// exponent.
fn is_exactly(value: f64, digits: &[u8], power: i64) -> bool {
    let mut room = [0; MOST_DIGITS + 8];
    let (used, own_power) = in_powers_of_ten(value, MOST_DIGITS - 1, &mut room);
    let own = room[..used].iter().filter(|byte| **byte != b'.');
    // The digits from the first that is not zero on, and which power of ten that one stands for.
    let point = digits.iter().position(|byte| *byte == b'.').unwrap_or(digits.len());
    let Some(first) = digits.iter().position(|byte| !matches!(byte, b'0' | b'.')) else { return value == 0.0 };
    let first_power = if first < point { (point - first - 1) as i64 } else { -((first - point) as i64) };
    let theirs = digits[first..].iter().filter(|byte| **byte != b'.');
    let mut theirs = theirs.chain(core::iter::repeat(&b'0'));
    let are_the_same = own.clone().all(|digit| theirs.next() == Some(digit));
    let rest = digits[first..].iter().filter(|byte| **byte != b'.').skip(own.count());
    first_power + power == i64::from(own_power) && are_the_same && rest.into_iter().all(|digit| *digit == b'0')
}

/// A number in base 16, and where it ends. Without a digit behind the `0x` it is none, and the zero is
/// a number of its own.
fn hexadecimal<F: Floating>(mut text: Text) -> Option<((F, bool), usize)> {
    if !text.takes(|byte| byte == b'0') || !text.takes(|byte| byte.eq_ignore_ascii_case(&b'x')) {
        return None;
    }
    // The first 60 bits or more, whether anything that is not zero comes behind them, and by which power of two.
    let (mut bits, mut has_more, mut exponent) = (0u64, false, 0i64);
    let any = digits(&mut text, |byte| byte.is_ascii_hexdigit(), |digit, behind| {
        let digit = u64::from((digit as char).to_digit(16).unwrap_or(0));
        if bits >> 60 == 0 {
            bits = bits << 4 | digit;
            exponent -= if behind { 4 } else { 0 };
        } else {
            has_more |= digit != 0;
            exponent += if behind { 0 } else { 4 };
        }
    });
    if !any {
        return None;
    }
    let exponent = exponent + power(&mut text, b'p');
    Some((rounded(bits, has_more, exponent), text.at))
}

/// `bits` times two to the power of `exponent`, and a little more with `has_more`, as the nearest number there is, and
/// whether that is out of range.
fn rounded<F: Floating>(bits: u64, has_more: bool, exponent: i64) -> (F, bool) {
    if bits == 0 {
        return (F::from_parts(0, 0), false);
    }
    // The first bit is at the top.
    let shift = bits.leading_zeros();
    let (bits, exponent) = (bits << shift, exponent - i64::from(shift));
    // How many of the 64 bits go: those the format has no room for, and more of a number that is small.
    let lowest = i64::from(F::LOWEST);
    let gone = i64::from(u64::BITS - F::PRECISE_BITS).max(lowest - exponent);
    let place = exponent + gone;
    if gone > i64::from(u64::BITS) {
        return (F::from_parts(0, 0), true);
    }
    let kept = bits.checked_shr(gone as u32).unwrap_or(0);
    let half = 1u64 << (gone - 1);
    // With `gone` at 64 all of the bits are what is rounded.
    let rest = if gone == 64 { bits } else { bits & ((1 << gone) - 1) };
    let is_exact = rest == 0 && !has_more;
    let goes_up = rest > half || rest == half && (has_more || kept & 1 == 1);
    let kept = kept + u64::from(goes_up);
    // A number with all of its bits has the first one in the exponent, one step above the lowest.
    let top = 1u64 << (F::PRECISE_BITS - 1);
    let is_small = kept < top;
    let exponent = if is_small { 0 } else { place - lowest + 1 };
    let fraction = if is_small { kept } else { kept - top };
    let most = (1i64 << (size_of::<F>() * 8 - F::PRECISE_BITS as usize)) - 1;
    if exponent >= most || exponent == most - 1 && fraction >= top {
        return (F::INFINITE, true);
    }
    (F::from_parts(exponent as u32, fraction), is_small && !is_exact)
}

/// What `strtod` and its relatives do with what was read.
///
/// # Safety
///
/// `text` ends with a zero byte, and `end` is zero or a place that belongs to the caller.
unsafe fn floating_at<F: Floating>(text: *const c_char, end: *mut *mut c_char) -> F {
    let Found { value, end: length, is_out_of_range } = floating::<F>(text.cast());
    if !end.is_null() {
        // SAFETY: the caller's promise; the end lies in the text or at its zero byte.
        unsafe { end.write(text.add(length).cast_mut()) };
    }
    if is_out_of_range {
        error::set(ERANGE);
    }
    value
}

// --- Whole numbers --------------------------------------------------------------------------

/// A whole number without its sign, which is apart.
struct Whole {
    is_negative: bool,
    value: u64,
    /// It has more bits than there are.
    is_too_large: bool,
}

/// Reads a whole number as `strtol` does.
///
/// # Safety
///
/// As for [`floating_at`].
unsafe fn whole_at(text: *const c_char, end: *mut *mut c_char, base: c_int) -> Whole {
    let mut found = Whole { is_negative: false, value: 0, is_too_large: false };
    let mut reader = Text { start: text.cast(), at: 0 };
    let mut length = 0;
    if (2..=36).contains(&base) || base == 0 {
        found.is_negative = reader.begin();
        let mut base = base as u32;
        let digit_of = |byte: u8, base: u32| (byte as char).to_digit(base);
        // `0x` belongs to the number only if a digit follows.
        let mut ahead = reader;
        let has_front = ahead.takes(|byte| byte == b'0')
            && ahead.takes(|byte| byte.eq_ignore_ascii_case(&b'x'))
            && digit_of(ahead.peek(), 16).is_some();
        if matches!(base, 0 | 16) && has_front {
            (reader, base) = (ahead, 16);
        }
        if base == 0 {
            base = if reader.peek() == b'0' { 8 } else { 10 };
        }
        while let Some(digit) = digit_of(reader.peek(), base) {
            let next = found.value.checked_mul(base.into()).and_then(|value| value.checked_add(digit.into()));
            match next {
                Some(value) => found.value = value,
                None => found.is_too_large = true,
            }
            reader.skip();
            length = reader.at;
        }
    } else {
        error::set(EINVAL);
    }
    if !end.is_null() {
        // SAFETY: as in `floating_at`.
        unsafe { end.write(text.add(length).cast_mut()) };
    }
    found
}

impl Whole {
    /// As a number with a sign, or the largest or smallest one there is.
    fn signed(self) -> i64 {
        let value = if self.is_negative { 0i64.checked_sub_unsigned(self.value) } else { i64::try_from(self.value).ok() };
        value.filter(|_| !self.is_too_large).unwrap_or_else(|| {
            error::set(ERANGE);
            if self.is_negative { i64::MIN } else { i64::MAX }
        })
    }

    /// As one without: a minus counts from the other end, as C has it.
    fn unsigned(self) -> u64 {
        if self.is_too_large {
            error::set(ERANGE);
            return u64::MAX;
        }
        if self.is_negative { self.value.wrapping_neg() } else { self.value }
    }
}

exported! {
    /// A `double`, and where it ends in the text.
    fn strtod(text: *const c_char, end: *mut *mut c_char) -> f64 {
        // SAFETY: the caller's promise.
        unsafe { floating_at(text, end) }
    }

    /// A `float`: not by way of a `double`, which would be rounded twice.
    fn strtof(text: *const c_char, end: *mut *mut c_char) -> f32 {
        // SAFETY: the caller's promise.
        unsafe { floating_at(text, end) }
    }

    /// A `long double`, which is a `double`.
    fn strtold(text: *const c_char, end: *mut *mut c_char) -> f64 {
        // SAFETY: the caller's promise.
        unsafe { floating_at(text, end) }
    }

    /// A `double`, whatever comes behind it.
    fn atof(text: *const c_char) -> f64 {
        // SAFETY: the caller's promise.
        unsafe { floating_at(text, core::ptr::null_mut()) }
    }

    fn strtol(text: *const c_char, end: *mut *mut c_char, base: c_int) -> i64 {
        // SAFETY: the caller's promise.
        unsafe { whole_at(text, end, base) }.signed()
    }

    fn strtoll(text: *const c_char, end: *mut *mut c_char, base: c_int) -> i64 {
        // SAFETY: the caller's promise.
        unsafe { whole_at(text, end, base) }.signed()
    }

    fn strtoul(text: *const c_char, end: *mut *mut c_char, base: c_int) -> u64 {
        // SAFETY: the caller's promise.
        unsafe { whole_at(text, end, base) }.unsigned()
    }

    fn strtoull(text: *const c_char, end: *mut *mut c_char, base: c_int) -> u64 {
        // SAFETY: the caller's promise.
        unsafe { whole_at(text, end, base) }.unsigned()
    }

    /// An `int`. What is too large for one is cut off, as it is on Linux.
    fn atoi(text: *const c_char) -> c_int {
        // SAFETY: the caller's promise.
        unsafe { whole_at(text, core::ptr::null_mut(), 10) }.signed() as c_int
    }

    fn atol(text: *const c_char) -> i64 {
        // SAFETY: the caller's promise.
        unsafe { whole_at(text, core::ptr::null_mut(), 10) }.signed()
    }

    fn atoll(text: *const c_char) -> i64 {
        // SAFETY: the caller's promise.
        unsafe { whole_at(text, core::ptr::null_mut(), 10) }.signed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error;

    fn text(text: &str) -> std::ffi::CString {
        std::ffi::CString::new(text).unwrap()
    }

    /// The number, how many bytes of the text it is, and what is in `errno` then.
    fn double(from: &str) -> (f64, usize, c_int) {
        let from = text(from);
        let mut end = core::ptr::null_mut();
        error::set(0);
        // SAFETY: a text, and a place for its end.
        let value = unsafe { strtod(from.as_ptr(), &raw mut end) };
        (value, end as usize - from.as_ptr() as usize, error::get())
    }

    #[test]
    fn floating_point_numbers_are_read_to_where_they_end() {
        assert_eq!(double("  -1.5e3x"), (-1500.0, 8, 0));
        assert_eq!(double("0x1.8p1."), (3.0, 7, 0));
        assert_eq!(double("0x"), (0.0, 1, 0));
        assert_eq!(double("1e"), (1.0, 1, 0));
        assert_eq!(double(".5.5"), (0.5, 2, 0));
        assert_eq!(double("12.p"), (12.0, 3, 0));
        assert_eq!(double("inFinity"), (f64::INFINITY, 8, 0));
        assert_eq!(double("-infi"), (f64::NEG_INFINITY, 4, 0));
        for nothing in ["", "  ", "-", ".", "e1", "-.e1", "x"] {
            assert_eq!(double(nothing), (0.0, 0, 0), "{nothing}");
        }
        let (value, length, _) = double("nan(12)3");
        assert!(value.is_nan() && length == 7);
    }

    #[test]
    fn numbers_that_have_no_room_say_so() {
        assert_eq!(double("1e309"), (f64::INFINITY, 5, ERANGE));
        assert_eq!(double("-0x1p1024"), (f64::NEG_INFINITY, 9, ERANGE));
        assert_eq!(double("1e-400"), (0.0, 6, ERANGE));
        assert_eq!(double("0e999"), (0.0, 5, 0));
        // Half of the bits of this one are lost, and none of the next.
        assert_eq!(double("1e-320"), (1e-320, 6, ERANGE));
        assert_eq!(double("0x1p-1074"), (5e-324, 9, 0));
        // SAFETY: texts.
        let single = |from: &str| unsafe { strtof(text(from).as_ptr(), core::ptr::null_mut()) };
        assert_eq!(single("1e39"), f32::INFINITY);
        assert_eq!(single("0x1.000001p-150"), f32::from_bits(1));
        assert_eq!(single("0x1p-150"), 0.0);
        // Halfway between two, and a little more or less. By way of a `double` the second would be as the first.
        assert_eq!(single("1.000000178813934326171875001"), 1.0000002);
        assert_eq!(single("1.00000017881393432617187499"), 1.0000001);
    }

    #[test]
    fn whole_numbers_are_read_in_every_base() {
        let long = |from: &str, base| {
            let from = text(from);
            let mut end = core::ptr::null_mut();
            error::set(0);
            // SAFETY: as above.
            let value = unsafe { strtol(from.as_ptr(), &raw mut end, base) };
            (value, end as usize - from.as_ptr() as usize, error::get())
        };
        assert_eq!(long(" -0x1fg", 0), (-31, 6, 0));
        assert_eq!(long("0x", 16), (0, 1, 0));
        assert_eq!(long("0779", 0), (0o77, 3, 0));
        assert_eq!(long("Zz", 36), (35 * 37, 2, 0));
        assert_eq!(long("+", 10), (0, 0, 0));
        assert_eq!(long("9", 8), (0, 0, 0));
        assert_eq!(long("1", 1), (0, 0, EINVAL));
        assert_eq!(long("99999999999999999999z", 10), (i64::MAX, 20, ERANGE));
        assert_eq!(long("-9223372036854775809", 10), (i64::MIN, 20, ERANGE));
        // SAFETY: as above.
        unsafe {
            assert_eq!(strtoul(text("-1").as_ptr(), core::ptr::null_mut(), 10), u64::MAX);
            assert_eq!((atoi(text(" 42 ").as_ptr()), atol(text("-7").as_ptr()), atof(text("2.5m").as_ptr())), (42, -7, 2.5));
        }
    }
}
