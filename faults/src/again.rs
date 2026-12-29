//! Things that every program may do, done very often: each has a line in the log, or takes much memory
//! for a moment. Whoever does so must not push everything else out of the log, nor take the memory that
//! somebody else needs.

use alloc::vec::Vec;
use core::mem;

use duffos_sdk::abi::{Error, WRITE_REPLACE, call};
use duffos_sdk::fs::{File, Options};
use duffos_sdk::process::{self, Exit};
use duffos_sdk::{env, fs, println, registry, sys, test_line, time};

use crate::shared::{own_file, write_changed};
use crate::windows;

/// A file that is no program, and that everybody may read.
const NO_PROGRAM: &str = "/samples/hello.txt";
/// A key that belongs to another program.
const KEY_OF_ANOTHER: &str = "apps/notepad/faults";
/// A file that is not made, whatever is to be written to it.
const NOWHERE: &str = "/tmp/faults-nowhere";
/// Those that want the same at the same time want it when the clock shows a multiple of this.
const PERIOD_MS: u64 = 200;
/// How long somebody waits for a sign at the most.
const PATIENCE_MS: u64 = 300_000;
/// How the line of this program's note begins that says what it asks for, and what makes it one that names a window
/// larger than any screen. That is as long as the other: nothing else in the file moves.
const ASKS: &[u8] = b"asks = files, network, ";
const ASKS_FOR_A_WINDOW: &[u8] = b"window=2000x1200\nasks =";

/// Does one thing `times` times, and says how often it was done.
pub fn does(what: &str, times: &str) -> i32 {
    let once: fn() -> bool = match what {
        "windows" => windows::opens_and_closes_one,
        // Each of them says something about itself, and is gone.
        "programs" => || {
            let child = process::spawn(env::path(), &["shared", "copy", "return"], true);
            child.and_then(|child| child.wait()) == Ok(Exit::Exited(0))
        },
        "failures" => || matches!(process::spawn(NO_PROGRAM, &[], false), Err(Error::NotAProgram)),
        // No program may do this, whatever it was allowed.
        "refusals" => || fs::write("/System/faults", b"mine") == Err(Error::NotAllowed),
        // Each of them is refused something once.
        "refused" => || {
            let child = process::spawn(env::path(), &["again", "refusals", "1"], true);
            child.and_then(|child| child.wait()) == Ok(Exit::Exited(0))
        },
        // It stays open until the program ends.
        "open" => || File::open(NO_PROGRAM).map(mem::forget).is_ok(),
        // Each of them ends with a file open.
        "files" => || {
            let child = process::spawn(env::path(), &["again", "open", "1"], true);
            child.and_then(|child| child.wait()) == Ok(Exit::Exited(0))
        },
        _ => return 2,
    };
    let Ok(times) = times.parse::<usize>() else {
        return 2;
    };
    let done = (0..times).filter(|_| once()).count();
    test_line!("faults", "again {what}: {done} of {times} times");
    // It is refused something else at last, twice, and for a reason that the log has not had yet.
    let is_refused = || registry::write(KEY_OF_ANOTHER, &1.into()) == Err(Error::NotAllowed);
    i32::from(done != times || what == "refused" && !(is_refused() && is_refused()))
}

/// Opens a file `times` times so that it goes when it is closed. The program may do that where nothing can be
/// written as well: then the file is still there each time.
pub fn leaves(path: &str, times: &str) -> i32 {
    let Ok(times) = times.parse::<usize>() else {
        return 2;
    };
    let once = || Options::new().read().remove_when_closed().open(path).is_ok();
    let done = (0..times).filter(|_| once()).count();
    test_line!("faults", "opened it {done} of {times} times, and it is {}", if fs::exists(path) { "still there" } else { "gone" });
    i32::from(done != times)
}

/// Has the system take in `kilobytes` in one piece, `times` times, as soon as there is something at `sign`. There is nothing
/// at the address they are said to be at. So the kernel takes the memory for them, sees that, and gives it
/// back. For several of them at the same time: they go by the clock, so that all of them ask at the same moment.
pub fn hands_over(kilobytes: &str, times: &str, sign: &str) -> i32 {
    let (Ok(kilobytes), Ok(times)) = (kilobytes.parse::<u64>(), times.parse::<usize>()) else {
        return 2;
    };
    test_line!("faults", "waits to hand {kilobytes} KiB over");
    let mut waited = 0;
    while fs::metadata(sign).is_err() {
        if waited >= PATIENCE_MS || time::sleep_ms(5).is_err() {
            return 1;
        }
        waited += 5;
    }
    let (mut taken, mut refused) = (0, 0);
    for _ in 0..times {
        let next = (time::uptime_ms() / PERIOD_MS + 1) * PERIOD_MS;
        while time::uptime_ms() < next {
            core::hint::spin_loop();
        }
        let path = NOWHERE.as_bytes();
        let arguments = [path.as_ptr() as u64, path.len() as u64, 0, kilobytes * 1024, WRITE_REPLACE, 0];
        // SAFETY: the kernel only reads what the call names, and what it is said to write there is not there.
        match unsafe { sys::ask(call::FS_WRITE, arguments) } {
            Err(Error::BadAddress) => taken += 1,
            Err(Error::NoMemory) => refused += 1,
            other => println!("faults: IT SAYS {other:?}."),
        }
    }
    test_line!("faults", "handed {kilobytes} KiB over: {taken} times there was room, {refused} times there was no memory");
    i32::from(taken + refused != times || taken == 0)
}

/// Makes a copy of itself at `path` that gets a window of 9 MiB when it is started, before anything of it runs.
pub fn is_wide(path: &str) -> i32 {
    match own_file().and_then(|file| write_changed(&file, path, ASKS, ASKS_FOR_A_WINDOW)) {
        Ok(()) => {
            println!("faults: a copy of me with a window of 2000x1200 is in {path}.");
            0
        }
        Err(why) => {
            println!("faults: {why}");
            1
        }
    }
}

/// Starts itself with these files behind it, which it can hand on if it was given them. Whatever the copy
/// does with files from then on, the system goes through all of them.
pub fn hands_on(files: &[&str]) -> i32 {
    let words: Vec<&str> = ["uses"].into_iter().chain(files.iter().copied()).collect();
    match process::spawn_detached(env::path(), &words) {
        Ok(_) => 0,
        Err(error) => {
            println!("faults: a copy of me did not start: {}", process::describe(error));
            1
        }
    }
}

/// Asks about a file again and again, until there is one of the name of the first.
pub fn uses(files: &[&str]) -> i32 {
    let [first, ..] = files else {
        return 2;
    };
    test_line!("faults", "was given {} files and uses them", files.len());
    let (mut answered, mut refused) = (0, 0);
    loop {
        match fs::metadata(first) {
            Ok(_) => break,
            Err(Error::NoMemory) => refused += 1,
            Err(_) => answered += 1,
        }
        if time::sleep_ms(20).is_err() {
            return 1;
        }
    }
    test_line!("faults", "asked about a file: {answered} answers, and {refused} times there was no memory");
    0
}
