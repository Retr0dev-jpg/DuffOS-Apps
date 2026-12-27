//! The C library of DuffOS: what a program that is written in C finds under the names of
//! the C standard, `malloc` and `printf` and the others.
//!
//! It is here so that programs that others have written can be brought to DuffOS
//! (`cargo xtask port`, the folder `ports`). Programs of DuffOS itself are written in Rust, on the SDK,
//! and so is this library: it stands on the SDK as well, and everything that runs is Rust, but for
//! a few lines of assembly where C needs something that Rust has no words for ([`variadic`], [`jump`]).
//!
//! Of what POSIX has beyond the C standard there is only what a port has needed (`unistd.h`).
//!
//! The headers in the folder `include` say what there is. They are in C, because that is what a compiler for C
//! reads, and they hold declarations only. (There is no other C in the repositories but a program that calls all
//! of this, `tests/every`, for the tests.) What this library
//! has not is not declared and is missing when a program is linked: nothing here pretends. The
//! headers that only name types and limits (`stddef.h`, `stdint.h`, `limits.h`, `float.h`, `stdarg.h`,
//! `stdbool.h`) come with the compiler.
//!
//! # How a program in C has to be compiled
//!
//! * `long double` is `double` (`-mlong-double-64`): Rust knows no number of 80 bits. A program
//!   that is compiled without the switch would leave such numbers where nobody here looks for them, so the headers
//!   that name the type refuse to be compiled then, with words that say so.
//! * So that it can run at any address (`-fPIE`), like every program of DuffOS.
//! * Numbers of constants and the layout of structures are those of Linux on this processor. That
//!   helps with tables that somebody has generated there; it is no promise that a program of Linux would run.
//!
//! # What is not like elsewhere
//!
//! * There is one thread: no header has a way to start another one. What the library has once
//!   ([`only::Only`]) needs no lock for that reason.
//! * The stack has 1 MiB, as on Windows, and not 8 MiB as on most Linux systems (`start.rs`).
//! * There is one locale, "C", and the texts of `strerror` are English, whatever language the user has.
//! * Nothing sends a program a signal but the program itself ([`signal`]).
//! * `clock` counts the time on the wall ([`time`]).
//! * Nothing runs before `main`. A program with functions that a compiler has been told to call there
//!   (`__attribute__((constructor))`, which is not in the standard) is refused when it is made: the system starts no program
//!   whose linker has left such work.
//!
//! # Safety
//!
//! What is called from C takes what the C standard says it takes: a text is a pointer to bytes that end
//! with a zero, memory that is written to belongs to the caller and is large enough, a `FILE *` came from
//! `fopen` and was not closed. Nobody can check that, so all of these functions are `unsafe`, and what
//! their comments call "the caller's promise" is this.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[macro_use]
mod exported;

mod character;
mod ending;
mod error;
mod jump;
mod locale;
mod math;
mod memory;
mod number;
mod only;
mod print;
mod random;
mod signal;
mod sort;
#[cfg(not(test))]
mod start;
mod stdio;
mod system;
mod text;
mod thread;
mod time;
mod variadic;

#[cfg(test)]
mod tests;
