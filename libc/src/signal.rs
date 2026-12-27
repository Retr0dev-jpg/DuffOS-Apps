//! `signal.h`: only `raise` and `abort` send signals.
//!
//! Elsewhere the system calls a function of the program when the user presses Ctrl+C or when the program divides by zero.
//! DuffOS ends a program then, and none of its code runs any more, so there is nothing that a signal
//! could be handed to. C allows that: a system need not send any signal by itself.

use core::ffi::c_int;

use crate::error::{self, EINVAL};
use crate::only::{Place, only};
use crate::system;

pub const SIGABRT: c_int = 6;
/// What a program can do something about: `SIGINT`, `SIGILL`, `SIGABRT`, `SIGFPE`, `SIGSEGV` and `SIGTERM`, with the numbers
/// of Linux.
const KNOWN: [c_int; 6] = [2, 4, SIGABRT, 8, 11, 15];

/// What stands for the usual end of the program, for nothing at all, and for a mistake, in the place of the address of a
/// function.
const USUAL: usize = 0;
const NOTHING: usize = 1;
const WRONG: usize = usize::MAX;

/// What a program ends with that ends by a signal: this and its number, as a shell says it.
const ENDED_BY: c_int = 128;

only! {
    /// What is to be done, for each of the known ones.
    static HANDLERS: [usize; KNOWN.len()] = [USUAL; KNOWN.len()];
}

/// Where it stands what is to be done about this signal.
fn place_of(number: c_int) -> Option<*mut usize> {
    let index = KNOWN.iter().position(|known| *known == number);
    if index.is_none() {
        error::set(EINVAL);
    }
    // SAFETY: the index is one of the array's.
    index.map(|index| unsafe { HANDLERS.place().cast::<usize>().add(index) })
}

/// Ends the program as a signal does that nobody has done anything about.
pub fn end_by(number: c_int) -> ! {
    system::exit(ENDED_BY + number)
}

/// Sends the program a signal. What it has said is to be done stays so for the next one.
///
/// # Safety
///
/// What the program has named is a function that takes the number of a signal.
unsafe fn send(number: c_int) -> c_int {
    let Some(place) = place_of(number) else { return -1 };
    // SAFETY: the place is ours, and nobody has a reference to it.
    match unsafe { place.read() } {
        USUAL => end_by(number),
        NOTHING => {}
        handler => {
            // SAFETY: the caller's promise.
            let handler = unsafe { core::mem::transmute::<usize, unsafe extern "C" fn(c_int)>(handler) };
            // SAFETY: it is a function of the program, called as it was made for.
            unsafe { handler(number) };
        }
    }
    0
}

/// Ends the program in the middle of what it does. A function that it has for this is called first, and it ends all the
/// same if that comes back.
///
/// # Safety
///
/// As for [`send`].
unsafe fn give_up() -> ! {
    // SAFETY: the caller's promise.
    unsafe { send(SIGABRT) };
    end_by(SIGABRT)
}

exported! {
    /// Says what is to be done about a signal, and answers what it was.
    fn signal(number: c_int, handler: usize) -> usize {
        // SAFETY: the place is ours, and nobody has a reference to it.
        place_of(number).map_or(WRONG, |place| unsafe { place.replace(handler) })
    }

    fn raise(number: c_int) -> c_int {
        // SAFETY: the caller's promise.
        unsafe { send(number) }
    }

    /// Ends the program at once. What it has written into files that are still open and is not there yet, is lost, as
    /// everywhere.
    fn abort() -> ! {
        // SAFETY: the caller's promise.
        unsafe { give_up() }
    }
}

/// What `assert` does when something is not so.
#[cfg_attr(not(test), unsafe(no_mangle))]
#[cfg_attr(test, unsafe(export_name = "duffos___assert_fail"))]
unsafe extern "C" fn __assert_fail(
    expression: *const core::ffi::c_char,
    file: *const core::ffi::c_char,
    line: core::ffi::c_uint,
    function: *const core::ffi::c_char,
) -> ! {
    // SAFETY: these are texts that the compiler has put there.
    let [expression, file, function] =
        [expression, file, function].map(|text| core::str::from_utf8(unsafe { crate::print::text_at(text) }).unwrap_or("?"));
    crate::print::say(format_args!("{file}:{line}: {function}: Assertion `{expression}' failed.\n"));
    // SAFETY: the caller's promise.
    unsafe { give_up() }
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use super::*;
    use crate::system::ends;

    std::thread_local! {
        static CAUGHT: Cell<c_int> = const { Cell::new(0) };
    }

    unsafe extern "C" fn catch(number: c_int) {
        CAUGHT.set(CAUGHT.get() * 100 + number);
    }

    #[test]
    fn a_signal_does_what_the_program_has_said() {
        let catches = catch as *const () as usize;
        // SAFETY: here and below, what is named is a function for this.
        unsafe {
            assert_eq!(signal(15, catches), USUAL);
            assert_eq!((raise(15), raise(15)), (0, 0));
            assert_eq!(signal(15, NOTHING), catches);
            assert_eq!(raise(15), 0);
            assert_eq!(CAUGHT.get(), 1515);
            assert_eq!(signal(15, USUAL), NOTHING);
            assert_eq!(ends(|| send(15)), 128 + 15);
        }
    }

    #[test]
    fn a_number_that_nobody_knows_is_refused() {
        // SAFETY: nothing is called.
        unsafe {
            assert_eq!((signal(9, NOTHING), error::get()), (WRONG, EINVAL));
            error::set(0);
            assert_eq!((raise(1000), error::get()), (-1, EINVAL));
        }
    }

    #[test]
    fn a_program_that_gives_up_ends_whatever_it_has_said() {
        // SAFETY: as above.
        unsafe {
            assert_eq!(ends(|| give_up()), 128 + SIGABRT);
            signal(SIGABRT, catch as *const () as usize);
            assert_eq!(ends(|| give_up()), 128 + SIGABRT);
            assert_eq!(CAUGHT.get(), SIGABRT);
        }
    }
}
