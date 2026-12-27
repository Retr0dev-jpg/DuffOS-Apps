//! `string.h`: texts that end with a zero byte, and rows of bytes.
//!
//! `memcpy`, `memmove`, `memset`, `memcmp` and `strlen` are not here: the SDK has them, because the
//! compiler for Rust counts on them as well (`support.rs` there).

use core::ffi::{c_char, c_int, c_void};

use crate::only::{Place, only};
use crate::print::text_at;

/// The byte at this place of a text.
///
/// # Safety
///
/// No byte in front of it is the end of the text.
unsafe fn byte(text: *const c_char, at: usize) -> u8 {
    // SAFETY: the caller's promise.
    unsafe { text.add(at).cast::<u8>().read() }
}

/// Where two texts are different, or where both end, in their first `most` bytes: the byte of each there.
///
/// # Safety
///
/// Both end with a zero byte, or are that long.
unsafe fn difference(one: *const c_char, other: *const c_char, most: usize) -> c_int {
    for at in 0..most {
        // SAFETY: up to here both were the same, and none was at its end.
        let (a, b) = unsafe { (byte(one, at), byte(other, at)) };
        if a != b || a == 0 {
            return c_int::from(a) - c_int::from(b);
        }
    }
    0
}

/// How many bytes from the beginning on are all wanted, up to the end of the text at the most.
///
/// # Safety
///
/// The text ends with a zero byte.
unsafe fn length_of(text: *const c_char, wanted: impl Fn(u8) -> bool) -> usize {
    let mut length = 0;
    loop {
        // SAFETY: no byte in front of this one was the end.
        let next = unsafe { byte(text, length) };
        if next == 0 || !wanted(next) {
            return length;
        }
        length += 1;
    }
}

/// Copies a text, but no more than `most` bytes of it, and says how many bytes that were. The end is not among
/// them.
///
/// # Safety
///
/// `from` ends with a zero byte or has that many bytes, and there is room for them at `to`, somewhere else.
unsafe fn copy(to: *mut c_char, from: *const c_char, most: usize) -> usize {
    for at in 0..most {
        // SAFETY: no byte in front of this one was the end, and the caller promises the room.
        unsafe {
            let next = byte(from, at);
            if next == 0 {
                return at;
            }
            to.add(at).cast::<u8>().write(next);
        }
    }
    most
}

only! {
    /// Where `strtok` goes on.
    static GOES_ON: *mut c_char = core::ptr::null_mut();
}

exported! {
    fn memchr(place: *const c_void, wanted: c_int, count: usize) -> *mut c_void {
        for at in 0..count {
            // SAFETY: C allows to read up to the byte that is found, which can be nearer than `count`.
            if unsafe { byte(place.cast(), at) } == wanted as u8 {
                return place.wrapping_byte_add(at).cast_mut();
            }
        }
        core::ptr::null_mut()
    }

    fn strcpy(to: *mut c_char, from: *const c_char) -> *mut c_char {
        // SAFETY: the caller promises room for the text and its end.
        unsafe {
            let length = copy(to, from, usize::MAX);
            to.add(length).write(0);
        }
        to
    }

    /// Fills all of the `count` bytes, with zeros behind the text. If that is as long or longer, there is no zero
    /// behind it: that is C's, and a common mistake.
    fn strncpy(to: *mut c_char, from: *const c_char, count: usize) -> *mut c_char {
        // SAFETY: the caller promises room for `count` bytes.
        unsafe {
            let length = copy(to, from, count);
            to.add(length).write_bytes(0, count - length);
        }
        to
    }

    fn strcat(to: *mut c_char, from: *const c_char) -> *mut c_char {
        // SAFETY: the caller promises room for both texts and the end.
        unsafe {
            let start = to.add(length_of(to, |_| true));
            let length = copy(start, from, usize::MAX);
            start.add(length).write(0);
        }
        to
    }

    /// Adds `count` bytes of the text at the most, and an end.
    fn strncat(to: *mut c_char, from: *const c_char, count: usize) -> *mut c_char {
        // SAFETY: the caller promises room for the text, `count` bytes and the end.
        unsafe {
            let start = to.add(length_of(to, |_| true));
            let length = copy(start, from, count);
            start.add(length).write(0);
        }
        to
    }

    fn strcmp(one: *const c_char, other: *const c_char) -> c_int {
        // SAFETY: the caller's promise.
        unsafe { difference(one, other, usize::MAX) }
    }

    fn strncmp(one: *const c_char, other: *const c_char, count: usize) -> c_int {
        // SAFETY: the caller's promise.
        unsafe { difference(one, other, count) }
    }

    /// In the order of the locale, and in "C" that is the one of the bytes.
    fn strcoll(one: *const c_char, other: *const c_char) -> c_int {
        // SAFETY: the caller's promise.
        unsafe { difference(one, other, usize::MAX) }
    }

    /// A text that `strcmp` puts in the order that `strcoll` has: here it is the text itself. Returns how long
    /// it is, and if that does not fit, what is at `to` is not to be used.
    fn strxfrm(to: *mut c_char, from: *const c_char, count: usize) -> usize {
        // SAFETY: the caller's promise: a text, and room for `count` bytes.
        unsafe {
            let length = length_of(from, |_| true);
            if count > 0 {
                let copied = copy(to, from, count - 1);
                to.add(copied).write(0);
            }
            length
        }
    }

    /// The first place of the character. The zero byte at the end can be looked for as well.
    fn strchr(text: *const c_char, wanted: c_int) -> *mut c_char {
        // SAFETY: the caller's promise; the place found is in the text or its end.
        unsafe {
            let at = length_of(text, |byte| byte != wanted as u8);
            if byte(text, at) == wanted as u8 { text.add(at).cast_mut() } else { core::ptr::null_mut() }
        }
    }

    /// The last one.
    fn strrchr(text: *const c_char, wanted: c_int) -> *mut c_char {
        // SAFETY: the caller's promise; no place but the text and its end is looked at.
        unsafe {
            let end = length_of(text, |_| true);
            let found = (0..=end).rev().find(|&at| byte(text, at) == wanted as u8);
            found.map_or(core::ptr::null_mut(), |at| text.add(at).cast_mut())
        }
    }

    fn strspn(text: *const c_char, of: *const c_char) -> usize {
        // SAFETY: the caller's promise.
        let of = Set::new(unsafe { text_at(of) });
        // SAFETY: the same.
        unsafe { length_of(text, |byte| of.has(byte)) }
    }

    fn strcspn(text: *const c_char, until: *const c_char) -> usize {
        // SAFETY: the caller's promise.
        let until = Set::new(unsafe { text_at(until) });
        // SAFETY: the same.
        unsafe { length_of(text, |byte| !until.has(byte)) }
    }

    fn strpbrk(text: *const c_char, any: *const c_char) -> *mut c_char {
        // SAFETY: the caller's promise; the place is in the text or at its end.
        unsafe {
            let at = strcspn(text, any);
            if byte(text, at) == 0 { core::ptr::null_mut() } else { text.add(at).cast_mut() }
        }
    }

    fn strstr(text: *const c_char, wanted: *const c_char) -> *mut c_char {
        // SAFETY: the caller's promise; the place that is found is in the text.
        unsafe { find(text, text_at(wanted)).map_or(core::ptr::null_mut(), |at| text.add(at).cast_mut()) }
    }

    /// The next piece of a text between these characters, which are written over. With no text it goes on with the
    /// one from the last time.
    fn strtok(text: *mut c_char, between: *const c_char) -> *mut c_char {
        let goes_on = GOES_ON.place();
        // SAFETY: the caller's promise: a text of his, the first time or before. What is kept is a place
        // in it, or nothing if it was at its end.
        unsafe {
            let text = if text.is_null() { goes_on.read() } else { text };
            if text.is_null() {
                return text;
            }
            let start = text.add(strspn(text, between));
            let end = start.add(strcspn(start, between));
            if start == end {
                goes_on.write(core::ptr::null_mut());
                return core::ptr::null_mut();
            }
            if end.read() == 0 {
                goes_on.write(core::ptr::null_mut());
            } else {
                end.write(0);
                goes_on.write(end.add(1));
            }
            start
        }
    }
}

/// Which bytes are in a text, one bit each.
struct Set([u64; 4]);

impl Set {
    fn new(text: &[u8]) -> Self {
        let mut bits = [0; 4];
        text.iter().for_each(|byte| bits[usize::from(byte >> 6)] |= 1 << (byte & 63));
        Self(bits)
    }

    fn has(&self, byte: u8) -> bool {
        self.0[usize::from(byte >> 6)] >> (byte & 63) & 1 == 1
    }
}

/// Where the second text is in the first one, which is read no further than that. The time it takes grows with the
/// length of both together, not with one times the other: for each beginning of what is wanted, this knows
/// how much of it can still be right when the next byte is wrong.
///
/// # Safety
///
/// The text ends with a zero byte.
unsafe fn find(text: *const c_char, wanted: &[u8]) -> Option<usize> {
    /// For these there is room on the stack. Longer ones are compared at each place, which takes long only in
    /// a text that somebody has made for that.
    const KEPT: usize = 256;
    if wanted.is_empty() {
        return Some(0);
    }
    if wanted.len() > KEPT {
        for at in 0.. {
            // SAFETY: the place is not behind the end, and neither of the two is read behind its own end.
            unsafe {
                if difference(text.add(at), wanted.as_ptr().cast(), wanted.len()) == 0 {
                    return Some(at);
                }
                if byte(text, at) == 0 {
                    return None;
                }
            }
        }
    }
    let mut still_right = [0u8; KEPT];
    let step = |still_right: &[u8; KEPT], mut right: usize, next: u8| {
        while right > 0 && wanted[right] != next {
            right = still_right[right - 1].into();
        }
        if wanted[right] == next { right + 1 } else { 0 }
    };
    for at in 1..wanted.len() {
        // As many as there are in front of this place at the most, and those fit into a byte.
        still_right[at] = step(&still_right, still_right[at - 1].into(), wanted[at]) as u8;
    }
    let (mut at, mut right) = (0, 0);
    loop {
        // SAFETY: no byte in front of this one was the end.
        let next = unsafe { byte(text, at) };
        if next == 0 {
            return None;
        }
        at += 1;
        right = step(&still_right, right, next);
        if right == wanted.len() {
            return Some(at - right);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{CStr, CString};

    use super::*;
    use crate::tests::Chance;

    /// A text of a few letters, so that much in it is the same.
    fn any(chance: &mut Chance, most: u64) -> Vec<u8> {
        (0..chance.below(most)).map(|_| chance.one_of(b"ab\xFF")).collect()
    }

    fn place(found: *const c_char, text: &CStr) -> Option<usize> {
        (!found.is_null()).then(|| found as usize - text.as_ptr() as usize)
    }

    /// Each function next to the same in Rust, which has slices for it.
    #[test]
    fn everything_is_found_where_it_is() {
        let mut chance = Chance(8);
        for _ in 0..20_000 {
            let (text, other) = (any(&mut chance, 30), any(&mut chance, 5));
            let (one, two) = (CString::new(text.clone()).unwrap(), CString::new(other.clone()).unwrap());
            let (a, b) = (one.as_ptr(), two.as_ptr());
            let byte = chance.one_of(b"abc\xFF");
            let count = chance.below(6) as usize;
            // SAFETY: both are texts.
            unsafe {
                let at = |found: *mut c_char| place(found, &one);
                let found = if other.is_empty() { Some(0) } else { text.windows(other.len()).position(|part| part == other) };
                assert_eq!(at(strstr(a, b)), found);
                assert_eq!(at(strchr(a, byte.into())), text.iter().position(|next| *next == byte));
                assert_eq!(at(strrchr(a, byte.into())), text.iter().rposition(|next| *next == byte));
                assert_eq!(at(strchr(a, 0)), Some(text.len()));
                assert_eq!(at(strrchr(a, 0)), Some(text.len()));
                assert_eq!(at(memchr(a.cast(), byte.into(), text.len()).cast()), text.iter().position(|next| *next == byte));
                assert_eq!(at(strpbrk(a, b)), text.iter().position(|next| other.contains(next)));
                assert_eq!(strspn(a, b), text.iter().take_while(|next| other.contains(next)).count());
                assert_eq!(strcspn(a, b), text.iter().take_while(|next| !other.contains(next)).count());
                let order = |number: c_int| number.cmp(&0);
                assert_eq!(order(strcmp(a, b)), text.cmp(&other));
                assert_eq!(order(strcoll(a, b)), text.cmp(&other));
                let front = |text: &[u8]| text[..text.len().min(count)].to_vec();
                assert_eq!(order(strncmp(a, b, count)), front(&text).cmp(&front(&other)));
            }
        }
    }

    #[test]
    fn a_long_text_is_found_in_a_longer_one() {
        let (mut text, wanted) = (vec![b'a'; 3000], CString::new([vec![b'a'; 300], vec![b'b']].concat()).unwrap());
        let find = |text: &[u8]| {
            let text = CString::new(text).unwrap();
            // SAFETY: both are texts.
            place(unsafe { strstr(text.as_ptr(), wanted.as_ptr()) }, &text)
        };
        assert_eq!(find(&text), None);
        text[2000] = b'b';
        assert_eq!(find(&text), Some(1700));
    }

    #[test]
    fn texts_are_copied_and_added_with_their_ends() {
        let mut room = [b'x'; 12];
        let to = room.as_mut_ptr().cast::<c_char>();
        // SAFETY: here and below, there is room for what is written.
        unsafe {
            assert_eq!(strcpy(to, c"Anna".as_ptr()), to);
            assert_eq!(strcat(to, c", Eve".as_ptr()), to);
            assert_eq!(&room, b"Anna, Eve\0xx");
            strncpy(to, c"Bruno".as_ptr(), 8);
            assert_eq!(&room, b"Bruno\0\0\0e\0xx");
            strncpy(to, c"Anna".as_ptr(), 2);
            assert_eq!(&room, b"Anuno\0\0\0e\0xx");
            strncat(to, c"abc".as_ptr(), 2);
            assert_eq!(&room, b"Anunoab\0e\0xx");
            strncat(to, c"c".as_ptr(), 20);
            assert_eq!(CStr::from_ptr(to), c"Anunoabc");
            assert_eq!((strxfrm(to, c"Eve".as_ptr(), 2), &room[..3]), (3, b"E\0u".as_slice()));
            assert_eq!(strxfrm(core::ptr::null_mut(), c"Eve".as_ptr(), 0), 3);
        }
    }

    #[test]
    fn a_text_is_taken_apart() {
        let mut text = *b"  one, two,,three \0";
        let next = |start: Option<&mut [u8]>, between: &CStr| {
            // SAFETY: the text stays where it is until all of it is taken.
            unsafe {
                let piece = strtok(start.map_or(core::ptr::null_mut(), |text| text.as_mut_ptr().cast()), between.as_ptr());
                (!piece.is_null()).then(|| CStr::from_ptr(piece).to_str().unwrap().to_owned())
            }
        };
        assert_eq!(next(Some(&mut text), c" ,").as_deref(), Some("one"));
        assert_eq!(next(None, c",").as_deref(), Some(" two"));
        assert_eq!(next(None, c", ").as_deref(), Some("three"));
        assert_eq!((next(None, c" "), next(None, c" ")), (None, None));
    }
}
