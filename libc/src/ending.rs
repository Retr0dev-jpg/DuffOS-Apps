//! What a program asks of what surrounds it: its environment, the Command Prompt, and its end.

use alloc::vec::Vec;
use core::ffi::{c_char, c_int};
use core::ptr::null_mut;

use crate::error::{self, EINVAL};
use crate::only::{Place, only};
use crate::print::text_at;
use crate::{stdio, system};

/// A function that is called at the end.
type AtEnd = unsafe extern "C" fn();

only! {
    /// What is to be called at the end, the last one first.
    static AT_END: Vec<AtEnd> = Vec::new();
    /// The list of the variables, with a zero behind the last one.
    static ENVIRONMENT: *mut *mut c_char = null_mut();
}

/// Keeps the list of the variables for `getenv`.
///
/// # Safety
///
/// It has a text `NAME=value` for each, and a zero behind the last one, and stays there as long as the program runs.
pub unsafe fn keep_environment(variables: *mut *mut c_char) {
    // SAFETY: nobody has a reference to it.
    unsafe { ENVIRONMENT.place().write(variables) };
}

/// Ends the program as it wants to end: its functions for that are called, and what it has written
/// goes where it belongs.
///
/// # Safety
///
/// What the program has named are functions that take nothing.
pub unsafe fn end(code: c_int) -> ! {
    // SAFETY: the reference is gone before the function is called, which can name another one.
    while let Some(function) = unsafe { &mut *AT_END.place() }.pop() {
        // SAFETY: the caller's promise.
        unsafe { function() };
    }
    stdio::close_all();
    system::exit(code)
}

exported! {
    /// The value of a variable, as it was when the program started.
    fn getenv(name: *const c_char) -> *mut c_char {
        // SAFETY: the caller's promise.
        let name = unsafe { text_at(name) };
        // SAFETY: the list is what `keep_environment` was given, or there is none.
        unsafe {
            let mut next = ENVIRONMENT.place().read();
            while !next.is_null() && !next.read().is_null() {
                let variable = text_at(next.read());
                if !name.is_empty() && variable.strip_prefix(name).is_some_and(|rest| rest.starts_with(b"=")) {
                    return next.read().add(name.len() + 1);
                }
                next = next.add(1);
            }
        }
        null_mut()
    }

    /// Has the Command Prompt do something, and waits for it. It has the input, the output and the errors of this
    /// program. What this one has written and still keeps to itself comes later, as everywhere: `fflush` helps.
    fn system(command: *const c_char) -> c_int {
        if command.is_null() {
            return system::has_prompt().into();
        }
        // SAFETY: the caller's promise.
        let Ok(command) = core::str::from_utf8(unsafe { text_at(command) }) else {
            error::set(EINVAL);
            return -1;
        };
        system::run_prompt(command).unwrap_or_else(|error| {
            error::told(error);
            -1
        })
    }

    /// Has a function called at the end, before those that were named earlier.
    fn atexit(function: AtEnd) -> c_int {
        // SAFETY: the reference is gone at the end of the line.
        let list = unsafe { &mut *AT_END.place() };
        let has_room = list.try_reserve(1).is_ok();
        if has_room {
            list.push(function);
        }
        (!has_room).into()
    }

    fn exit(code: c_int) -> ! {
        // SAFETY: the caller's promise.
        unsafe { end(code) }
    }
}

/// C's `_Exit`: ends the program at once.
#[cfg_attr(not(test), unsafe(export_name = "_Exit"))]
#[cfg_attr(test, unsafe(export_name = "duffos__Exit"))]
extern "C" fn end_at_once(code: c_int) -> ! {
    system::exit(code)
}

#[cfg(test)]
mod tests {
    use core::ffi::CStr;

    use duffos_sdk::abi::handle;

    use super::*;
    use crate::system::{ends, with};

    #[test]
    fn variables_are_found_by_their_whole_name() {
        let mut list: Vec<_> = [c"HOME=/Home", c"LAST=a=b", c"HOMELAND=x", c"EMPTY="].map(|text| text.as_ptr().cast_mut()).into();
        list.push(null_mut());
        let value = |name: &CStr| {
            // SAFETY: a text goes there, and one or nothing comes back.
            let found = unsafe { getenv(name.as_ptr()) };
            (!found.is_null()).then(|| unsafe { CStr::from_ptr(found) }.to_str().unwrap())
        };
        assert_eq!(value(c"HOME"), None);
        // SAFETY: the list lives as long as this test asks for something in it.
        unsafe { keep_environment(list.as_mut_ptr()) };
        assert_eq!([c"HOME", c"LAST", c"EMPTY", c"HOM", c"", c"HOMELAND"].map(value), [
            Some("/Home"), Some("a=b"), Some(""), None, None, Some("x"),
        ]);
    }

    #[test]
    fn functions_for_the_end_are_called_the_last_one_first() {
        unsafe extern "C" fn first() {
            // SAFETY: the pattern wants nothing.
            unsafe { stdio::puts(c"first".as_ptr()) };
        }
        unsafe extern "C" fn last() {
            // SAFETY: the same, and another function for the end.
            unsafe {
                stdio::puts(c"last".as_ptr());
                atexit(one_more);
            }
        }
        unsafe extern "C" fn one_more() {
            // SAFETY: the same.
            unsafe { stdio::puts(c"one more".as_ptr()) };
        }
        with(|system| (0..3).for_each(|_| system.begin(handle::FILE, handle::WRITE, b"")));
        let output = with(|system| system.contents(handle::OUTPUT));
        // SAFETY: those are functions for this.
        unsafe {
            assert_eq!((atexit(first), atexit(last)), (0, 0));
            assert_eq!(ends(|| end(3)), 3);
        }
        assert_eq!(*output.borrow(), b"last\none more\nfirst\n");
        // Everything is closed.
        assert_eq!(with(|system| system.open()), 0);
    }

    #[test]
    fn a_command_goes_to_the_prompt() {
        with(|system| (0..3).for_each(|_| system.begin(handle::FILE, handle::WRITE, b"")));
        // SAFETY: texts, or nothing.
        unsafe {
            assert_eq!(system(core::ptr::null()), 1);
            assert_eq!(system(c"dir /Home".as_ptr()), 9);
            assert_eq!((system(c"\xFF".as_ptr()), error::get()), (-1, EINVAL));
        }
        assert_eq!(with(|system| system.written(handle::OUTPUT)), "dir /Home");
    }
}
