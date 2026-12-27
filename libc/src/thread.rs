//! `_Thread_local`: what each thread has of its own.
//!
//! There is one thread, so there is one of each such variable, and it could as well be an ordinary one. The compiler
//! does not know that. It is told to ask a function where the variable is each time (`-femulated-tls`), because
//! the other way needs memory that somebody prepares before the program starts, and the system does that for no program.

use core::alloc::Layout;
use core::ffi::c_void;

use crate::print::say;
use crate::{signal, system};

/// What the compiler makes for each variable.
#[repr(C)]
pub struct Variable {
    bytes: usize,
    alignment: usize,
    /// Where the variable is, as soon as somebody has asked for it: this is for the library to use.
    place: *mut u8,
    /// What is in it at first. No address if that is zeros.
    start: *const u8,
}

exported! {
    /// Where this variable is.
    fn __emutls_get_address(variable: *mut Variable) -> *mut c_void {
        // SAFETY: the compiler hands over what it has made, and nobody else touches that.
        let variable = unsafe { &mut *variable };
        if variable.place.is_null() {
            // SAFETY: the compiler says how large the variable is and what is in it. (Clang knows structures with nothing in
            // them, and there is no memory of no bytes.)
            unsafe {
                variable.place = system::memory(Layout::from_size_align_unchecked(variable.bytes.max(1), variable.alignment));
                if variable.place.is_null() {
                    say(format_args!("there is no memory for a variable of a thread\n"));
                    signal::end_by(signal::SIGABRT);
                }
                if variable.start.is_null() {
                    variable.place.write_bytes(0, variable.bytes);
                } else {
                    variable.place.copy_from_nonoverlapping(variable.start, variable.bytes);
                }
            }
        }
        variable.place.cast()
    }
}

#[cfg(test)]
mod tests {
    use core::ptr::{null, null_mut};

    use super::*;

    #[test]
    fn a_variable_is_made_once_with_what_belongs_into_it() {
        let start = 77u64;
        for (start, wanted) in [((&raw const start).cast(), 77), (null(), 0)] {
            let mut variable = Variable { bytes: 8, alignment: 64, place: null_mut(), start };
            // SAFETY: that is what the compiler makes for a `u64`.
            unsafe {
                let place = __emutls_get_address(&raw mut variable).cast::<u64>();
                assert_eq!((place.read(), place as usize % 64), (wanted, 0));
                place.write(5);
                assert_eq!(__emutls_get_address(&raw mut variable).cast::<u64>().read(), 5);
                std::alloc::dealloc(place.cast(), Layout::new::<u64>().align_to(64).unwrap());
            }
        }
    }

    /// Two variables with nothing in them have a place each all the same.
    #[test]
    fn a_variable_without_bytes_has_an_address() {
        let mut variables = [(); 2].map(|()| Variable { bytes: 0, alignment: 1, place: null_mut(), start: null() });
        // SAFETY: that is what the compiler makes for a structure with nothing in it.
        let places = variables.each_mut().map(|variable| unsafe { __emutls_get_address(variable) });
        assert!(!places[0].is_null() && !places[1].is_null() && places[0] != places[1]);
        for place in places {
            // SAFETY: each has the one byte that was asked for.
            unsafe { std::alloc::dealloc(place.cast(), Layout::new::<u8>()) };
        }
    }
}
