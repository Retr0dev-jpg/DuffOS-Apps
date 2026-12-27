//! Test builds of the system only: the commands `crash memory ...`, which look at the memory
//! of the kernel, and take it away.
//!
//! * `crash memory back`: a file of some megabytes is written in one go and read again, for
//!   which the kernel needs a piece of memory as large, and then says what of it has not come back.
//! * `crash memory end`: the kernel takes one megabyte after the other and keeps them, until the
//!   system has ended a program to have enough again.
//! * `crash memory most <ms>`: the kernel takes the largest piece that anybody could have of its memory, as
//!   for the file of a program, keeps it for so long, and gives it back. No program may have to go for that.
//! * `crash memory short <pages> <ms>`: the kernel takes so much at once that so many pages are missing
//!   from what it has to have left, or a program goes. Says whether one had to go.
//! * `crash memory refuse <per mille> [<first>]`: from now on, or from the request after the next
//!   `first` on, so many of a thousand requests that the kernel makes for memory find none,
//!   while the system is used as always. `crash memory refuse 0` ends that. Says how many that
//!   were since the last time.
//! * `crash memory trial <rounds>`: does in each round what a user and programs do, and says how much
//!   of it was done and how much was refused, which is no mistake while requests are.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::abi::Error;
use duffos_sdk::files::{self as fs, WriteMode};
use duffos_sdk::process::{self, Exit};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::system::{self, test};
use duffos_sdk::{clipboard, time};
use duffos_shell::Env;

use crate::Session;
use crate::crash::{free_memory, print_lost};

/// How large the file of `crash memory back` is.
const FILE_BYTES: usize = 8 << 20;
const FILE: &str = "/Home/large-piece.bin";

/// How much `crash memory end` has the kernel take at the most.
const MOST_MEGABYTES: u64 = 1024;
/// How long it waits after each megabyte: the system looks ten times a second.
const LOOK_MS: u64 = 250;

/// Carries out what comes behind `crash memory`.
pub fn command(words: &str, session: &mut Session) {
    let answer = match words {
        "back" => comes_back(session),
        "end" => take_until_a_program_ends(),
        _ => match words.split_once(' ') {
            Some(("most", ms)) => take_the_most(ms),
            Some(("short", numbers)) => take_too_much(numbers),
            Some(("refuse", numbers)) => refuse(numbers),
            Some(("trial", rounds)) => tries_everything(rounds),
            _ => Err(String::from(
                "it is \"back\", \"end\", \"most <ms>\", \"short <pages> <ms>\", \"refuse <per mille> [<first>]\" or \"trial <rounds>\"",
            )),
        },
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

fn take_until_a_program_ends() -> Result<String, String> {
    let before = system::memory().programs_ended;
    for _ in 0..MOST_MEGABYTES {
        let taken = test::take_memory(1).map_err(|error| error.message().to_string())?;
        time::sleep_ms(LOOK_MS).map_err(|error| error.message().to_string())?;
        if system::memory().programs_ended != before {
            return Ok(format!("The kernel has taken {taken} MiB, and the system has ended a program.\n"));
        }
    }
    Err("THE SYSTEM HAS NOT ENDED A PROGRAM".into())
}

fn take_the_most(ms: &str) -> Result<String, String> {
    let ms = ms.parse::<u64>().map_err(|_| "a number is needed")?;
    count_ended(|| test::take_the_most(ms))
}

fn take_too_much(numbers: &str) -> Result<String, String> {
    let numbers = numbers.split_once(' ').and_then(|(pages, ms)| pages.parse::<u64>().ok().zip(ms.parse::<u64>().ok()));
    let (pages, ms) = numbers.ok_or("two numbers are needed")?;
    count_ended(|| test::take_too_much(pages, ms))
}

/// Has the kernel take some memory and give it back, and says how many programs had to go meanwhile.
fn count_ended(take: impl Fn() -> Result<u64, Error>) -> Result<String, String> {
    let before = system::memory().programs_ended;
    let taken = take().map_err(|error| error.message().to_string())?;
    let ended = system::memory().programs_ended - before;
    Ok(format!("The kernel has had {taken} pages at once, and {ended} programs had to go for it.\n"))
}

fn refuse(numbers: &str) -> Result<String, String> {
    let mut numbers = numbers.split_whitespace().map(str::parse::<u32>);
    let (Some(Ok(per_mille)), first, None) = (numbers.next(), numbers.next().unwrap_or(Ok(0)), numbers.next()) else {
        return Err("one or two numbers are needed".into());
    };
    let first = first.map_err(|_| "the second one is not a number")?;
    let (small, larger) = test::refuse_memory(per_mille, first.into()).map_err(|error| error.message().to_string())?;
    Ok(format!("{small} small requests and {larger} larger ones have found no memory since the last time.\n"))
}

/// Programs whose threads and windows ask much of the kernel, and what they are to do.
const PROGRAMS: [(&str, &[&str]); 4] = [
    ("/samples/hello.app", &[]),
    ("/samples/faults.app", &["windows-leave"]),
    ("/samples/faults.app", &["long-data"]),
    ("/samples/faults.app", &["leave"]),
];
/// How long each of them may take. The longest has gigabytes copied: that is ten seconds and
/// more where the processors are only imitated, and minutes where they have much other work to
/// do as well.
const PROGRAM_MS: u64 = 600_000;

fn tries_everything(rounds: &str) -> Result<String, String> {
    const FILE: &str = "/Home/trial.bin";
    const KEY: &str = "apps/prompt/trial";
    let rounds = rounds.trim().parse::<u32>().map_err(|_| "a number is needed")?;
    let data: Vec<u8> = (0..200_000u32).map(|index| index as u8).collect();
    let (mut done, mut refused) = (0u32, 0u32);
    let mut count = |is_done: bool| if is_done { done += 1 } else { refused += 1 };
    for round in 0..rounds {
        for (path, arguments) in PROGRAMS {
            let child = process::spawn(path, arguments, false);
            // One that does not come to its end is not a request that was refused.
            let exit = child.map(|child| child.wait_timeout(PROGRAM_MS)).map_err(|_| ());
            match exit {
                Ok(Ok(None)) => return Err(format!("{path} DOES NOT END")),
                exit => count(matches!(exit, Ok(Ok(Some(Exit::Exited(0)))))),
            }
        }
        count(fs::write(FILE, &data, WriteMode::Replace).is_ok());
        let mut read = vec![0; data.len()];
        // What is read is what was written, or nothing is.
        if fs::read_at(FILE, 0, &mut read) == Ok(data.len()) && read != data {
            return Err("THE FILE IS ANOTHER ONE".into());
        }
        count(fs::list("/samples").is_ok());
        count(fs::remove(FILE).is_ok());
        count(registry::write(KEY, &Value::Number(round.into())).is_ok());
        count(registry::list("system").is_ok());
        count(registry::remove(KEY).is_ok());
        count(clipboard::set_text(&"text ".repeat(4000)));
    }
    Ok(format!("Of {} things {done} were done, and {refused} were refused.\n", done + refused))
}
