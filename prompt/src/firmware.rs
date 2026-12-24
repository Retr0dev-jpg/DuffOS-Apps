//! Test builds of the system only: the commands `crash firmware ...`, which use the
//! variables of the firmware, and make it do what it must not.
//!
//! * `crash firmware`: the entries it has, in their order, which of them this start
//!   came from and which one comes next,
//! * `crash firmware next <number>`: the next start takes this entry, once;
//!   `crash firmware next none` takes the wish back,
//! * `crash firmware install <GUID> <first sector> <sectors> <file> [<name>]`: makes an
//!   entry for a file on the first partition of a disk and puts it first; it is called
//!   DuffOS if there is no other name for it,
//! * `crash firmware remove <GUID>`: takes away what DuffOS has there for that
//!   partition,
//! * `crash firmware wrong`: asks for what no program may have,
//! * `crash firmware spoil`, `crash firmware hang`: the next variable that is written
//!   makes the firmware crash, or stand still,
//! * `crash firmware write`: writes to its code while it runs with its own page tables,
//! * `crash firmware run`: runs its code with those of the kernel.
//!
//! The last two do not come back where they work: the kernel stops with a page fault.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_sdk::Error;
use duffos_sdk::boot::{self, Failure, HardDrive, LoadOption};
use duffos_sdk::system::test;
use duffos_shell::Env;

use crate::Session;

/// Carries out what comes behind `crash firmware`.
pub fn command(words: &str, session: &mut Session) {
    let mut words = words.split_whitespace();
    let answer = match (words.next(), words.next()) {
        (None, _) => list().map_err(|failure| failure.to_string()),
        (Some("next"), Some("none")) => set_next(None),
        (Some("next"), Some(number)) => match u16::from_str_radix(number, 16) {
            Ok(number) => set_next(Some(number)),
            Err(_) => Err("a number of four digits is needed".into()),
        },
        (Some("install"), Some(guid)) => {
            let mut number = || words.next().and_then(|word| word.parse().ok());
            let place = (guid.parse().ok(), number(), number());
            match (place, words.next()) {
                ((Some(guid), Some(first), Some(sectors)), Some(file)) => {
                    let partition = HardDrive { number: 1, first, sectors, guid: Some(guid) };
                    let name = words.collect::<Vec<_>>().join(" ");
                    let name = if name.is_empty() { "DuffOS" } else { &name };
                    boot::install_entry(&LoadOption::file(&partition, file, name))
                        .map(|number| format!("The entry is Boot{number:04X}, and it is the first.\n"))
                        .map_err(|error| error.to_string())
                }
                _ => Err("a GUID, the first sector, a number of sectors and a file are needed".into()),
            }
        }
        (Some("remove"), Some(guid)) => match guid.parse() {
            Ok(guid) => boot::remove_entry(guid)
                .map(|count| format!("Entries that were taken away: {count}.\n"))
                .map_err(|error| error.to_string()),
            Err(_) => Err("a GUID is needed".into()),
        },
        (Some("wrong"), None) => Ok(ask_for_what_is_not_allowed()),
        (Some("spoil"), None) => done(test::crash_the_firmware(false), "The next variable that is written is the end.\n"),
        (Some("hang"), None) => done(test::crash_the_firmware(true), "The next variable that is written takes for ever.\n"),
        (Some("write"), None) => done(test::write_to_the_firmware(), "THE CODE OF THE FIRMWARE CAN BE WRITTEN TO.\n"),
        (Some("run"), None) => done(test::run_the_firmware(), "THE CODE OF THE FIRMWARE RUNS EVERYWHERE.\n"),
        _ => Err("there is no such test".into()),
    };
    session.print(&answer.unwrap_or_else(|error| format!("crash firmware: {error}\n")));
}

fn done(result: Result<(), Error>, text: &str) -> Result<String, String> {
    result.map(|()| text.into()).map_err(|error| error.message().to_string())
}

fn set_next(number: Option<u16>) -> Result<String, String> {
    // What a program does that would like to have it, and gets on without.
    match boot::if_offered(boot::set_next(number)) {
        Ok(Some(())) => Ok(match number {
            Some(number) => format!("The next start takes Boot{number:04X}.\n"),
            None => "The next start is like any other.\n".into(),
        }),
        Ok(None) => Ok("This computer keeps its variables to itself; nothing was changed.\n".into()),
        Err(failure) => Err(failure.to_string()),
    }
}

/// All the entries of the order, each with its name and what it starts.
fn list() -> Result<String, Failure> {
    let name = |number: Option<u16>| number.map_or("none".into(), |number| format!("Boot{number:04X}"));
    let mut text = format!("This start: {}. Asked for the next: {}.\n", name(boot::current()?), name(boot::next()?));
    for number in boot::order()? {
        let entry = boot::entry(number)?;
        let says = entry.as_ref().map_or("there is no such entry", |entry| entry.description.trim());
        let file = entry.as_ref().and_then(LoadOption::target).map_or(String::new(), |(_, file)| format!(" ({file})"));
        text.push_str(&format!("Boot{number:04X} {says}{file}\n"));
    }
    Ok(text)
}

/// Names that are nobody's business, and values that do not belong where they are
/// written to: none of it reaches the firmware.
fn ask_for_what_is_not_allowed() -> String {
    let code = |failure: Failure| failure.error;
    let answers = [
        boot::read("PK").err().map(code) == Some(Error::NotAllowed),
        boot::write("PK", &[]).err().map(code) == Some(Error::NotAllowed),
        boot::write("BootCurrent", &[0, 0]).err().map(code) == Some(Error::NotAllowed),
        boot::write("BootOrder", &[0]).err().map(code) == Some(Error::BadArgument),
        boot::write("Boot0000", &[1, 2, 3]).err().map(code) == Some(Error::BadArgument),
        boot::read("BootFFFF") == Ok(None),
        boot::write("BootFFFF", &[]).is_ok(),
    ];
    let right = answers.iter().filter(|&&right| right).count();
    format!("{right} of {} answers are right.\n", answers.len())
}
