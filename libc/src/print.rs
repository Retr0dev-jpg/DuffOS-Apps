//! `printf` and its relatives: text that is put together as another text says.
//!
//! [`format()`] goes through that text and hands what comes of it to a [`Sink`]: the memory of the program or a
//! file. How a floating-point number is written is in [`crate::number::shown`].

use core::ffi::{CStr, c_char, c_int, c_void};
use core::fmt;

use crate::error::{self, EILSEQ, EINVAL, EOVERFLOW};
use crate::number::shown::{Shape, Written, written};
use crate::stdio::{self, File};
use crate::variadic::{VaList, variadic};

/// Where text goes that is put together.
pub trait Sink {
    /// Takes these bytes. `false` if that was not possible: then nothing more is offered.
    fn put(&mut self, bytes: &[u8]) -> bool;
}

/// Memory of a given size that ends with a zero byte. What does not fit is thrown away.
pub struct Limited<'a> {
    room: &'a mut [u8],
    used: usize,
    is_cut: bool,
}

impl<'a> Limited<'a> {
    pub fn new(room: &'a mut [u8]) -> Self {
        Self { room, used: 0, is_cut: false }
    }

    /// Puts the zero byte there and says how many bytes there are in front of it.
    pub fn finish(self) -> usize {
        if let Some(end) = self.room.get_mut(self.used) {
            *end = 0;
        }
        self.used
    }

    /// Whether everything has fitted so far.
    pub fn holds_all(&self) -> bool {
        !self.is_cut
    }
}

impl Sink for Limited<'_> {
    fn put(&mut self, bytes: &[u8]) -> bool {
        // One byte is kept for the end.
        let free = self.room.len().saturating_sub(self.used + 1);
        let fits = bytes.len().min(free);
        self.room[self.used..self.used + fits].copy_from_slice(&bytes[..fits]);
        self.used += fits;
        self.is_cut |= fits < bytes.len();
        true
    }
}

impl fmt::Write for Limited<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.put(text.as_bytes());
        Ok(())
    }
}

/// Memory whose size only the program knows, as `sprintf` is given it.
struct Endless {
    next: *mut u8,
}

impl Sink for Endless {
    fn put(&mut self, bytes: &[u8]) -> bool {
        // SAFETY: the caller of `sprintf` promises that there is room for all of the text.
        unsafe {
            self.next.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            self.next = self.next.add(bytes.len());
        }
        true
    }
}

/// Counts what goes by. More than an `int` can count is an error in C.
struct Counted<'a> {
    sink: &'a mut dyn Sink,
    count: usize,
}

/// Why the rest of a text was not written.
enum Stop {
    /// The sink takes no more, and has said why in `errno`.
    Sink,
    TooLong,
    /// The text ends in the middle of a `%`.
    HalfSaid,
    /// A wide character whose number is that of none.
    NoCharacter,
}

/// As much as is written at a time of a character that is repeated.
const PIECE: usize = 32;

impl Counted<'_> {
    fn put(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        self.room_for(bytes.len())?;
        self.count += bytes.len();
        if bytes.is_empty() || self.sink.put(bytes) { Ok(()) } else { Err(Stop::Sink) }
    }

    fn room_for(&self, bytes: usize) -> Result<(), Stop> {
        if bytes > c_int::MAX as usize - self.count { Err(Stop::TooLong) } else { Ok(()) }
    }

    fn repeat(&mut self, byte: u8, mut times: usize) -> Result<(), Stop> {
        // Nothing of it is written if it cannot all be.
        self.room_for(times)?;
        while times > 0 {
            let now = times.min(PIECE);
            self.put(&[byte; PIECE][..now])?;
            times -= now;
        }
        Ok(())
    }
}

/// What stands between a `%` and the letter that says what it is about.
#[derive(Clone, Copy, Default)]
struct Spec {
    left: bool,
    plus: bool,
    blank: bool,
    other_form: bool,
    zeros: bool,
    width: usize,
    precision: Option<usize>,
}

/// How long an argument is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Length {
    Char,
    Short,
    Int,
    /// `l`, `ll`, `j`, `z` and `t`: all of them are 64 bits here.
    Long,
    /// `L`: a `long double`, which is a `double` here.
    Double,
}

/// A number that is ready to be written, but for the blanks or zeros that fill its width.
struct Piece<'a> {
    /// A sign, or `0x`, or both: zeros come behind it.
    front: &'a [u8],
    /// Zeros in front of the digits that belong to the number.
    zeros: usize,
    digits: &'a [u8],
    /// Zeros behind them, and what comes then.
    more_zeros: usize,
    end: &'a [u8],
}

impl<'a> Piece<'a> {
    fn text(digits: &'a [u8]) -> Self {
        Self { front: b"", zeros: 0, digits, more_zeros: 0, end: b"" }
    }
}

impl Spec {
    /// Writes this in the width there is to be: `fills` says whether zeros can fill it.
    fn write(&self, piece: &Piece<'_>, fills: bool, to: &mut Counted<'_>) -> Result<(), Stop> {
        let parts = [piece.front.len(), piece.zeros, piece.digits.len(), piece.more_zeros, piece.end.len()];
        // None of them is as large as half of what can be counted.
        let missing = self.width.saturating_sub(parts.iter().sum());
        let (before, inside, behind) = match () {
            () if self.left => (0, 0, missing),
            () if self.zeros && fills => (0, missing, 0),
            () => (missing, 0, 0),
        };
        to.repeat(b' ', before)?;
        to.put(piece.front)?;
        to.repeat(b'0', inside)?;
        to.repeat(b'0', piece.zeros)?;
        to.put(piece.digits)?;
        to.repeat(b'0', piece.more_zeros)?;
        to.put(piece.end)?;
        to.repeat(b' ', behind)
    }

    /// The sign of a number that has one.
    fn sign(&self, is_negative: bool) -> &'static [u8] {
        match () {
            () if is_negative => b"-",
            () if self.plus => b"+",
            () if self.blank => b" ",
            () => b"",
        }
    }

    /// Writes a whole number: `front` stands before its digits.
    fn whole(&self, front: &[u8], value: u64, base: u64, capital: bool, to: &mut Counted<'_>) -> Result<(), Stop> {
        // As many digits as the largest number has in base 8.
        let mut room = [0; 22];
        let digits = digits_of(value, base, capital, &mut room);
        // Zero with no digits at all is nothing.
        let digits = if value == 0 && self.precision == Some(0) { &[][..] } else { digits };
        let mut zeros = self.precision.unwrap_or(0).saturating_sub(digits.len());
        if base == 8 && self.other_form && zeros == 0 && digits.first() != Some(&b'0') {
            zeros = 1;
        }
        let piece = Piece { front, zeros, ..Piece::text(digits) };
        self.write(&piece, self.precision.is_none(), to)
    }

    fn floating(&self, value: f64, letter: u8, to: &mut Counted<'_>) -> Result<(), Stop> {
        let shape = match letter.to_ascii_lowercase() {
            b'e' => Shape::Exponent,
            b'f' => Shape::Fixed,
            b'g' => Shape::Shorter,
            _ => Shape::Hexadecimal,
        };
        let mut room = [0; crate::number::shown::MOST_BYTES];
        let Written { digits, zeros, end } =
            written(value.abs(), shape, self.precision, self.other_form, letter.is_ascii_uppercase(), &mut room);
        let sign = self.sign(value.is_sign_negative());
        // With base 16 the zeros that fill the width come behind the `0x`.
        let is_number = value.is_finite();
        let mut front = [0; 3];
        front[..sign.len()].copy_from_slice(sign);
        let mut front_bytes = sign.len();
        if shape == Shape::Hexadecimal && is_number {
            front[front_bytes..front_bytes + 2].copy_from_slice(if letter == b'A' { b"0X" } else { b"0x" });
            front_bytes += 2;
        }
        let piece = Piece { front: &front[..front_bytes], zeros: 0, digits, more_zeros: zeros, end };
        self.write(&piece, is_number, to)
    }
}

/// The digits of a number.
fn digits_of(mut value: u64, base: u64, capital: bool, room: &mut [u8; 22]) -> &[u8] {
    let letters: &[u8; 16] = if capital { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let mut at = room.len();
    loop {
        at -= 1;
        room[at] = letters[(value % base) as usize];
        value /= base;
        if value == 0 {
            return &room[at..];
        }
    }
}

/// Goes through the text that says what is to be written.
struct Pattern {
    next: *const u8,
}

impl Pattern {
    /// The byte that comes next. It stays there.
    fn peek(&self) -> u8 {
        // SAFETY: the text ends with a zero byte, and nobody goes on behind that.
        unsafe { self.next.read() }
    }

    fn skip(&mut self) {
        // SAFETY: as in `peek`: there was another byte than zero.
        self.next = unsafe { self.next.add(1) };
    }

    fn takes(&mut self, byte: u8) -> bool {
        let found = self.peek() == byte;
        if found {
            self.skip();
        }
        found
    }

    /// The bytes up to the next `%` or to the end.
    fn plain(&mut self) -> &'static [u8] {
        let start = self.next;
        let mut count = 0;
        while !matches!(self.peek(), 0 | b'%') {
            self.skip();
            count += 1;
        }
        // SAFETY: these bytes were read just now. The program does not change them before the function is
        // over that was given them, and nobody keeps them for longer.
        unsafe { core::slice::from_raw_parts(start, count) }
    }

    /// A number, or an argument in its place; a negative one is handed on as it is.
    ///
    /// # Safety
    ///
    /// If the next byte is `*`, the next argument is an `int`.
    unsafe fn number(&mut self, arguments: &mut VaList) -> i64 {
        if self.takes(b'*') {
            // SAFETY: the caller says so.
            return unsafe { arguments.word() } as i32 as i64;
        }
        let mut value = 0i64;
        while self.peek().is_ascii_digit() {
            // More than any text can have is as good as the most there is.
            value = (value * 10 + i64::from(self.peek() - b'0')).min(i64::from(c_int::MAX) + 1);
            self.skip();
        }
        value
    }

    /// What stands behind a `%`, up to the letter.
    ///
    /// # Safety
    ///
    /// The arguments are what the text says.
    unsafe fn spec(&mut self, arguments: &mut VaList) -> (Spec, Length) {
        let mut spec = Spec::default();
        loop {
            match self.peek() {
                b'-' => spec.left = true,
                b'+' => spec.plus = true,
                b' ' => spec.blank = true,
                b'#' => spec.other_form = true,
                b'0' => spec.zeros = true,
                // Digits in groups, of which the locale "C" has none.
                b'\'' => {}
                _ => break,
            }
            self.skip();
        }
        // SAFETY: here and for the precision, the caller says what the arguments are.
        let width = unsafe { self.number(arguments) };
        spec.left |= width < 0;
        spec.width = width.unsigned_abs() as usize;
        if self.takes(b'.') {
            // SAFETY: as above.
            spec.precision = usize::try_from(unsafe { self.number(arguments) }).ok();
        }
        let length = match self.peek() {
            b'h' => {
                self.skip();
                if self.takes(b'h') { Length::Char } else { Length::Short }
            }
            b'l' => {
                self.skip();
                self.takes(b'l');
                Length::Long
            }
            b'j' | b'z' | b't' => {
                self.skip();
                Length::Long
            }
            b'L' => {
                self.skip();
                Length::Double
            }
            _ => Length::Int,
        };
        (spec, length)
    }
}

/// A whole number that was passed, made as long as the text says it is.
fn signed(word: u64, length: Length) -> i64 {
    match length {
        Length::Char => i64::from(word as i8),
        Length::Short => i64::from(word as i16),
        Length::Int => i64::from(word as i32),
        Length::Long | Length::Double => word as i64,
    }
}

fn unsigned(word: u64, length: Length) -> u64 {
    match length {
        Length::Char => u64::from(word as u8),
        Length::Short => u64::from(word as u16),
        Length::Int => u64::from(word as u32),
        Length::Long | Length::Double => word,
    }
}

/// Writes the text at an address, at most `most` bytes of it.
///
/// # Safety
///
/// It ends with a zero byte or has that many bytes, or the address is zero.
unsafe fn text(spec: &Spec, address: *const c_char, to: &mut Counted<'_>) -> Result<(), Stop> {
    const NOTHING: &[u8] = b"(null)";
    let most = spec.precision.unwrap_or(usize::MAX);
    let bytes = if address.is_null() {
        // As it is on Linux: all of this or nothing.
        if most < NOTHING.len() { &[] } else { NOTHING }
    } else {
        let mut length = 0;
        // SAFETY: no byte behind the end, or behind the most that is asked for, is read.
        while length < most && unsafe { address.add(length).read() } != 0 {
            length += 1;
        }
        // SAFETY: these bytes were read just now.
        unsafe { core::slice::from_raw_parts(address.cast(), length) }
    };
    spec.write(&Piece::text(bytes), false, to)
}

/// A wide character, C's `wchar_t`: a number of 32 bits, and here the one that Unicode has for it.
fn wide_character(number: u32) -> Result<char, Stop> {
    char::from_u32(number).ok_or(Stop::NoCharacter)
}

/// Writes the text of wide characters at an address in UTF-8, as all texts of DuffOS are: at most as many bytes of it as the
/// precision says, and no half character.
///
/// # Safety
///
/// It ends with a zero or has more characters than are asked for.
unsafe fn wide_text(spec: &Spec, address: *const u32, to: &mut Counted<'_>) -> Result<(), Stop> {
    let most = spec.precision.unwrap_or(usize::MAX);
    let (mut count, mut bytes) = (0, 0);
    while bytes < most {
        // SAFETY: nothing behind the end is read, or behind the most that is asked for.
        let number = unsafe { address.add(count).read() };
        let length = wide_character(number)?.len_utf8();
        if number == 0 || length > most - bytes {
            break;
        }
        (count, bytes) = (count + 1, bytes + length);
    }
    let missing = spec.width.saturating_sub(bytes);
    to.repeat(b' ', if spec.left { 0 } else { missing })?;
    for index in 0..count {
        // SAFETY: these were read just now.
        let character = wide_character(unsafe { address.add(index).read() })?;
        to.put(character.encode_utf8(&mut [0; 4]).as_bytes())?;
    }
    to.repeat(b' ', if spec.left { missing } else { 0 })
}

/// Writes everything that `pattern` says.
///
/// # Safety
///
/// As for [`format()`].
unsafe fn all_of(pattern: *const c_char, arguments: &mut VaList, to: &mut Counted<'_>) -> Result<(), Stop> {
    let mut pattern = Pattern { next: pattern.cast() };
    loop {
        to.put(pattern.plain())?;
        let start = pattern.next;
        if !pattern.takes(b'%') {
            return Ok(());
        }
        // SAFETY: here and below, the caller says that the arguments are what the text wants.
        let (spec, length) = unsafe { pattern.spec(arguments) };
        let letter = pattern.peek();
        if letter == 0 {
            return Err(Stop::HalfSaid);
        }
        pattern.skip();
        match letter {
            b'd' | b'i' => {
                // SAFETY: as above.
                let value = signed(unsafe { arguments.word() }, length);
                spec.whole(spec.sign(value < 0), value.unsigned_abs(), 10, false, to)?;
            }
            b'u' | b'o' | b'x' | b'X' => {
                // SAFETY: as above.
                let value = unsigned(unsafe { arguments.word() }, length);
                let front: &[u8] = match letter {
                    b'x' if spec.other_form && value != 0 => b"0x",
                    b'X' if spec.other_form && value != 0 => b"0X",
                    _ => b"",
                };
                let base = match letter {
                    b'u' => 10,
                    b'o' => 8,
                    _ => 16,
                };
                spec.whole(front, value, base, letter == b'X', to)?;
            }
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => {
                // SAFETY: as above.
                spec.floating(unsafe { arguments.floating() }, letter, to)?;
            }
            b'c' if length == Length::Int => {
                // SAFETY: as above.
                let character = unsafe { arguments.word() } as u8;
                spec.write(&Piece::text(&[character]), false, to)?;
            }
            b'c' if length == Length::Long => {
                // SAFETY: as above.
                let character = wide_character(unsafe { arguments.word() } as u32)?;
                spec.write(&Piece::text(character.encode_utf8(&mut [0; 4]).as_bytes()), false, to)?;
            }
            b's' if length == Length::Int => {
                // SAFETY: as above.
                unsafe { text(&spec, arguments.word() as *const c_char, to) }?;
            }
            b's' if length == Length::Long => {
                // SAFETY: as above. No address at all is written as with `%s`.
                match unsafe { arguments.word() } as *const u32 {
                    address if address.is_null() => unsafe { text(&spec, address.cast(), to) }?,
                    address => unsafe { wide_text(&spec, address, to) }?,
                }
            }
            b'p' => {
                // SAFETY: as above.
                match unsafe { arguments.word() } {
                    0 => spec.write(&Piece::text(b"(nil)"), false, to)?,
                    address => {
                        let mut front = [0; 3];
                        let sign = spec.sign(false);
                        front[..sign.len()].copy_from_slice(sign);
                        front[sign.len()..sign.len() + 2].copy_from_slice(b"0x");
                        spec.whole(&front[..sign.len() + 2], address, 16, false, to)?;
                    }
                }
            }
            b'n' => {
                // SAFETY: as above.
                let place = unsafe { arguments.word() } as *mut c_void;
                // SAFETY: the caller says that there is a number of this length there, and it is his.
                unsafe {
                    match length {
                        Length::Char => place.cast::<i8>().write(to.count as i8),
                        Length::Short => place.cast::<i16>().write(to.count as i16),
                        Length::Int => place.cast::<i32>().write(to.count as i32),
                        Length::Long | Length::Double => place.cast::<i64>().write(to.count as i64),
                    }
                }
            }
            b'%' => to.put(b"%")?,
            // What has no meaning is written as it stands there, as it is on Linux.
            _ => {
                // SAFETY: both point into the same text, the second one behind the first.
                let bytes = unsafe { core::slice::from_raw_parts(start, pattern.next.offset_from_unsigned(start)) };
                to.put(bytes)?;
            }
        }
    }
}

/// Writes what comes of `pattern` and the arguments. Returns how many bytes that are, or -1 if it was
/// not possible, with the reason in `errno`.
///
/// # Safety
///
/// `pattern` ends with a zero byte, and the arguments are as many and of the kinds that it wants.
pub unsafe fn format(sink: &mut dyn Sink, pattern: *const c_char, arguments: &mut VaList) -> c_int {
    let mut counted = Counted { sink, count: 0 };
    // SAFETY: the caller's promise is the same.
    match unsafe { all_of(pattern, arguments, &mut counted) } {
        Ok(()) => counted.count as c_int,
        Err(stop) => {
            match stop {
                Stop::Sink => {}
                Stop::TooLong => error::set(EOVERFLOW),
                Stop::HalfSaid => error::set(EINVAL),
                Stop::NoCharacter => error::set(EILSEQ),
            }
            -1
        }
    }
}

/// What the functions below have in common, but for where the text goes. They are called from C with C's
/// `va_list`, and by the functions with any number of arguments with a pointer to the same.
macro_rules! with_a_list {
    ($($(#[$attribute:meta])* fn $name:ident($($argument:ident: $kind:ty),*) $body:block)*) => {$(
        $(#[$attribute])*
        #[cfg_attr(not(test), unsafe(no_mangle))]
        #[cfg_attr(test, unsafe(export_name = concat!("duffos_", stringify!($name))))]
        unsafe extern "sysv64" fn $name($($argument: $kind),*) -> c_int $body
    )*};
}

with_a_list! {
    /// To the output.
    fn vprintf(pattern: *const c_char, arguments: *mut VaList) {
        // SAFETY: the caller's promise, for the output of the program.
        unsafe { vfprintf(stdio::output(), pattern, arguments) }
    }

    /// To a file.
    fn vfprintf(file: *mut File, pattern: *const c_char, arguments: *mut VaList) {
        // SAFETY: the caller's promise: an open file, and arguments nobody else goes through meanwhile.
        unsafe { (*file).gather(|sink| format(sink, pattern, &mut *arguments)) }
    }

    /// Into memory that is large enough, as the caller says.
    fn vsprintf(to: *mut c_char, pattern: *const c_char, arguments: *mut VaList) {
        let mut sink = Endless { next: to.cast() };
        // SAFETY: the caller's promise. There is room for the zero byte as well.
        unsafe {
            let count = format(&mut sink, pattern, &mut *arguments);
            sink.next.write(0);
            count
        }
    }

    /// Into memory of `bytes` bytes. Returns how many it would have been if there were room for all of them.
    fn vsnprintf(to: *mut c_char, bytes: usize, pattern: *const c_char, arguments: *mut VaList) {
        // Some programs say that there is as much room as anybody can count. More than an `int` counts is never written.
        let bytes = bytes.min(c_int::MAX as usize + 1);
        // SAFETY: the caller's promise. With no bytes at all the pointer may be anything.
        let room = if bytes == 0 { &mut [][..] } else { unsafe { core::slice::from_raw_parts_mut(to.cast(), bytes) } };
        let mut sink = Limited::new(room);
        // SAFETY: the caller's promise.
        let count = unsafe { format(&mut sink, pattern, &mut *arguments) };
        sink.finish();
        count
    }
}

variadic! {
    /// `vprintf` with the arguments themselves.
    fn printf(_pattern: *const c_char; ...) = vprintf ["rsi", 8];
    /// `vfprintf` with the arguments themselves.
    fn fprintf(_file: *mut File, _pattern: *const c_char; ...) = vfprintf ["rdx", 16];
    /// `vsprintf` with the arguments themselves.
    fn sprintf(_to: *mut c_char, _pattern: *const c_char; ...) = vsprintf ["rdx", 16];
    /// `vsnprintf` with the arguments themselves.
    fn snprintf(_to: *mut c_char, _bytes: usize, _pattern: *const c_char; ...) = vsnprintf ["rcx", 24];
}

/// Writes the text of a message of the library itself. There is no use in saying that this has not worked.
pub fn say(words: fmt::Arguments<'_>) {
    let mut room = [0; 512];
    let mut text = Limited::new(&mut room);
    let _ = fmt::write(&mut text, words);
    let count = text.finish();
    let _ = crate::system::write(duffos_sdk::abi::handle::ERRORS, &room[..count]);
}

/// A text that C has handed over.
///
/// # Safety
///
/// It ends with a zero byte, and nobody changes it as long as it is used.
pub unsafe fn text_at<'a>(address: *const c_char) -> &'a [u8] {
    // SAFETY: the caller's promise.
    unsafe { CStr::from_ptr(address) }.to_bytes()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// `snprintf` as a program sees it: with any number of arguments.
    type Print = unsafe extern "sysv64" fn(*mut c_char, usize, *const c_char, ...) -> c_int;

    pub fn ours() -> Print {
        // SAFETY: that is what the function is, which only cannot be written so.
        unsafe { core::mem::transmute::<*const (), Print>(snprintf as *const ()) }
    }

    /// The same for `fprintf`.
    pub fn ours_to_file() -> unsafe extern "sysv64" fn(*mut File, *const c_char, ...) -> c_int {
        // SAFETY: as above.
        unsafe { core::mem::transmute::<*const (), _>(fprintf as *const ()) }
    }

    /// What `snprintf` makes of a pattern and its arguments.
    macro_rules! printed {
        ($pattern:expr $(, $argument:expr)*) => {{
            let mut room = [1u8; 600];
            // SAFETY: the arguments are those that the pattern wants.
            let count = unsafe { ours()(room.as_mut_ptr().cast(), 600, $pattern.as_ptr() $(, $argument)*) };
            let text = CStr::from_bytes_until_nul(&room).unwrap().to_str().unwrap().to_owned();
            assert_eq!(count, text.len() as c_int);
            text
        }};
    }

    #[test]
    fn numbers_and_texts_are_written_as_the_pattern_says() {
        assert_eq!(printed!(c""), "");
        assert_eq!(printed!(c"100%%"), "100%");
        assert_eq!(printed!(c"%d %i %u", -5i32, 7i32, u32::MAX), "-5 7 4294967295");
        assert_eq!(printed!(c"%5d|%-5d|%05d|%+d|% d", 42i32, 42i32, 42i32, 42i32, 42i32), "   42|42   |00042|+42| 42");
        assert_eq!(printed!(c"%.3d %8.3d %.0d.", 5i32, -5i32, 0i32), "005     -005 .");
        assert_eq!(printed!(c"%x %X %#x %#o %o", 255u32, 255u32, 255u32, 8u32, 8u32), "ff FF 0xff 010 10");
        assert_eq!(printed!(c"%hhd %hd %ld %lld %zu", 300i32, 70000i32, i64::MIN, -1i64, usize::MAX),
            "44 4464 -9223372036854775808 -1 18446744073709551615");
        assert_eq!(printed!(c"%c%s%.2s%5s%-5s|", 65i32, c"Bruno".as_ptr(), c"Eve".as_ptr(), c"ab".as_ptr(), c"cd".as_ptr()),
            "ABrunoEv   abcd   |");
        assert_eq!(printed!(c"%*d %-*d %.*f", 4i32, 1i32, 4i32, 2i32, 2i32, 2.3456f64), "   1 2    2.35");
        assert_eq!(printed!(c"%s %p", core::ptr::null::<c_char>(), core::ptr::null::<c_char>()), "(null) (nil)");
        assert_eq!(printed!(c"%p", 0x1234usize), "0x1234");
    }

    #[test]
    fn wide_characters_are_written_in_utf_8() {
        // "Zoë, 5 €" and a character of four bytes.
        let text: Vec<u32> = "Zoë, 5 €\u{1F600}\0".chars().map(u32::from).collect();
        assert_eq!(printed!(c"%ls|%d", text.as_ptr(), 7i32), "Zoë, 5 €\u{1F600}|7");
        // It is 15 bytes long.
        assert_eq!(printed!(c"%17ls|%-16ls|", text.as_ptr(), text.as_ptr()), "  Zoë, 5 €\u{1F600}|Zoë, 5 €\u{1F600} |");
        // The precision counts bytes, and a character that would be cut is left out.
        assert_eq!(printed!(c"%.2ls|%.3ls|%6.4ls|%-6.10ls|", text.as_ptr(), text.as_ptr(), text.as_ptr(), text.as_ptr()), "Zo|Zo|  Zoë|Zoë, 5 |");
        // Nothing is read behind what is asked for.
        assert_eq!(printed!(c"%.2ls%.0ls", text[..2].as_ptr(), text[..0].as_ptr()), "Zo");
        assert_eq!(printed!(c"%lc%4lc%-3lc|", 0x20ACu32, 0xEBu32, 65u32), "€  ëA  |");
        assert_eq!(printed!(c"%ls", core::ptr::null::<u32>()), "(null)");
        // Half of a pair of UTF-16 is no character.
        let (wrong, mut room) = ([65u32, 0xD800, 0], [0u8; 8]);
        // SAFETY: a text of wide characters, and room.
        let count = unsafe { ours()(room.as_mut_ptr().cast(), 8, c"%ls".as_ptr(), wrong.as_ptr()) };
        assert_eq!((count, error::get()), (-1, EILSEQ));
    }

    #[test]
    fn floating_point_numbers_are_written_as_the_pattern_says() {
        assert_eq!(printed!(c"%f %.0f %.0f %.1f", 1.5f64, 0.5f64, 1.5f64, 0.25f64), "1.500000 0 2 0.2");
        assert_eq!(printed!(c"%e %.2E %.0e %#.0e", 12345.678f64, 0.0f64, 5e-324f64, 1e10f64), "1.234568e+04 0.00E+00 5e-324 1.e+10");
        assert_eq!(printed!(c"%g %g %g %g %g", 0.0001f64, 0.00001f64, 123456.0f64, 1234567.0f64, 100.0f64), "0.0001 1e-05 123456 1.23457e+06 100");
        assert_eq!(printed!(c"%.14g %.17g %#g", 0.1f64, 0.1f64, 1.0f64), "0.1 0.10000000000000001 1.00000");
        assert_eq!(printed!(c"%a %A %.2a %a", 1.0f64, 255.5f64, 1.999f64, 0.0f64), "0x1p+0 0X1.FFP+7 0x2.00p+0 0x0p+0");
        assert_eq!(printed!(c"%f %F %05f %-5g|", f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY), "nan INF  -inf inf  |");
        assert_eq!(printed!(c"%Lf %La", 2.5f64, 0.5f64), "2.500000 0x1p-1");
        // Every digit of the largest number there is.
        assert_eq!(printed!(c"%f", f64::MAX), format!("{:.6}", f64::MAX));
    }

    #[test]
    fn a_text_that_is_too_long_is_cut_and_counted() {
        let mut room = [1u8; 8];
        // SAFETY: here and below, there is as much room as is said, and the arguments are those of the pattern.
        let count = unsafe { ours()(room.as_mut_ptr().cast(), 6, c"%s and %d".as_ptr(), c"Anna".as_ptr(), 12i32) };
        assert_eq!((count, &room), (11, b"Anna \0\x01\x01"));
        let count = unsafe { ours()(core::ptr::null_mut(), 0, c"%1000d".as_ptr(), 1i32) };
        assert_eq!(count, 1000);
        // As much room as can be said is no more than there is.
        // SAFETY: the text is as short as the room is large.
        let count = unsafe { ours()(room.as_mut_ptr().cast(), usize::MAX, c"%s".as_ptr(), c"Eve".as_ptr()) };
        assert_eq!((count, &room[..4]), (3, b"Eve\0".as_slice()));
        // More than an `int` can say is refused, and that without writing it first.
        let count = unsafe { ours()(room.as_mut_ptr().cast(), 8, c"%2147483647d ".as_ptr(), 1i32) };
        assert_eq!((count, error::get()), (-1, EOVERFLOW));
        let count = unsafe { ours()(room.as_mut_ptr().cast(), 8, c"50%".as_ptr()) };
        assert_eq!((count, error::get()), (-1, EINVAL));
    }

    #[test]
    fn how_much_was_written_can_be_asked_for_on_the_way() {
        let (mut one, mut other) = (0i32, [0i8; 2]);
        assert_eq!(printed!(c"Anna%n%5d%hhn", &raw mut one, 5i32, other.as_mut_ptr()), "Anna    5");
        assert_eq!((one, other), (4, [9, 0]));
    }
}
