//! A program that does several things at the same time.
//!
//! ```text
//! threads.app                goes through what threads can do, and says of each
//!                            thing what came of it
//! threads.app load <s>       does all of it at once for so many seconds
//! threads.app eight          works with eight threads for a moment: the start and
//!                            the end of such a program
//! threads.app busy           eight threads that never come to an end
//! threads.app full-stack     one of them calls itself until its stack is full
//! threads.app fault          one of them reads through a null pointer
//! threads.app panic          one of them panics
//! threads.app alone          some that end without the program
//! ```
//!
//! It ends with code 0 if everything was as it has to be, and with 3 if not. The three before
//! the last one are ended by the system or by themselves, the others go with the one.

#![no_std]
#![no_main]

extern crate alloc;

mod checks;
mod ends;
mod load;

use duffos_sdk::{env, println};

duffos_sdk::program! {
    main: main,
    id: "threads",
    name: "Threads",
    version: env!("CARGO_PKG_VERSION"),
}

/// How many threads most of this is done with, on however many processors.
const THREADS: usize = 8;

fn main() -> i32 {
    let mut arguments = env::arguments();
    match arguments.next() {
        None => checks::all(),
        Some("load") => match arguments.next().and_then(|seconds| seconds.parse().ok()) {
            Some(seconds) => load::run(seconds),
            None => {
                println!("threads: a number of seconds is needed");
                1
            }
        },
        Some("eight") => ends::eight(),
        Some("busy") => ends::busy(),
        Some("full-stack") => ends::full_stack(),
        Some("fault") => ends::fault(),
        Some("panic") => ends::panics(),
        Some("alone") => ends::alone(),
        Some(other) => {
            println!("threads: there is nothing called {other}");
            1
        }
    }
}
