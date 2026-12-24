//! Test builds of the system only: the commands `crash way ...`, which look at the way from a
//! program into the kernel and back.
//!
//! * `crash way places`: has a program read a dozen parts of the kernel, one after the other,
//!   and says what the processor found there: a page that the program must not touch, or none.
//!   On a processor that is open to "Meltdown" there has to be none, but for the few on the way
//!   in,
//! * `crash way nmis <seconds> <programs>`: so many programs keep numbers in their registers
//!   meanwhile, and the kernel sends the other processors interrupts that nothing can mask, so that
//!   they come between any two of its instructions. With one processor it sends none, and others
//!   can,
//! * `crash way nowhere`: the way out leads to an address that the processor refuses. This one does
//!   not come back: the kernel stops, and has to do it properly.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_sdk::abi::test::GATE_HIDDEN;
use duffos_sdk::process::{self, Child, Exit};
use duffos_sdk::system::test;
use duffos_shell::Env;

use crate::Session;

/// The program that does what a program may not do.
const PROGRAM: &str = "/samples/faults.app";
/// What the places are, in the order in which the kernel says them. The last ones are on the way
/// in.
const NAMES: [&str; 12] = [
    "its heap",
    "its stack",
    "its code",
    "its data",
    "its page tables",
    "an emergency stack",
    "the table of the short way in",
    "the careful way in",
    "the table of that one",
    "the segments",
    "the task states",
    "the entry page",
];
/// How long a program may take for one of them, in milliseconds.
const WAIT_MS: u64 = 20_000;

/// Carries out what comes behind `crash way`.
pub fn command(words: &str, session: &mut Session) {
    let words: Vec<&str> = words.split_whitespace().collect();
    let answer = match words.as_slice() {
        ["places"] => places(session),
        ["nmis", seconds, programs] => match (seconds.parse(), programs.parse()) {
            (Ok(seconds), Ok(programs)) => nmis(seconds, programs),
            _ => Err("two numbers are needed".into()),
        },
        ["nowhere"] => test::leave_for_nowhere()
            .map(|()| "THE PROCESSOR GOES ANYWHERE.\n".into())
            .map_err(|error| error.message().to_string()),
        _ => Err("there is no such test".into()),
    };
    session.print(&answer.unwrap_or_else(|error| format!("crash way: {error}\n")));
}

fn start(arguments: &[&str]) -> Result<Child, String> {
    process::spawn(PROGRAM, arguments, false).map_err(process::describe)
}

fn places(session: &mut Session) -> Result<String, String> {
    let places = test::places().map_err(|error| error.message().to_string())?;
    // How many are in the page tables of a program, of those it never needs and of the others.
    let mut found = [0, 0];
    for (index, (name, place)) in NAMES.into_iter().zip(places).enumerate() {
        if place == 0 {
            session.print(&format!("{name}: this kernel has none\n"));
            continue;
        }
        let program = start(&["read-kernel", &place.to_string()])?;
        let number = program.id();
        match program.wait_timeout(WAIT_MS) {
            Ok(Some(Exit::Faulted(_))) => {}
            Ok(Some(Exit::Exited(_))) => return Err(format!("A PROGRAM HAS READ {name}")),
            _ => return Err(format!("the program that reads {name} does not end")),
        }
        let code = test::error_code_of(number as u64).map_err(|error| error.message().to_string())?;
        let is_there = code & 1 != 0;
        let says = if is_there { "a page that is not for programs" } else { "no page" };
        session.print(&format!("{name}: {says} (error code {code})\n"));
        found[usize::from(index >= GATE_HIDDEN)] += u32::from(is_there);
    }
    let [hidden, shown] = found;
    Ok(format!("In the page tables of a program: {hidden} of what it never needs, {shown} of the way in.\n"))
}

fn nmis(seconds: u16, programs: usize) -> Result<String, String> {
    let milliseconds = seconds.checked_mul(1000).ok_or("that is too long")?;
    // They begin before the first one comes, and are still there when the last one has.
    let own = (seconds as u32 + 2).to_string();
    let programs = (0..programs).map(|_| start(&["registers", &own])).collect::<Result<Vec<_>, _>>()?;
    let count = test::send_nmis(milliseconds).map_err(|error| error.message().to_string())?;
    let mut good = 0;
    for program in &programs {
        let exit = program.wait_timeout(u64::from(milliseconds) + WAIT_MS);
        good += usize::from(exit == Ok(Some(Exit::Exited(0))));
    }
    if good != programs.len() {
        return Err(format!("ONLY {good} OF {} PROGRAMS KEPT THEIR REGISTERS", programs.len()));
    }
    Ok(format!("{count} NMIs came and went, and all {good} programs have their registers.\n"))
}
