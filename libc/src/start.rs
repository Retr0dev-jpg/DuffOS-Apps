//! From the start of the program to its `main`.

use alloc::ffi::CString;
use alloc::vec::Vec;
use core::ffi::{c_char, c_int};

use duffos_sdk::env;

use crate::ending::end;

unsafe extern "C" {
    /// Where a program in C begins.
    fn main(count: c_int, arguments: *mut *mut c_char, environment: *mut *mut c_char) -> c_int;
}

/// Makes the list that C wants: a pointer to each text, and a zero behind the last one. All of it stays there for as long
/// as the program runs, and belongs to the program.
fn list_of(texts: impl Iterator<Item = Vec<u8>>) -> Vec<*mut c_char> {
    // None of them has a zero byte inside: that is where the system has ended them.
    let texts = texts.filter_map(|text| CString::new(text).ok()).map(CString::into_raw);
    texts.chain([core::ptr::null_mut()]).collect()
}

/// What the SDK calls when the program starts (`duffos_sdk::program!` makes this for a program in Rust).
#[unsafe(no_mangle)]
extern "Rust" fn duffos_main() -> c_int {
    crate::time::begin();
    let path = env::path().as_bytes().to_vec();
    let mut arguments = list_of([path].into_iter().chain(env::arguments().map(|argument| argument.as_bytes().to_vec())));
    let environment = env::environment();
    let variables = environment.split(|byte| *byte == 0).filter(|variable| !variable.is_empty());
    let mut variables = list_of(variables.map(<[u8]>::to_vec));
    // SAFETY: this is the `main` of the program, called once, with what C says it gets. The two lists live until the
    // end, which does not come back.
    unsafe {
        crate::ending::keep_environment(variables.as_mut_ptr());
        let code = main(arguments.len() as c_int - 1, arguments.as_mut_ptr(), variables.as_mut_ptr());
        end(code)
    }
}
