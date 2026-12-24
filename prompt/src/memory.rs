//! Test builds of the system only: the commands `crash memory ...`, which look at the memory
//! of the kernel, and take it away.
//!
//! * `crash memory back`: a file of some megabytes is written in one go and read again, for
//!   which the kernel needs a piece of memory as large, and then says what of it has not come back.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_sdk::files::{self as fs, WriteMode};
use duffos_shell::Env;

use crate::Session;
use crate::crash::{free_memory, print_lost};

/// How large the file of `crash memory back` is.
const FILE_BYTES: usize = 8 << 20;
const FILE: &str = "/Home/large-piece.bin";

/// Carries out what comes behind `crash memory`.
pub fn command(words: &str, session: &mut Session) {
    let answer = match words {
        "back" => comes_back(session),
        _ => Err(String::from("it is \"back\"")),
    };
    match answer {
        Ok(text) => session.print(&text),
        Err(why) => session.print(&format!("crash memory {words}: {why}\n")),
    }
}

/// Has the kernel take large pieces of memory, and looks whether it gives them back. The first
/// time is not counted: the tables of the pages stay.
fn comes_back(session: &mut Session) -> Result<String, String> {
    write_and_read()?;
    let before = free_memory().map_err(|error| error.message().to_string())?;
    write_and_read()?;
    print_lost(session, before);
    Ok(format!("The kernel has had {} MiB at a time for a file.\n", FILE_BYTES >> 20))
}

fn write_and_read() -> Result<(), String> {
    let mut data = Vec::new();
    data.try_reserve_exact(FILE_BYTES).map_err(|_| "there is no memory for the file")?;
    data.extend((0..FILE_BYTES).map(|index| (index / 251) as u8));
    fs::write(FILE, &data, WriteMode::Replace).map_err(|error| error.to_string())?;
    data.fill(0);
    let read = fs::read_at(FILE, 0, &mut data).map_err(|error| error.to_string())?;
    fs::remove(FILE).map_err(|error| error.to_string())?;
    if read == FILE_BYTES && data.iter().enumerate().all(|(index, &byte)| byte == (index / 251) as u8) {
        Ok(())
    } else {
        Err("THE FILE IS ANOTHER ONE".into())
    }
}
