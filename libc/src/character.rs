//! `ctype.h`: kinds of characters. In the locale "C" they are those of ASCII; every other byte is of
//! no kind.

use core::ffi::c_int;

/// What C takes for a blank: the bytes that `strtol` and the others pass over in front of a number.
pub const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

/// Whether the number is a byte and the byte is of a kind. C passes a character as an `int`, or `EOF`.
fn is(character: c_int, kind: impl Fn(&u8) -> bool) -> c_int {
    u8::try_from(character).is_ok_and(|byte| kind(&byte)).into()
}

exported! {
    fn isalnum(character: c_int) -> c_int {
        is(character, u8::is_ascii_alphanumeric)
    }

    fn isalpha(character: c_int) -> c_int {
        is(character, u8::is_ascii_alphabetic)
    }

    fn isblank(character: c_int) -> c_int {
        is(character, |byte| matches!(byte, b' ' | b'\t'))
    }

    fn iscntrl(character: c_int) -> c_int {
        is(character, u8::is_ascii_control)
    }

    fn isdigit(character: c_int) -> c_int {
        is(character, u8::is_ascii_digit)
    }

    fn isgraph(character: c_int) -> c_int {
        is(character, u8::is_ascii_graphic)
    }

    fn islower(character: c_int) -> c_int {
        is(character, u8::is_ascii_lowercase)
    }

    fn isprint(character: c_int) -> c_int {
        is(character, |byte| matches!(byte, b' '..=b'~'))
    }

    fn ispunct(character: c_int) -> c_int {
        is(character, u8::is_ascii_punctuation)
    }

    fn isspace(character: c_int) -> c_int {
        is(character, |byte| is_space(*byte))
    }

    fn isupper(character: c_int) -> c_int {
        is(character, u8::is_ascii_uppercase)
    }

    fn isxdigit(character: c_int) -> c_int {
        is(character, u8::is_ascii_hexdigit)
    }

    fn tolower(character: c_int) -> c_int {
        u8::try_from(character).map_or(character, |byte| byte.to_ascii_lowercase().into())
    }

    fn toupper(character: c_int) -> c_int {
        u8::try_from(character).map_or(character, |byte| byte.to_ascii_uppercase().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All that are of a kind, of everything that an `int` may be here.
    fn all(kind: unsafe extern "C" fn(c_int) -> c_int) -> String {
        // SAFETY: a number goes in, and one comes out.
        (-200..400).filter(|character| unsafe { kind(*character) } != 0).map(|byte| char::from_u32(byte as u32).unwrap()).collect()
    }

    #[test]
    fn every_character_is_of_its_kinds() {
        let visible: String = ('!'..='~').collect();
        let (letters, digits): (String, String) = visible.chars().filter(char::is_ascii_alphanumeric).partition(|c| !c.is_ascii_digit());
        assert_eq!(all(isgraph), visible);
        assert_eq!(all(isprint), format!(" {visible}"));
        assert_eq!((all(isalpha), all(isdigit)), (letters, digits.clone()));
        assert_eq!(all(isxdigit), format!("{digits}ABCDEFabcdef"));
        assert_eq!(all(isalnum).len(), 62);
        assert_eq!(all(ispunct).len(), 32);
        assert_eq!((all(isupper).as_str(), all(islower).as_str()), ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz"));
        assert_eq!((all(isspace).as_str(), all(isblank).as_str()), ("\t\n\u{b}\u{c}\r ", "\t "));
        assert_eq!(all(iscntrl).len(), 33);
    }

    #[test]
    fn only_letters_have_two_forms() {
        // SAFETY: as above.
        unsafe {
            assert_eq!((tolower(65), toupper(97), tolower(97), toupper(48)), (97, 65, 97, 48));
            assert_eq!((tolower(-1), toupper(-1), toupper(0xE0), tolower(1000)), (-1, -1, 0xE0, 1000));
        }
    }
}
