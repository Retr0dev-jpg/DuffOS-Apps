//! `curl`: fetches what an address on the web names, to the screen or into
//! a file. The command `curl` of the Command Prompt starts it.
//!
//! ```text
//! curl.app [-I] [-C] [-o <file>] <address>
//! ```
//!
//! It is a program of its own and not a part of the prompt because it reads
//! what strangers send, and because the kernel carries a copy of the prompt
//! with it, which is to stay small. What it does is in `duffos_fetch::curl`,
//! which is tested on the build machine; here is only its way to the system.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec::Vec;

use duffos_fetch::curl::{self, Place};
use duffos_sdk::web::{Connection, Files};
use duffos_sdk::{env, io, time};

duffos_sdk::program! {
    main: main,
    id: "curl",
    name: "curl",
    version: env!("CARGO_PKG_VERSION"),
    // It reads what strangers send. So it is held to these, although it is a program of the system: it
    // connects, and the file that it writes is the one that somebody has named behind it.
    asks: "network",
}

/// Who it says it is.
const AGENT: &str = concat!("curl (DuffOS ", env!("CARGO_PKG_VERSION"), ")");

/// The output of the program.
struct Output {
    /// Whether what was written last ended a line.
    at_line_start: bool,
    /// Nobody takes the output any more.
    closed: bool,
}

impl Place for Output {
    fn output(&mut self, bytes: &[u8]) {
        if let Some(&last) = bytes.last() {
            self.closed |= io::write(bytes).is_err();
            self.at_line_start = last == b'\n';
        }
    }

    fn say(&mut self, line: &str) {
        self.output(format!("{line}\n").as_bytes());
    }

    fn complain(&mut self, line: &str) {
        let break_first = if self.at_line_start { "" } else { "\n" };
        self.output(format!("{break_first}curl: {line}\n").as_bytes());
    }

    // A program that is being ended does not get as far as to ask: every wait
    // for the network ends then.
    fn stopped(&mut self) -> bool {
        self.closed
    }

    fn now_ms(&mut self) -> u64 {
        time::uptime_ms()
    }
}

fn main() -> i32 {
    let words: Vec<&str> = env::arguments().collect();
    let mut output = Output { at_line_start: true, closed: false };
    curl::run(&mut Connection::new(), &mut Files, &mut output, &words, AGENT)
}
