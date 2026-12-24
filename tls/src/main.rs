//! The library `tls`: encrypted connections, for every program that wants one.
//!
//! It is most of a megabyte that is the same for all of them: the protocol, the ciphers, and the list of
//! those who are trusted. All of it is in the crate `duffos-tls` of the system, which is tested on
//! the build machine; what the functions of the table do is written down where the table is,
//! in `duffos-abi`. Programs do not call them: the module `web` of the SDK does it for them.
//!
//! It is a program without a beginning. What it keeps while it works it asks the system for in the name
//! of the program that it is in.

#![no_std]
#![no_main]

use duffos_sdk::abi::TlsTable;
use duffos_sdk::random;
use duffos_tls::{NoRandom, Random};

duffos_sdk::library! {
    table: TlsTable = duffos_tls::table::<Numbers>(),
    id: "tls",
    name: "Encrypted connections",
    version: env!("CARGO_PKG_VERSION"),
}

/// The random numbers of the system, which nobody can guess.
struct Numbers;

impl Random for Numbers {
    fn fill(bytes: &mut [u8]) -> Result<(), NoRandom> {
        random::fill(bytes).map_err(|_| NoRandom)
    }
}
