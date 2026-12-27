//! Test builds of the system only: the command `crash`, which lets the
//! command line bring the kernel down, make this program hang, or prepare
//! the next shutdown for a test, to show what happens then.
//!
//! * `crash`: a panic in the kernel,
//! * `crash fault`: a page fault in the kernel,
//! * `crash stack`: the kernel uses up its stack,
//! * `crash memory`: the kernel takes a megabyte of memory, and then all
//!   that is left; with more words behind it, it looks at the memory of the kernel
//!   (`memory.rs`),
//! * `crash free`: nothing at all: how many page frames are free, and how much of its heap
//!   the kernel uses, for a test that does something else between two of these,
//! * `crash lock`, `crash mutex`: the kernel takes a lock that it holds, of
//!   the one kind and of the other,
//! * `crash lock order`: the kernel takes two locks in one order and then in
//!   the other,
//! * `crash log`: a panic in the kernel while a line of its log is half on the
//!   serial port,
//! * `crash disk`: a panic in the kernel in the middle of a request to the disk,
//! * `crash writing`: a panic in the kernel while another of its tasks writes a
//!   file,
//! * `crash scheduler`: a panic in the kernel while a processor has its scheduler to
//!   itself, another one than the one that panics if there are several,
//! * `crash report damaged`, `crash report misplaced`: spoils what the kernel has
//!   noted about the place on the disk where the report of a panic goes, for the
//!   panic that comes next,
//! * `crash firmware`, and more words behind it: uses the variables of the firmware,
//!   and makes it do what it must not (`firmware.rs`),
//! * `crash disks`, and more words behind it: uses the disks past the file system, and
//!   asks for what nobody gets (`disks.rs`),
//! * `crash usb`, and more words behind it: drives a device on the USB itself, and asks for
//!   what nobody gets (`usb.rs`),
//! * `crash way`, and more words behind it: looks at the way from a program into the
//!   kernel and back (`way.rs`),
//! * `crash update <version>`: has the next start try a version that lies in
//!   `/System/Versions`, as the program for updates does once it has put it there
//!   (`update.rs`),
//! * `crash users`, and more words behind it: makes, changes and removes users, locks the
//!   screen and signs out (`users.rs`),
//! * `crash volumes`, and more words behind it: opens and closes volumes, and asks for what
//!   nobody gets (`mounts.rs`),
//! * `crash files`, and more words behind it: keeps a file open (`held.rs`),
//! * `crash hang`: asks for a shutdown and never reacts again,
//! * `crash stall`: never reacts again, and that is all,
//! * `crash program`: this program writes to memory that is not there,
//!   which a program may not do: the system ends it,
//! * `crash program panic`: this program gives up, as a program does that
//!   finds a mistake of its own or gets no memory,
//! * `crash skip <n>`: the next shutdown passes over the first `n` ways of
//!   powering off or restarting,
//! * `crash programs <n> <path> [argument]`: starts the program at `path` `n`
//!   times, one run after the other, and says what memory is free before and
//!   after,
//! * `crash picture`: this program hands the system pictures for its window that
//!   lie where there is no memory of its own, at the end of all addresses among
//!   others, and one whose memory a second thread takes away in the meantime,
//! * `crash menu`: this program asks for a menu at a point that is on no screen,
//! * `crash event`: this program waits for what happens to its window, a key for
//!   instance, all but for ever,
//! * `crash test-program <path>`: writes the program the kernel tests user
//!   space with at boot to a file, so that it can be started from there,
//! * `crash detached <path> [argument]...`: starts a program and lets go of it
//!   at once, so that it runs on with nobody waiting for it,
//! * `crash registers`: the kernel uses the vector registers itself in the
//!   middle of a call, and this program looks whether its own numbers are still
//!   in them,
//! * `crash keys`: the desktop tells the tests how long it took, since the last time,
//!   from a key, a click or a movement of the mouse to the screen,
//! * `crash speed`: from now on it is as if the processors could be told what matters more to
//!   them, speed or power that is saved,
//! * `crash idle`: how often the timers of all processors interrupt in a second while this
//!   program waits, and whether the clock goes on meanwhile as the time-stamp counter does,
//! * `crash waits`: several threads wait for times of all lengths, and work for a moment in
//!   between: how many of the waits were too long,
//! * `crash shares` and `crash shares work`: how the processors were shared out among the
//!   programs for three seconds, in which this one sleeps or computes,
//! * `crash shares most`: which program had the most of the processors in each second of the
//!   next half a minute, in which the user can go to other windows,
//! * `crash stress <seconds> <n>`: the kernel keeps all processors busy for so
//!   long with what they can get into each other's way with, halts all but one `n`
//!   times in between and starts them again; and this program says what memory is
//!   free before and after,
//! * `crash guard <question>`: the system asks the user this question, in the panel
//!   in which it asks for passwords and permissions: one of [`QUESTIONS`]. The right
//!   password is always the same (`kernel/src/gui/desktop/guard/trial.rs`),
//! * `crash guard in <seconds> <question>`: the same after a while, in which this prompt
//!   goes on: what it does then happens behind the panel,
//! * `crash acpi-off`: takes power management away from the kernel again,
//! * `crash acpi [on | off] <name>`: the kernel writes to its log what the devices
//!   with this name in the tables of the firmware use, or switches them on or off;
//!   a name like `00:1f.2` is a PCI device,
//! * `crash event <n> [<times>] [in <seconds>]`: the firmware reports its event `n`, so
//!   many times one after the other, at once or after a while.
//!
//! A program cannot bring the kernel down by itself. The ones that do it
//! here ask the kernel to do it, with a call that only a test build of the
//! system has; the two that hang and the two that end this program are its
//! own doing, and show that a program takes nothing but itself along.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_sdk::abi::{FOREVER, call};
use duffos_sdk::files::{self as fs, path};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::process::{self, Exit};
use duffos_sdk::system::{self, test};
use duffos_sdk::{Error, env, mem, sys, thread, time};
use duffos_shell::Env;

use crate::{Session, disks, firmware, held, memory, mounts, update, usb, users, way};

/// How long the memory of something that is over may take to come back, and how often is looked.
const COMES_BACK_MS: u64 = 2_000;
const COMES_BACK_LOOK_MS: u64 = 20;
/// How long one run of `crash programs` may take, in milliseconds: this is only for a program that
/// never ends. One that starts more than a thousand programs itself needs over two minutes where the
/// processors are only imitated and the computer has other work as well.
const RUN_MS: u64 = 300_000;
/// How long a run that was ended has for being over, in milliseconds.
const END_MS: u64 = 5000;
/// How often it is looked whether Ctrl+C was pressed meanwhile, in milliseconds.
const RUN_LOOK_MS: u64 = 50;

/// For how long `crash idle` waits, in seconds.
const IDLE_S: u64 = 10;
/// How many threads `crash waits` has, for how long they go on, and for how long each of them
/// works between two waits, in milliseconds.
const WAITERS: u64 = 4;
const WAITS_MS: u64 = 10_000;
const WORKS_MS: u64 = 3;
/// The longest of those waits, and how late is too late: a wait takes two ticks more than was
/// asked for, and somebody else may have the processor.
const LONGEST_WAIT_MS: u64 = 500;
const LATE_MS: u64 = 100;
/// For how long `crash shares` looks, in milliseconds.
const SHARES_MS: u64 = 3000;
/// How many times `crash shares most` looks, and for how long each time, in milliseconds.
const LOOKS: u32 = 30;
const LOOK_MS: u64 = 1000;

/// What the system can be made to ask, in the order of its numbers.
const QUESTIONS: [&str; 11] = [
    "sign in",
    "lock",
    "allow",
    "allow others",
    "permission",
    "change password",
    "new password",
    "disk password",
    "disk",
    "recovery key",
    "damaged",
];

/// An address at which no program has memory.
const NOWHERE: usize = 0x10;

/// Says that the system did not do what a command asked for.
fn refused(session: &mut Session, command: &str, error: Error) {
    session.print(&format!("{command}: {}\n", error.message()));
}

/// For some seconds after the start nobody knows yet how fast the time-stamp counter is.
fn until_the_counter_is_known() -> Result<(), Error> {
    while test::counter_ms() == Err(Error::Busy) {
        time::sleep_ms(200)?;
    }
    Ok(())
}

/// Waits, and says what the timers and the clock have done meanwhile.
fn waits(session: &mut Session) -> Result<(), Error> {
    let look = || Ok::<_, Error>((test::timer_interrupts()?, time::uptime_ms(), test::counter_ms()?));
    until_the_counter_is_known()?;
    let before = look()?;
    time::sleep_ms(IDLE_S * 1000)?;
    let after = look()?;
    session.print(&format!(
        "The timers interrupt {} times in a second. The clock went on by {} ms, the counter by {} ms.\n",
        (after.0 - before.0).div_ceil(IDLE_S),
        after.1 - before.1,
        after.2 - before.2
    ));
    Ok(())
}

/// How the waits of [`WAITERS`] went: how many there were, how many of them were too long by more
/// than [`LATE_MS`], and by how much the worst was.
#[derive(Clone, Copy, Default)]
struct Waited {
    count: u64,
    late: u64,
    worst_ms: u64,
}

/// Several threads wait again and again, each for another time, and work for a moment in between.
/// So now nobody has anything to do, and now one processor has while the others rest. How long
/// each wait was is asked of the time-stamp counter: the clock may be the one that is wrong.
fn wait_in_turns(session: &mut Session) -> Result<(), Error> {
    until_the_counter_is_known()?;
    let end = test::counter_ms()? + WAITS_MS;
    let wait = move |number: u64| -> Result<Waited, Error> {
        let mut waited = Waited::default();
        let mut wanted = 10 + 40 * number;
        loop {
            let began = test::counter_ms()?;
            if began >= end {
                return Ok(waited);
            }
            time::sleep_ms(wanted)?;
            let ended = test::counter_ms()?;
            let late = (ended - began).saturating_sub(wanted);
            waited.count += 1;
            waited.late += u64::from(late > LATE_MS);
            waited.worst_ms = waited.worst_ms.max(late);
            while test::counter_ms()? < ended + WORKS_MS {
                core::hint::spin_loop();
            }
            // As good as any other, and never the same for two of them for long.
            wanted = 10 + (wanted * 71 + 13 * number + 7) % (LONGEST_WAIT_MS - 10);
        }
    };
    let threads: Vec<_> = (0..WAITERS).map(|number| thread::spawn("waits", move || wait(number))).collect();
    let mut all = Waited::default();
    for thread in threads {
        let waited = thread?.join()?;
        all.count += waited.count;
        all.late += waited.late;
        all.worst_ms = all.worst_ms.max(waited.worst_ms);
    }
    session.print(&format!(
        "{} waits of {WAITERS} threads: {} were more than {LATE_MS} ms too long, the worst {} ms.\n",
        all.count, all.late, all.worst_ms
    ));
    Ok(())
}

/// Never comes back, and never asks the system for anything: what a
/// program looks like that has stopped working.
fn stall() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Carries out the line if it is one of the commands above. Returns
/// whether it was.
pub fn command(line: &str, session: &mut Session) -> bool {
    let line = line.trim();
    if let Some(count) = line.strip_prefix("crash skip ") {
        match count.trim().parse::<u8>() {
            Ok(count) => match test::skip_power_methods(count) {
                Ok(()) => session.print(&format!("The next shutdown passes over {count} method(s).\n")),
                Err(error) => refused(session, "crash skip", error),
            },
            Err(_) => session.print("crash skip: a number is needed\n"),
        }
        return true;
    }
    if let Some(words) = line.strip_prefix("crash firmware") {
        firmware::command(words, session);
        return true;
    }
    if let Some(words) = line.strip_prefix("crash files ") {
        held::command(words, session);
        return true;
    }
    if let Some(words) = line.strip_prefix("crash disks") {
        disks::command(words, session);
        return true;
    }
    if let Some(words) = line.strip_prefix("crash memory ") {
        memory::command(words, session);
        return true;
    }
    if let Some(words) = line.strip_prefix("crash usb") {
        usb::command(words, session);
        return true;
    }
    if let Some(words) = line.strip_prefix("crash way") {
        way::command(words, session);
        return true;
    }
    if let Some(version) = line.strip_prefix("crash update ") {
        update::command(version.trim(), session);
        return true;
    }
    if let Some(words) = line.strip_prefix("crash users") {
        users::command(words, session);
        return true;
    }
    if let Some(words) = line.strip_prefix("crash volumes") {
        mounts::command(words, session);
        return true;
    }
    if let Some(rest) = line.strip_prefix("crash programs ") {
        let mut words = rest.split_whitespace();
        match (words.next().and_then(|count| count.parse().ok()), words.next()) {
            (Some(count), Some(path)) => start_many(session, count, path, words.next()),
            _ => session.print("crash programs: a number and a path are needed\n"),
        }
        return true;
    }
    if let Some(words) = line.strip_prefix("crash guard ") {
        ask_the_user(session, words);
        return true;
    }
    if let Some(rest) = line.strip_prefix("crash stress ") {
        let mut numbers = rest.split_whitespace().map_while(|word| word.parse().ok());
        match (numbers.next(), numbers.next()) {
            (Some(seconds), Some(restarts)) => stress(session, seconds, restarts),
            _ => session.print("crash stress: a number of seconds and one of restarts are needed\n"),
        }
        return true;
    }
    if let Some(rest) = line.strip_prefix("crash detached ") {
        let mut words = rest.split_whitespace();
        let path = path::normalize(path::ROOT, words.next().unwrap_or_default());
        let arguments: Vec<&str> = words.collect();
        let _ = env::set_folder(path::ROOT);
        if let Err(error) = process::spawn_detached(&path, &arguments) {
            session.print(&format!("crash detached: {path}: {}\n", process::describe(error)));
        }
        return true;
    }
    if let Some(path) = line.strip_prefix("crash test-program ") {
        let path = path::normalize(path::ROOT, path.trim());
        session.print(&match test::write_test_program(&path) {
            Ok(bytes) => format!("The kernel's test program was written to {path} ({bytes} bytes).\n"),
            Err(error) => format!("crash test-program: {path}: {}\n", fs::error(error)),
        });
        return true;
    }
    if let Some(name) = line.strip_prefix("crash acpi ") {
        match test::acpi_resources(name.trim()) {
            Ok(count) => session.print(&format!("{count} device(s) with this name; the log says more.\n")),
            Err(error) => refused(session, "crash acpi", error),
        }
        return true;
    }
    if let Some(rest) = line.strip_prefix("crash event ") {
        let (rest, later) = match rest.split_once(" in ").map(|(rest, seconds)| (rest, seconds.trim().parse::<u64>())) {
            Some((rest, Ok(seconds))) => (rest, seconds),
            _ => (rest, 0),
        };
        let mut numbers = rest.split_whitespace().map(str::parse::<u32>);
        let number = numbers.next().and_then(Result::ok).and_then(|number| u8::try_from(number).ok());
        match (number, numbers.next().unwrap_or(Ok(1))) {
            (Some(number), Ok(times)) => match time::sleep_ms(later * 1000).and_then(|()| test::acpi_event(number, times)) {
                Ok(()) => session.print(&format!("Event {number} was reported.\n")),
                Err(Error::NotFound) => session.print(&format!("The system does not listen to event {number}.\n")),
                Err(error) => refused(session, "crash event", error),
            },
            _ => session.print("crash event: a number up to 255 is needed, and perhaps how many times\n"),
        }
        return true;
    }
    match line {
        "crash acpi-off" => match test::leave_acpi() {
            Ok(true) => session.print("ACPI mode is off.\n"),
            Ok(false) => session.print("ACPI mode cannot be turned off on this machine.\n"),
            Err(error) => refused(session, line, error),
        },
        "crash registers" => match keeps_registers() {
            Ok(true) => session.print(
                "The kernel has used the vector registers in the middle of a call, and mine are what they were.\n",
            ),
            Ok(false) => session.print("crash registers: THE KERNEL HAS CHANGED MY REGISTERS.\n"),
            Err(error) => refused(session, line, error),
        },
        "crash report damaged" => match test::damage_the_report_place() {
            Ok(()) => session.print("One bit of the note is another one now.\n"),
            Err(error) => refused(session, line, error),
        },
        "crash report misplaced" => match test::misplace_the_report() {
            Ok(()) => session.print("The note names the beginning of the disk now.\n"),
            Err(error) => refused(session, line, error),
        },
        "crash picture" => pictures(session),
        "crash menu" => {
            let items = [(1, "One"), (2, "Two")].map(|(id, text)| MenuItem::new(id, text));
            if let Some(window) = session.terminal.window() {
                window.popup_menu(i32::MAX, i32::MIN, items.into());
            }
        }
        "crash event" => match waits_for_an_event(session) {
            Ok(()) => session.print("I waited nearly for ever, until something came.\n"),
            Err(error) => refused(session, line, error),
        },
        "crash keys" => {
            if let Err(error) = test::tell_ways_to_the_screen() {
                refused(session, line, error);
            }
        }
        "crash speed" => match test::pretend_speed() {
            Ok(()) => session.print("The processors can be told how fast to be now, as far as anybody can see.\n"),
            Err(error) => refused(session, line, error),
        },
        "crash idle" => {
            if let Err(error) = waits(session) {
                refused(session, line, error);
            }
        }
        "crash waits" => {
            if let Err(error) = wait_in_turns(session) {
                refused(session, line, error);
            }
        }
        "crash shares" => shares(session, line, || {
            let _ = time::sleep_ms(SHARES_MS);
        }),
        "crash shares work" => shares(session, line, || {
            let began = time::uptime_ms();
            while time::uptime_ms() - began < SHARES_MS {
                core::hint::spin_loop();
            }
        }),
        "crash shares most" => {
            if let Err(error) = busiest(session) {
                refused(session, line, error);
            }
        }
        // The ten that follow do not come back where they work.
        "crash" => {
            if let Err(error) = test::panic() {
                refused(session, line, error);
            }
        }
        "crash log" => {
            if let Err(error) = test::panic_in_a_line() {
                refused(session, line, error);
            }
        }
        "crash disk" => {
            if let Err(error) = test::panic_in_a_request() {
                refused(session, line, error);
            }
        }
        "crash writing" => {
            if let Err(error) = test::panic_while_writing() {
                refused(session, line, error);
            }
        }
        "crash scheduler" => {
            if let Err(error) = test::panic_in_the_scheduler() {
                refused(session, line, error);
            }
        }
        "crash fault" => {
            if let Err(error) = test::fault() {
                refused(session, line, error);
            }
        }
        "crash stack" => {
            if let Err(error) = test::use_up_the_stack() {
                refused(session, line, error);
            }
        }
        "crash lock" => {
            if let Err(error) = test::take_spin_lock_twice() {
                refused(session, line, error);
            }
        }
        "crash mutex" => {
            if let Err(error) = test::take_mutex_twice() {
                refused(session, line, error);
            }
        }
        "crash lock order" => match test::take_locks_in_both_orders() {
            Ok(()) => session.print("crash lock order: the system did not notice\n"),
            Err(error) => refused(session, line, error),
        },
        "crash memory" => {
            // One megabyte, so that there is something to see; then all
            // there is, in one call. A loop of small steps would end with
            // this program: when memory runs short, programs are the first
            // to get none, and the kernel is to be the one that runs out.
            match test::take_memory(1) {
                Ok(taken) => {
                    session.print(&format!("{taken} MiB taken\n"));
                    session.terminal.render();
                    if let Err(error) = test::take_memory(u64::MAX) {
                        refused(session, line, error);
                    }
                }
                Err(error) => refused(session, line, error),
            }
        }
        "crash free" => match free_memory() {
            Ok((frames, heap)) => {
                session.print(&format!("Free frames: {frames}. The kernel's heap: {} KiB.\n", heap.div_ceil(1024)));
            }
            Err(error) => refused(session, line, error),
        },
        "crash stall" => stall(),
        "crash program" => {
            // What a mistake in a program looks like to the system. It
            // does not come back: the system ends the program here.
            // SAFETY: none, and none is meant: there is no memory at this
            // address, and writing to it is the point.
            unsafe { core::ptr::write_volatile(NOWHERE as *mut u8, 1) };
        }
        "crash program panic" => panic!("crash requested at the command prompt"),
        "crash hang" => {
            // A program that does not react any more, not even to being
            // told to end: the shutdown sequence has to get on without it.
            let _ = system::power_off();
            stall()
        }
        _ => return false,
    }
    true
}

/// Waits for an event of the window with the longest limit there is that is not without one.
/// The event itself is lost.
fn waits_for_an_event(session: &mut Session) -> Result<(), Error> {
    // An event is six numbers of 32 bits.
    let mut record = [0u8; 24];
    let (at, _) = sys::span_mut(&mut record);
    // SAFETY: the kernel writes one event to the address, which is that of `record`.
    let event_within = |milliseconds| unsafe { sys::ask(call::WINDOW_EVENT, [at, milliseconds, 0, 0, 0, 0]) };
    // What has happened already is not what this waits for: the key that ended the line, for one.
    while event_within(0).is_ok() {}
    session.print("Waiting for a key, nearly for ever.\n");
    session.terminal.render();
    event_within(FOREVER - 1)?;
    Ok(())
}

/// Puts numbers into the x87 and SSE registers, lets the kernel use them, and
/// returns whether they are the same afterwards. This program is built without
/// the instructions that use them, so nothing else in it can have changed them.
fn keeps_registers() -> Result<bool, Error> {
    /// What the processor fills at once with everything that is in them.
    #[repr(C, align(16))]
    struct Block([u8; 512]);
    /// Where the numbers are in it: eight registers of ten bytes, sixteen bytes
    /// apart, and sixteen registers of sixteen bytes.
    fn is_number(at: usize) -> bool {
        matches!(at, 32..160 if at % 16 < 10) || matches!(at, 160..416)
    }

    let mut wanted = Block([0; 512]);
    for (at, byte) in wanted.0.iter_mut().enumerate().filter(|(at, _)| is_number(*at)) {
        *byte = (at % 251) as u8;
    }
    // All eight x87 registers are in use, and both units round down. Every
    // exception stays masked.
    wanted.0[..2].copy_from_slice(&0x077F_u16.to_le_bytes());
    wanted.0[4] = 0xFF;
    wanted.0[24..28].copy_from_slice(&0x3F80_u32.to_le_bytes());
    // SAFETY: the block is as long as the processor wants it, begins at a
    // multiple of 16, and holds numbers and control registers it takes.
    unsafe { asm!("fxrstor64 [{}]", in(reg) &raw const wanted, options(nostack, preserves_flags)) };
    test::lend_registers()?;
    let mut found = Block([0; 512]);
    // SAFETY: as above.
    unsafe { asm!("fxsave64 [{}]", in(reg) &raw mut found, options(nostack, preserves_flags)) };
    let same = |at: usize| found.0[at] == wanted.0[at];
    Ok((0..512).filter(|&at| is_number(at) || matches!(at, 0 | 1 | 4 | 24..28)).all(same))
}

/// Has the system ask the user something, at once or, as `in 5 lock` says it, in five
/// seconds.
fn ask_the_user(session: &mut Session, words: &str) {
    let later = words.strip_prefix("in ").and_then(|rest| rest.split_once(' '));
    let (seconds, name) = match later {
        Some((seconds, name)) => (seconds.parse::<u64>().ok(), name),
        None => (Some(0), words),
    };
    let which = QUESTIONS.iter().position(|question| *question == name.trim());
    let (Some(seconds), Some(which)) = (seconds, which) else {
        session.print(&format!("crash guard: one of these is needed: {}\n", QUESTIONS.join(", ")));
        return;
    };
    let which = which as u64;
    if later.is_some() {
        // The answer is in what the system tells the tests.
        let asks = thread::spawn("asks", move || {
            let _ = time::sleep_ms(seconds * 1000);
            let _ = test::ask_the_user(which);
        });
        if let Err(error) = asks {
            refused(session, "crash guard", error);
        }
        return;
    }
    match test::ask_the_user(which) {
        Ok(true) => session.print("The answer was yes.\n"),
        Ok(false) => session.print("The answer was no.\n"),
        Err(error) => refused(session, "crash guard", error),
    }
}

/// Starts the program at `path` `count` times, each run after the one
/// before has ended and its memory is back, and says how much memory is
/// free before and after. What the kernel keeps for good the first time a
/// program runs (tables for its own half of the address space, a larger
/// heap) is there before the counting starts: one run comes first.
fn start_many(session: &mut Session, count: usize, path: &str, argument: Option<&str>) {
    let path = path::normalize(path::ROOT, path);
    let _ = env::set_folder(path::ROOT);
    let run = |session: &mut Session| -> Result<Option<Exit>, String> {
        let child = process::spawn(&path, argument.as_slice(), false).map_err(process::describe)?;
        let deadline = time::uptime_ms() + RUN_MS;
        loop {
            match child.wait_timeout(RUN_LOOK_MS) {
                Ok(Some(exit)) => return Ok(Some(exit)),
                Ok(None) if time::uptime_ms() < deadline && !session.interrupted() => {}
                // Ctrl+C, or a program that does not end by itself.
                _ => {
                    let _ = child.kill();
                    return Ok(child.wait_timeout(END_MS).ok().flatten());
                }
            }
        }
    };
    if let Err(error) = run(session) {
        session.print(&format!("crash programs: {path}: {error}\n"));
        return;
    }
    let Ok(before) = free_memory() else {
        session.print("crash programs: the system does not say how much memory is free\n");
        return;
    };
    let (mut good, mut other, mut refused) = (0, 0, 0);
    for _ in 0..count {
        match run(session) {
            Ok(Some(Exit::Exited(0))) => good += 1,
            Ok(_) => other += 1,
            Err(_) => refused += 1,
        }
    }
    session.print(&format!(
        "{path} was started {count} times: {good} ended with code 0, {other} in another way, {refused} did not start.\n"
    ));
    print_lost(session, before);
}

/// Hands the system pictures for the window that it cannot get at, and then one that it can get
/// at now and then: a second thread takes the memory away and brings it back all the time.
fn pictures(session: &mut Session) {
    const SIDE: usize = 64;
    const BYTES: usize = SIDE * SIDE * 4;
    const FOR_MS: u64 = 2000;
    let side = SIDE as u64;
    // SAFETY: the system only reads what it is told to, or finds that it cannot.
    let of_whole = |pixels: u64| unsafe { sys::ask(call::WINDOW_DRAW, [pixels, side, 0, 0, side, side]) };
    // SAFETY: as above.
    let of_part = |pixels: u64| unsafe { sys::ask(call::WINDOW_DRAW_PART, [pixels, 0, 0, side, side, 0]) };
    // The end of all addresses, where the kernel is, and nowhere.
    let all_refused = [u64::MAX - 3, u64::MAX - 4 * side * side / 2 + 1, 0xFFFF_8000_0000_0000, 0]
        .into_iter()
        .all(|pixels| of_whole(pixels) == Err(Error::BadAddress) && of_part(pixels) == Err(Error::BadAddress));
    session.print(if all_refused {
        "Pictures that lie nowhere were refused.\n"
    } else {
        "crash picture: A PICTURE THAT LIES NOWHERE WAS TAKEN\n"
    });

    let place = Arc::new(AtomicU64::new(0));
    let ends = Arc::new(AtomicBool::new(false));
    let comes_and_goes = {
        let (place, ends) = (place.clone(), ends.clone());
        thread::spawn("picture", move || {
            while !ends.load(Ordering::Relaxed) {
                if let Ok(block) = mem::map(BYTES) {
                    place.store(block.as_ptr() as u64, Ordering::Relaxed);
                    // SAFETY: nobody in this program uses the block.
                    let _ = unsafe { mem::unmap(block, BYTES) };
                }
            }
        })
    };
    let thread = match comes_and_goes {
        Ok(thread) => thread,
        Err(error) => return refused(session, "crash picture", error),
    };
    let (mut taken, mut refused, mut other) = (0u32, 0u32, 0u32);
    let start = time::uptime_ms();
    while time::uptime_ms() - start < FOR_MS {
        let pixels = place.load(Ordering::Relaxed);
        for answer in [of_whole(pixels), of_part(pixels)] {
            match answer {
                Ok(_) => taken += 1,
                Err(Error::BadAddress) => refused += 1,
                Err(_) => other += 1,
            }
        }
    }
    ends.store(true, Ordering::Relaxed);
    thread.join();
    session.print(&format!(
        "Of a picture that came and went {taken} were taken and {refused} refused; {other} had another answer.\n"
    ));
}

/// Has the kernel keep all processors busy. What it takes for good the first time
/// is there before the counting starts, as above.
fn stress(session: &mut Session, seconds: u16, restarts: u16) {
    let outcome = test::stress(1, 0).and_then(|_| free_memory()).and_then(|before| {
        let rounds = test::stress(seconds, restarts)?;
        Ok((rounds, before))
    });
    match outcome {
        Ok((rounds, before)) => {
            session.print(&format!(
                "The processors went through {rounds} rounds, and were halted and started again {restarts} times.\n"
            ));
            print_lost(session, before);
        }
        Err(error) => refused(session, "crash stress", error),
    }
}

/// Says how the processors were shared out while `meanwhile` ran, in hundredths of what all
/// of them had to give. How long some work takes would say less: a computer that emulates
/// this one and is busy itself makes it take twice as long, but slows down everybody alike.
fn shares(session: &mut Session, command: &str, meanwhile: impl FnOnce()) {
    let outcome = system::tasks().and_then(|before| {
        meanwhile();
        Ok((before, system::tasks()?))
    });
    let (before, after) = match outcome {
        Ok(looks) => looks,
        Err(error) => return refused(session, command, error),
    };
    let own = Some(env::program());
    let (mut mine, mut others, mut low) = (0, 0, 0);
    for task in after.tasks.iter().filter(|task| task.program.is_some()) {
        let share = match task {
            _ if task.program == own => &mut mine,
            _ if task.low_priority => &mut low,
            _ => &mut others,
        };
        *share += had_since(&before, task);
    }
    let time = after.now.saturating_sub(before.now).max(1);
    let [mine, others, low] = [mine, others, low].map(|share| share.saturating_mul(100) / time);
    session.print(&format!(
        "Of the processors {mine} hundredths were for this program, {others} for others, and {low} for those of a low priority.\n"
    ));
}

/// For how long the program `task` has had a processor since the look `before`.
fn had_since(before: &system::Tasks, task: &system::Task) -> u64 {
    let earlier = before.tasks.iter().find(|earlier| (earlier.program, earlier.slot) == (task.program, task.slot));
    task.cpu_time.saturating_sub(earlier.map_or(0, |earlier| earlier.cpu_time))
}

/// Says again and again which program had the most of the processors, and how many hundredths
/// of what all of them had to give.
fn busiest(session: &mut Session) -> Result<(), Error> {
    let mut before = system::tasks()?;
    for _ in 0..LOOKS {
        time::sleep_ms(LOOK_MS)?;
        let after = system::tasks()?;
        let time = after.now.saturating_sub(before.now).max(1);
        let most = after.tasks.iter().filter_map(|task| Some((had_since(&before, task), task.program?))).max();
        if let Some((had, program)) = most {
            let share = had.saturating_mul(100) / time;
            session.print(&format!("Program {program} had the most of the processors, {share} hundredths.\n"));
        }
        before = after;
    }
    Ok(())
}

/// How many page frames are free, and how much of its heap the kernel uses. The
/// frames that this program itself has count as free: what it takes between two of
/// these is its own, and not lost.
pub(crate) fn free_memory() -> Result<(u64, u64), Error> {
    let own_frames = mem::info().used / mem::PAGE_BYTES as u64;
    test::memory().map(|(free, heap)| (free + own_frames, heap))
}

/// Says what has become of the memory since `before`. The desktop takes the windows of a program
/// away after the program has ended, on another processor for instance, and their pictures are
/// memory of the kernel. So what does not come back within a moment is lost, and nothing else.
pub(crate) fn print_lost(session: &mut Session, before: (u64, u64)) {
    let (free_before, heap_before) = before;
    let deadline = time::uptime_ms() + COMES_BACK_MS;
    let (free_after, heap_after) = loop {
        let after = free_memory().unwrap_or(before);
        if after.0 >= free_before && after.1 <= heap_before || time::uptime_ms() >= deadline {
            break after;
        }
        let _ = time::sleep_ms(COMES_BACK_LOOK_MS);
    };
    session.print(&format!(
        "Free frames before: {free_before}, after: {free_after} ({} lost). The kernel's heap grew by {} KiB.\n",
        free_before.saturating_sub(free_after),
        heap_after.saturating_sub(heap_before) / 1024,
    ));
}
