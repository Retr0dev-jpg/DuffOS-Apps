//! The code and the constants of a program are in memory once, however often it runs. Each
//! copy is to find its own there all the same, whatever becomes of the others.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::hint::black_box;
use core::ptr::NonNull;

use duffos_sdk::abi::{EXIT_PANIC, Error, call};
use duffos_sdk::process::{self, Child, Exit};
use duffos_sdk::{env, fs, mem, println, sys, system, test_line, thread, time};

/// The copies of this program that are other ones by one byte or two.
const CHANGED: &str = "/tmp/faults-changed.app";
const ALONE: &str = "/tmp/faults-alone.app";

/// Which copy this is: a constant that is easy to find in the file, and comes there once.
static WHICH: [u8; 24] = *b"which one of us: number1";
/// The line of this program's note that lets the system share it, and how that is taken back.
pub const SHARED: &[u8] = b"share = yes";
pub const NOT_SHARED: &[u8] = b"share = no ";

/// How long a copy may take to say something.
const PATIENCE_MS: u64 = 20_000;
/// How often two copies are started at the same moment.
const PAIRS: usize = 6;
/// How many starts are timed.
const TIMED: u64 = 25;

unsafe extern "C" {
    /// Where the constants begin, and where the code ends, which comes behind them. The linker
    /// knows.
    static __executable_start: u8;
    static etext: u8;
}

/// All my constants and all my code.
fn own_parts() -> &'static [u8] {
    let (start, end) = (&raw const __executable_start, &raw const etext);
    // SAFETY: both parts are loaded one right behind the other, they can be read, and nobody
    // can write to them.
    unsafe { core::slice::from_raw_parts(start, end.addr() - start.addr()) }
}

/// A sum over them. It is the same for each copy of me, since no address stands in them.
fn own_sum() -> u64 {
    own_parts().iter().fold(0xCBF2_9CE4_8422_2325, |sum, &byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3))
}

/// What a copy says of itself.
fn own_line() -> String {
    format!("{:x} {}", own_sum(), char::from(black_box(&WHICH)[WHICH.len() - 1]))
}

/// A copy: says what it has in memory and then comes to its end this way.
pub fn copy(how: &str) -> i32 {
    println!("{}", own_line());
    match how {
        "write" => crate::write_code(),
        "divide" => crate::divide(),
        // Until it is ended from outside.
        "stay" => loop {
            if time::sleep_ms(20).is_err() {
                return 3;
            }
            println!("{}", own_line());
        },
        _ => 0,
    }
}

/// Starts a copy that nobody waits for, and ends before it does.
pub fn leave() -> i32 {
    match process::spawn_detached(env::path(), &["shared", "alone"]) {
        Ok(_) => 0,
        Err(error) => {
            println!("faults: a copy of me did not start: {}", process::describe(error));
            1
        }
    }
}

/// The copy that is still there when the one that has started it is gone.
pub fn alone() -> i32 {
    let before = own_sum();
    if time::sleep_ms(1500).is_err() || own_sum() != before {
        test_line!("faults", "MY CODE WENT WITH THE COPY THAT HAS STARTED ME.");
        return 3;
    }
    test_line!("faults", "the copy that has started me is gone, and my code is still there.");
    0
}

/// Starts the copy of me at `path`.
fn start(path: &str, how: &str) -> Result<Child, String> {
    process::spawn(path, &["shared", "copy", how], true).map_err(process::describe)
}

/// The last whole line of what a copy has written since it was asked the last time.
pub fn line_of(child: &Child) -> Result<String, String> {
    let mut said = Vec::new();
    let mut buffer = [0u8; 512];
    while !said.contains(&b'\n') {
        match child.read_output(&mut buffer, PATIENCE_MS) {
            Ok(Some(count)) if count > 0 => said.extend_from_slice(&buffer[..count]),
            _ => return Err("it says nothing".into()),
        }
    }
    let said = String::from_utf8(said).map_err(|_| "it says what is no text")?;
    let whole = said.rfind('\n').unwrap_or(0);
    Ok(said[..whole].rsplit('\n').next().unwrap_or("").into())
}

/// Reads what a copy says and holds it against `expected`.
fn says(child: &Child, expected: &str) -> Result<(), String> {
    let line = line_of(child)?;
    if line == expected { Ok(()) } else { Err(format!("IT SAYS \"{line}\" AND NOT \"{expected}\"")) }
}

/// Copies come to their ends in every way, while I use the same pages.
fn others_end(mine: &str) -> Result<(), String> {
    for how in ["return", "write", "divide", "stay"] {
        let child = start(env::path(), how)?;
        says(&child, mine)?;
        if how == "stay" {
            child.kill().map_err(process::describe)?;
        }
        let exit = child.wait().map_err(process::describe)?;
        let is_right = match how {
            "return" => exit == Exit::Exited(0),
            "stay" => exit == Exit::Killed,
            _ => matches!(exit, Exit::Faulted(_)),
        };
        if !is_right {
            return Err(format!("THE COPY THAT WAS TO {how} CAME TO ANOTHER END: {exit:?}"));
        }
        if own_line() != mine {
            return Err(format!("MY CODE IS ANOTHER ONE SINCE A COPY OF ME DID {how}"));
        }
    }
    println!("faults: four copies of me came to their ends, each in another way, and my code is what it was.");
    Ok(())
}

/// Two threads start copies at the same moment, which end at the same moment.
fn pairs(mine: &str) -> Result<(), String> {
    for _ in 0..PAIRS {
        let expected = String::from(mine);
        let one = move || start(env::path(), "return").and_then(|child| says(&child, &expected).map(|()| child));
        let other = thread::spawn("starts a copy", one.clone()).map_err(process::describe)?;
        let own = one()?;
        let other = other.join()?;
        for child in [own, other] {
            if child.wait().map_err(process::describe)? != Exit::Exited(0) {
                return Err("ONE OF TWO COPIES CAME TO ANOTHER END".into());
            }
        }
    }
    println!("faults: {PAIRS} times two copies of me were started at the same moment, and had my code.");
    Ok(())
}

pub fn own_file() -> Result<Vec<u8>, String> {
    fs::read(env::path()).map_err(|error| format!("{}: {}", env::path(), fs::describe(error)))
}

/// Writes a copy of my file in which `from` is `to`, where it comes first. (My note is in front
/// of everything else that has its words in it.)
pub fn write_changed(file: &[u8], path: &str, from: &[u8], to: &[u8]) -> Result<(), String> {
    let at = file.windows(from.len()).position(|bytes| bytes == from).ok_or("I DO NOT FIND MYSELF IN MY FILE")?;
    let mut changed = file.to_vec();
    changed[at..at + to.len()].copy_from_slice(to);
    fs::write(path, &changed).map_err(|error| format!("{path}: {}", fs::describe(error)))
}

/// The file of a program that runs becomes another one, as long as the one before and written at
/// the same moment. Whoever runs stays what it was, and whoever is started is the new one.
fn changes(file: &[u8]) -> Result<(), String> {
    let mut before: Vec<(Child, char)> = Vec::new();
    for number in ['2', '3', '4'] {
        let mut which = WHICH;
        which[WHICH.len() - 1] = number as u8;
        write_changed(file, CHANGED, &WHICH, &which)?;
        before.push((start(CHANGED, "stay")?, number));
        // All of them, more than once: that a line was written before the change is no answer.
        for _ in 0..3 {
            for (child, number) in &before {
                let line = line_of(child)?;
                if !line.ends_with(*number) {
                    return Err(format!("NUMBER {number} OF MY FILE SAYS \"{line}\""));
                }
            }
        }
    }
    for (child, _) in before {
        child.kill().map_err(process::describe)?;
        child.wait().map_err(process::describe)?;
    }
    println!("faults: three programs, one after the other in the same file, each had its own code.");
    Ok(())
}

/// The number that the processor counts up all the time. The clock of the system goes in steps that
/// are too large for what is timed here.
fn cycles() -> u64 {
    // SAFETY: it reads a register, which the system leaves to programs.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// How many microseconds it takes to start each of the two programs: on the average, and at best. They
/// take turns, so that whatever else the computer does slows both down.
fn start_times(paths: [&str; 2]) -> Result<[(u64, u64); 2], String> {
    let mut times = [(0, u64::MAX); 2];
    let began = (time::uptime_ms(), cycles());
    for _ in 0..TIMED {
        for (path, (sum, best)) in paths.iter().zip(&mut times) {
            let before = cycles();
            let child = start(path, "return")?;
            let spent = cycles() - before;
            *sum += spent;
            *best = spent.min(*best);
            child.wait().map_err(process::describe)?;
        }
    }
    let in_a_millisecond = ((cycles() - began.1) / (time::uptime_ms() - began.0).max(1)).max(1);
    Ok(times.map(|(sum, best)| (sum / TIMED * 1000 / in_a_millisecond, best * 1000 / in_a_millisecond)))
}

/// Starts a copy that stays, and says what it has in memory and how many KiB less are free since.
fn cost(path: &str) -> Result<(Child, String, u64), String> {
    let before = system::memory().free;
    let child = start(path, "stay")?;
    let line = line_of(&child)?;
    Ok((child, line, before.saturating_sub(system::memory().free) >> 10))
}

/// A program that says so in its note shares nothing, and is the same program otherwise.
fn alone_as_well(file: &[u8], mine: &str) -> Result<(), String> {
    write_changed(file, ALONE, SHARED, NOT_SHARED)?;
    let common = own_parts().len() as u64 >> 10;
    let copies = [cost(ALONE)?, cost(ALONE)?, cost(env::path())?];
    for (child, _, _) in &copies {
        child.kill().map_err(process::describe)?;
        child.wait_timeout(PATIENCE_MS).map_err(process::describe)?;
    }
    let [(_, first, _), (_, second, alone), (_, third, shared)] = copies;
    // Its note is among its constants, so its sum is another one.
    if first != second || first == mine || third != mine {
        return Err(format!("COPIES THAT SHARE NOTHING SAY \"{first}\" AND \"{second}\", AND ONE THAT DOES \"{third}\""));
    }
    println!("faults: a copy of me takes {shared} KiB, and one that shares nothing {alone} KiB.");
    // The rest of the system takes and gives back a few pages meanwhile.
    if shared + common > alone + common / 8 {
        return Err(format!("OF {common} KiB OF CODE AND CONSTANTS NOTHING WAS SAVED"));
    }
    let [(shared, shared_best), (alone, alone_best)] = start_times([env::path(), ALONE])?;
    println!(
        "faults: it starts in {shared} us ({shared_best} at best), and the other one in {alone} us ({alone_best} at best)."
    );
    Ok(())
}

/// The kernel writes where a program may write, and nowhere else.
fn nobody_writes_there() -> Result<(), String> {
    let (path, length) = sys::span(env::path().as_bytes());
    let code = crate::main as fn() -> i32 as usize as u64;
    let constants = WHICH.as_ptr() as u64;
    let is_refused = [("code", code), ("constants", constants)].iter().all(|(what, place)| {
        let what = format!("a file read over the {what} that my copies have as well");
        crate::refused(&what, call::FS_READ, [path, length, 0, *place, 16, 0], Error::BadAddress)
    });
    if is_refused { Ok(()) } else { Err("THE KERNEL WRITES THERE".into()) }
}

/// Says whether all that was done went as it should, with me at the end of it.
fn verdict(mine: &str, done: Result<(), String>) -> i32 {
    for file in [CHANGED, ALONE] {
        let _ = fs::remove(file);
    }
    if let Err(why) = done {
        println!("faults: {why}");
        return 3;
    }
    if own_line() != mine {
        println!("faults: MY CODE IS ANOTHER ONE.");
        return 3;
    }
    println!("faults: my code is what it was, and I am still here.");
    0
}

pub fn with_copies() -> i32 {
    let mine = own_line();
    let all = || {
        let file = own_file()?;
        nobody_writes_there()?;
        others_end(&mine)?;
        pairs(&mine)?;
        changes(&file)?;
        alone_as_well(&file, &mine)
    };
    verdict(&mine, all())
}

/// Pages for what a program takes besides its file and its parts: its stack, its tables, and what
/// it asks for before it has said its line.
const OTHER_PAGES: usize = 200;

/// Starts the program at `path` until there is enough memory for it and for what it asks for
/// itself, and gives back one of `pages` before each further attempt. So the memory runs out at
/// each of its pages in turn. Returns how many it took.
fn pages_needed(path: &str, pages: &mut Vec<NonNull<u8>>, expected: Option<&str>) -> Result<usize, String> {
    let mut given_back = 0;
    loop {
        match process::spawn(path, &["shared", "copy", "return"], true) {
            Ok(child) => {
                let line = line_of(&child);
                // One that ends in this way was loaded, and had no memory for anything else.
                if child.wait().map_err(process::describe)? != Exit::Exited(EXIT_PANIC) {
                    let line = line?;
                    return match expected {
                        Some(expected) if line != expected => Err(format!("IT SAYS \"{line}\" AND NOT \"{expected}\"")),
                        _ => Ok(given_back),
                    };
                }
            }
            Err(Error::NoMemory) => {}
            Err(error) => return Err(process::describe(error)),
        }
        let page = pages.pop().ok_or("A COPY OF ME DOES NOT START WITH ALL THE MEMORY I HAD")?;
        // SAFETY: the page is this program's, and nobody uses it.
        unsafe { mem::unmap(page, mem::PAGE_BYTES) }.map_err(process::describe)?;
        given_back += 1;
    }
}

/// Takes the pages that there are, each by itself, but no more than the list has room for.
fn take_pages(pages: &mut Vec<NonNull<u8>>) {
    while pages.len() < pages.capacity()
        && let Ok(page) = mem::map(mem::PAGE_BYTES)
    {
        pages.push(page);
    }
}

/// Copies are started while the memory is full, but for a page, for two, and so on.
pub fn with_full_memory() -> i32 {
    let mine = own_line();
    let mut hogs = Vec::new();
    let mut all = || {
        let file = own_file()?;
        write_changed(&file, ALONE, SHARED, NOT_SHARED)?;
        // More than a copy of me takes: the whole file is in memory while its parts are made of it.
        let most = 2 * file.len().div_ceil(mem::PAGE_BYTES) + OTHER_PAGES;
        drop(file);
        // What is wanted while there is no memory has to be there before.
        let (mut pages, mut rest) = (Vec::with_capacity(most), Vec::with_capacity(most));
        take_pages(&mut pages);
        // A program gets no more than a part of the memory, so several take it.
        loop {
            match process::spawn(env::path(), &["memory-kept"], true) {
                Ok(child) => {
                    let mut said = line_of(&child);
                    while said.as_ref().is_ok_and(|line| !line.ends_with("no page more for me.")) {
                        said = line_of(&child);
                    }
                    hogs.push(child);
                    // There was not even enough for the few words.
                    if said.is_err() {
                        break;
                    }
                }
                Err(Error::NoMemory) if !hogs.is_empty() => break,
                Err(error) => return Err(process::describe(error)),
            }
        }
        take_pages(&mut rest);
        if rest.len() == rest.capacity() {
            return Err("THERE IS MORE MEMORY THAN I CAN TAKE".into());
        }
        let shared = pages_needed(env::path(), &mut pages, Some(&mine))?;
        // What was given back is free again. It is taken once more, and there is as little as before.
        take_pages(&mut pages);
        let again = pages_needed(env::path(), &mut pages, Some(&mine))?;
        take_pages(&mut pages);
        let alone = pages_needed(ALONE, &mut pages, None)?;
        println!("faults: a copy of me starts with {shared} pages, and once more with {again}; one that shares nothing needs {alone}.");
        Ok(())
    };
    let done: Result<(), String> = all();
    for hog in &hogs {
        let _ = hog.kill();
        let _ = hog.wait_timeout(PATIENCE_MS);
    }
    verdict(&mine, done)
}
