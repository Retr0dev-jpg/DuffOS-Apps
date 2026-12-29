//! `errno.h`: what went wrong, as a number, and `strerror`, the words for it.
//!
//! The numbers and the words are those of Linux, because programs look for them: for
//! `ENOENT`, and a test of theirs for "No such file or directory".

use core::ffi::{CStr, c_char, c_int};

use duffos_sdk::Error;

use crate::only::{Place, only};
use crate::print::Limited;

/// The numbers that the library itself sets, or that programs ask for by name, with their
/// words. `include/errno.h` has the same ones.
macro_rules! numbers {
    ($($name:ident = $number:literal, $words:literal;)*) => {
        $(pub const $name: c_int = $number;)*

        /// The words for a number.
        const fn words(number: c_int) -> Option<&'static CStr> {
            match number {
                0 => Some(c"Success"),
                $($name => Some($words),)*
                _ => None,
            }
        }

        /// All of them, for the test that looks into the header.
        #[cfg(test)]
        pub const ALL: &[(&str, c_int)] = &[$((stringify!($name), $name)),*];
    };
}

numbers! {
    EPERM = 1, c"Operation not permitted";
    ENOENT = 2, c"No such file or directory";
    ESRCH = 3, c"No such process";
    EINTR = 4, c"Interrupted system call";
    EIO = 5, c"Input/output error";
    ENXIO = 6, c"No such device or address";
    E2BIG = 7, c"Argument list too long";
    ENOEXEC = 8, c"Exec format error";
    EBADF = 9, c"Bad file descriptor";
    ECHILD = 10, c"No child processes";
    EAGAIN = 11, c"Resource temporarily unavailable";
    ENOMEM = 12, c"Cannot allocate memory";
    EACCES = 13, c"Permission denied";
    EFAULT = 14, c"Bad address";
    EBUSY = 16, c"Device or resource busy";
    EEXIST = 17, c"File exists";
    EXDEV = 18, c"Invalid cross-device link";
    ENODEV = 19, c"No such device";
    ENOTDIR = 20, c"Not a directory";
    EISDIR = 21, c"Is a directory";
    EINVAL = 22, c"Invalid argument";
    ENFILE = 23, c"Too many open files in system";
    EMFILE = 24, c"Too many open files";
    ENOTTY = 25, c"Inappropriate ioctl for device";
    EFBIG = 27, c"File too large";
    ENOSPC = 28, c"No space left on device";
    ESPIPE = 29, c"Illegal seek";
    EROFS = 30, c"Read-only file system";
    EPIPE = 32, c"Broken pipe";
    EDOM = 33, c"Numerical argument out of domain";
    ERANGE = 34, c"Numerical result out of range";
    ENAMETOOLONG = 36, c"File name too long";
    ENOSYS = 38, c"Function not implemented";
    ENOTEMPTY = 39, c"Directory not empty";
    EOVERFLOW = 75, c"Value too large for defined data type";
    EILSEQ = 84, c"Invalid or incomplete multibyte or wide character";
    ENOTSUP = 95, c"Operation not supported";
    ETIMEDOUT = 110, c"Connection timed out";
}

/// The number for an error of the system.
pub fn number_of(error: Error) -> c_int {
    match error {
        Error::NotFound => ENOENT,
        Error::NotAFolder => ENOTDIR,
        Error::IsAFolder => EISDIR,
        Error::AlreadyExists => EEXIST,
        Error::FolderNotEmpty => ENOTEMPTY,
        Error::NameTooLong => ENAMETOOLONG,
        Error::InvalidName | Error::IntoItself | Error::BadArgument => EINVAL,
        Error::NotAllowed | Error::VolumeLocked => EACCES,
        Error::RootFolder | Error::InUse => EBUSY,
        Error::NoSpace | Error::TooManyFiles => ENOSPC,
        Error::FileTooLarge => EFBIG,
        Error::ReadOnlyVolume => EROFS,
        Error::OtherVolume => EXDEV,
        Error::Unsupported | Error::NotOffered => ENOTSUP,
        Error::NotMounted | Error::DiskRemoved | Error::NoSuchDevice | Error::DeviceGone => ENODEV,
        Error::BadHandle => EBADF,
        Error::TooManyOpen => EMFILE,
        Error::BrokenPipe => EPIPE,
        Error::NoMemory => ENOMEM,
        Error::BadAddress => EFAULT,
        Error::BadText => EILSEQ,
        Error::BadCall => ENOSYS,
        Error::Interrupted => EINTR,
        Error::TimedOut | Error::DiskTimeout => ETIMEDOUT,
        Error::Busy | Error::TooManyPrograms | Error::TooManyThreads => EAGAIN,
        Error::NoSuchProgram => ESRCH,
        Error::NotAProgram => ENOEXEC,
        // What is left is a disk that has failed, and what no function of this library asks for.
        _ => EIO,
    }
}

only! {
    /// The number that `errno` stands for.
    static NUMBER: c_int = 0;
}

/// Keeps what went wrong for the program to look at.
pub fn set(number: c_int) {
    // SAFETY: nobody has a reference to it, here or in C.
    unsafe { NUMBER.place().write(number) };
}

/// The same for an error of the system.
pub fn told(error: Error) {
    set(number_of(error));
}

/// The number as it is.
pub fn get() -> c_int {
    // SAFETY: as in `set`.
    unsafe { NUMBER.place().read() }
}

/// The longest text there is for a number that nobody knows.
const UNKNOWN_BYTES: usize = 32;

only! {
    /// What `strerror` answers for a number that it does not know.
    static UNKNOWN: [u8; UNKNOWN_BYTES] = [0; UNKNOWN_BYTES];
}

/// The words for a number: for one that is not known they stand until the next such call.
pub fn describe(number: c_int) -> *const c_char {
    if let Some(words) = words(number) {
        return words.as_ptr();
    }
    let place = UNKNOWN.place();
    // SAFETY: the bytes are ours, and this reference is gone when the function is left. C
    // forbids a program to write to them, and to keep them for longer than until the next call.
    let mut text = Limited::new(unsafe { &mut *place });
    let _ = core::fmt::write(&mut text, format_args!("Unknown error {number}"));
    text.finish();
    place.cast()
}

exported! {
    /// Where `errno` is.
    fn __errno_location() -> *mut c_int {
        NUMBER.place()
    }

    /// The words for an error.
    fn strerror(number: c_int) -> *mut c_char {
        describe(number).cast_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_has_its_words_and_the_others_say_theirs() {
        let words = |number| {
            // SAFETY: what comes back is a text.
            unsafe { CStr::from_ptr(strerror(number)) }.to_str().unwrap().to_owned()
        };
        assert_eq!(words(0), "Success");
        assert_eq!(words(ENOENT), "No such file or directory");
        assert_eq!(words(1234), "Unknown error 1234");
        assert_eq!(words(i32::MIN), "Unknown error -2147483648");
        assert!(ALL.iter().all(|&(_, number)| !words(number).starts_with("Unknown")));
    }

    /// The numbers of the build machine, where that is a Linux.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[test]
    fn the_words_are_those_of_linux() {
        unsafe extern "C" {
            fn strerror(number: c_int) -> *mut c_char;
        }
        for &(name, number) in ALL {
            // SAFETY: the C library of this machine answers with a text that stands until the next call.
            let theirs = unsafe { CStr::from_ptr(strerror(number)) };
            assert_eq!(words(number), Some(theirs), "{name}");
        }
    }
}
