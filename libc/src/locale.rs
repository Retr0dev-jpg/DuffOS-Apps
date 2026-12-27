//! `locale.h`: there is the locale "C", which every C library has, and no other.
//!
//! A program that has been brought here speaks the language it was written in. What its library would change with a
//! locale is a comma in the place of a point and the names of the days, and with that also what the program writes into
//! files for other programs.

use core::ffi::{CStr, c_char, c_int};

use crate::print::text_at;

/// The name of the locale, and of what is in use.
const NAME: &CStr = c"C";
/// The largest number that a category has: `LC_ALL`.
const LAST_CATEGORY: c_int = 6;

/// C's `struct lconv`, with the layout of Linux.
#[repr(C)]
pub struct Conventions {
    decimal_point: *const c_char,
    /// What there is none of in this locale: from the thousands to the sign of a negative amount of money.
    others: [*const c_char; 9],
    /// Fourteen numbers that nobody has set.
    numbers: [u8; 14],
}

// SAFETY: the pointers are to constants, and nobody changes them.
unsafe impl Sync for Conventions {}

const EMPTY: *const c_char = c"".as_ptr();
/// What C has in the place of a number that is not set: `CHAR_MAX`.
const NOT_SET: u8 = i8::MAX as u8;

static CONVENTIONS: Conventions = Conventions { decimal_point: c".".as_ptr(), others: [EMPTY; 9], numbers: [NOT_SET; 14] };

exported! {
    /// Which locale is in use, or that another one is to be. There is only the one, by the names it has everywhere.
    fn setlocale(category: c_int, name: *const c_char) -> *mut c_char {
        // SAFETY: the caller's promise.
        let is_known = name.is_null() || matches!(unsafe { text_at(name) }, b"" | b"C" | b"POSIX");
        if is_known && (0..=LAST_CATEGORY).contains(&category) { NAME.as_ptr().cast_mut() } else { core::ptr::null_mut() }
    }

    /// What numbers look like. C hands out a pointer that nobody may write to.
    fn localeconv() -> *mut Conventions {
        (&raw const CONVENTIONS).cast_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_one_locale() {
        let set = |category, name: Option<&CStr>| {
            // SAFETY: a text or nothing goes in, and the same comes out.
            unsafe {
                let set = setlocale(category, name.map_or(core::ptr::null(), CStr::as_ptr));
                (!set.is_null()).then(|| CStr::from_ptr(set))
            }
        };
        assert_eq!([None, Some(c""), Some(c"C"), Some(c"POSIX")].map(|name| set(LAST_CATEGORY, name)), [Some(NAME); 4]);
        assert_eq!((set(0, Some(c"it_IT")), set(7, None), set(-1, None)), (None, None, None));
        // SAFETY: what comes back is a constant.
        let conventions = unsafe { &*localeconv() };
        assert_eq!(size_of_val(conventions), 96);
        // SAFETY: a text.
        assert_eq!(unsafe { CStr::from_ptr(conventions.decimal_point) }, c".");
        assert!(conventions.numbers.iter().all(|number| *number == 127));
        assert!(conventions.others.iter().all(|text| *text == EMPTY));
    }
}
