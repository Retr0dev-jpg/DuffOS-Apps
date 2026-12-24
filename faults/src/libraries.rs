//! The library `tls`, opened in every way there is, and in some that there are not.
//!
//! A program that opens a library has its code in memory together with all the others who
//! have it, in a place of its own, and everything that the code writes to for itself.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::hint::black_box;
use core::ptr::NonNull;

use duffos_sdk::abi::library::{MAGIC, MAX_NAME_BYTES, tls};
use duffos_sdk::abi::{Error, TlsTable, call};
use duffos_sdk::process::{self, Child, Exit};
use duffos_sdk::{env, fs, library, mem, println, sys, system, test_line, thread, time};

use super::shared::{NOT_SHARED, SHARED, line_of, own_file, write_changed};

/// How long I wait for something that a copy of me does.
const PATIENCE_MS: u64 = 30_000;
/// How many threads open the library at the same moment.
const THREADS: usize = 4;
/// The file of the library, and a program that shares nothing.
const FILE: &str = "/System/Libraries/tls.dlib";
const ALONE: &str = "/tmp/faults-alone.app";
/// The first server that comes to mind. Nobody asks it for anything.
const SERVER: &str = "files.lab";

/// Asks for a library by a name, and for a version of its table.
fn ask(name: &str, interface: u64) -> Result<u64, Error> {
    let (address, length) = sys::span(name.as_bytes());
    // SAFETY: the name is only read.
    unsafe { sys::ask(call::LIBRARY_OPEN, [address, length, interface, 0, 0, 0]) }
}

/// Has the library say the first words of a connection. That takes most of its parts: its constants, its
/// own memory, random numbers of the system.
fn first_words(table: &TlsTable) -> Result<(), String> {
    let mut words = [0; 4096];
    let trust = (table.trust_new)(tls::TRUST_NOBODY);
    // SAFETY: the list and the connection are what the library has answered for this one alone, nobody
    // uses them after they are given back, and the buffers are.
    let (state, count) = unsafe {
        let session = (table.open)(trust, SERVER.as_ptr(), SERVER.len() as u64, 1_800_000_000);
        let count = (table.take)(session, words.as_mut_ptr(), words.len() as u64);
        let state = (table.state)(session);
        (table.close)(session);
        (table.trust_drop)(trust);
        (state, count)
    };
    // A record of the kind in which the two agree, in which the client says hello.
    if state == tls::AGREEING && count > 100 && words[0] == 22 && words[5] == 1 {
        Ok(())
    } else {
        Err(format!("THE LIBRARY SAYS {count} BYTES THAT ARE NO FIRST WORDS, AND STANDS AT {state}"))
    }
}

fn open() -> Result<&'static TlsTable, String> {
    library::open::<TlsTable>().map_err(process::describe)
}

/// What is no name of a library leads nowhere, and nobody gets a table that is older than what he wants.
fn names() -> Result<(), String> {
    let long = "a".repeat(MAX_NAME_BYTES);
    let longer = "a".repeat(MAX_NAME_BYTES + 1);
    let asked = [
        ("", 1, Error::BadArgument),
        ("Tls", 1, Error::BadArgument),
        ("tls.dlib", 1, Error::BadArgument),
        ("../Apps/curl", 1, Error::BadArgument),
        ("tls ", 1, Error::BadArgument),
        (&longer, 1, Error::BadArgument),
        (&long, 1, Error::NotFound),
        ("tl", 1, Error::NotFound),
        ("tls", 1000, Error::WrongVersion),
        ("tls", 1 << 32, Error::WrongVersion),
    ];
    for (name, interface, expected) in asked {
        let answer = ask(name, interface);
        if answer != Err(expected) {
            return Err(format!("ASKED FOR \"{name}\" {interface} THE SYSTEM ANSWERS {answer:?}"));
        }
    }
    println!("faults: {} times I asked for a library that cannot be had, and got none.", asked.len());
    Ok(())
}

/// All of them get the same one.
fn from_threads() -> Result<&'static TlsTable, String> {
    let ask = || open().and_then(|table| first_words(table).map(|()| core::ptr::from_ref(table).addr()));
    let started: Result<Vec<_>, Error> = (1..THREADS).map(|_| thread::spawn("opens a library", ask)).collect();
    let started = started.map_err(process::describe)?;
    let own = ask()?;
    for thread in started {
        if thread.join()? != own {
            return Err("TWO THREADS HAVE THE LIBRARY AT TWO PLACES".into());
        }
    }
    let table = open()?;
    if core::ptr::from_ref(table).addr() != own || table.head.magic != MAGIC {
        return Err("THE LIBRARY IS NOT WHERE IT WAS".into());
    }
    println!("faults: {THREADS} of my threads have opened the library at the same moment, and it is there once.");
    Ok(table)
}

/// The kernel writes into the memory that a program writes to, and nowhere else.
fn nobody_writes_there(table: &TlsTable) -> Result<(), String> {
    let (path, length) = sys::span(env::path().as_bytes());
    let places = [("code of the library", table.close as usize as u64), ("table", core::ptr::from_ref(table).addr() as u64)];
    let is_refused = places.iter().all(|(what, place)| {
        let what = format!("a file read over the {what}");
        crate::refused(&what, call::FS_READ, [path, length, 0, *place, 16, 0], Error::BadAddress)
    });
    if is_refused { Ok(()) } else { Err("THE KERNEL WRITES THERE".into()) }
}

/// A copy of me that opens the library, and how many KiB less are free since.
struct Cost {
    child: Child,
    place: String,
    kib: u64,
}

/// Starts the program at `path`, which opens the library and stays until it is ended from outside.
fn cost(path: &str) -> Result<Cost, String> {
    let child = process::spawn(path, &["library", "stay"], true).map_err(process::describe)?;
    let line = line_of(&child)?;
    let numbers = line.split_once(' ').and_then(|(place, kib)| Some((String::from(place), kib.parse().ok()?)));
    let (place, kib) = numbers.ok_or_else(|| format!("A COPY OF ME SAYS \"{line}\""))?;
    Ok(Cost { child, place, kib })
}

/// What a second program saves that opens the library, and one that shares nothing does not.
fn copies(table: &TlsTable) -> Result<(), String> {
    write_changed(&own_file()?, ALONE, SHARED, NOT_SHARED)?;
    let costs = [cost(env::path())?, cost(env::path())?, cost(ALONE)?];
    let [first, second, alone] = &costs;
    println!("faults: the library takes {} KiB in a second program, and {} KiB in one that shares nothing.", first.kib, alone.kib);
    if first.kib + 400 > alone.kib || second.kib + 400 > alone.kib {
        return Err("NOTHING WAS SAVED".into());
    }
    let own = format!("{:x}", core::ptr::from_ref(table).addr());
    let places = [own.as_str(), &first.place, &second.place, &alone.place];
    if (1..places.len()).any(|index| places[..index].contains(&places[index])) {
        return Err(format!("IT IS AT THE SAME PLACE IN TWO PROGRAMS: {places:?}"));
    }
    println!("faults: it is somewhere else in each of us.");
    for Cost { child, .. } in &costs {
        child.kill().map_err(process::describe)?;
        child.wait_timeout(PATIENCE_MS).map_err(process::describe)?;
    }
    first_words(table)?;

    // Those that end for what they do with it leave it to the others as it was.
    for (how, what) in [("write", "wrote over the code of the library"), ("mislead", "sent the library to an address that is none")] {
        let child = process::spawn(env::path(), &["library", how], true).map_err(process::describe)?;
        match child.wait().map_err(process::describe)? {
            Exit::Faulted(why) => println!("faults: one of us {what}: {why}."),
            exit => return Err(format!("ONE THAT {what} CAME TO ANOTHER END: {exit:?}")),
        }
        first_words(table)?;
    }
    Ok(())
}

/// Does all of that, and says whether it went as it should.
pub fn in_every_way() -> i32 {
    let all = || {
        names()?;
        let table = from_threads()?;
        nobody_writes_there(table)?;
        copies(table)
    };
    let done: Result<(), String> = all();
    let _ = fs::remove(ALONE);
    end(done)
}

fn end(done: Result<(), String>) -> i32 {
    match done {
        Ok(()) => {
            println!("faults: the library works, and I am still here.");
            0
        }
        Err(why) => {
            println!("faults: {why}");
            3
        }
    }
}

/// More pages than the library takes.
const MOST_PAGES: usize = 600;

/// Opens the library when I have all the memory I may have but for a page, for two, and so on. It
/// is there whole or not at all.
pub fn with_full_memory() -> i32 {
    end(open_with_full_memory())
}

fn open_with_full_memory() -> Result<(), String> {
    let mut pages: Vec<NonNull<u8>> = Vec::with_capacity(MOST_PAGES);
    while pages.len() < pages.capacity() {
        pages.push(mem::map(mem::PAGE_BYTES).map_err(process::describe)?);
    }
    // The rest in pieces that become smaller and smaller, down to a page.
    let mut bytes = 64 << 20;
    while bytes >= mem::PAGE_BYTES {
        if mem::map(bytes).is_err() {
            bytes /= 2;
        }
    }
    let used = || mem::info().used;
    let mut given_back = 0;
    let table = loop {
        let before = used();
        match library::open::<TlsTable>() {
            Ok(table) => break table,
            Err(Error::NoMemory) if used() == before => {}
            Err(Error::NoMemory) => return Err(format!("{} BYTES OF IT ARE LEFT", used() - before)),
            Err(error) => return Err(process::describe(error)),
        }
        let page = pages.pop().ok_or("THE LIBRARY DOES NOT OPEN WITH ALL THE MEMORY I HAD")?;
        // SAFETY: the page is this program's, and nobody uses it.
        unsafe { mem::unmap(page, mem::PAGE_BYTES) }.map_err(process::describe)?;
        given_back += 1;
    };
    println!("faults: the library opened when I had given back {given_back} pages, and not before.");
    // It needs memory for what it does as well.
    for page in pages {
        // SAFETY: as above.
        unsafe { mem::unmap(page, mem::PAGE_BYTES) }.map_err(process::describe)?;
    }
    first_words(table)
}

/// How much memory is free, once nothing comes back any more from threads and programs that have just ended.
fn free_at_rest() -> u64 {
    let mut before = system::memory().free;
    for _ in 0..50 {
        let _ = time::sleep_ms(20);
        let now = system::memory().free;
        if now == before {
            break;
        }
        before = now;
    }
    before
}

/// A copy of me: opens the library and does this with it.
pub fn copy(how: &str) -> i32 {
    let before = free_at_rest();
    let table = match open().and_then(|table| first_words(table).map(|()| table)) {
        Ok(table) => table,
        Err(why) => {
            println!("faults: {why}");
            return 3;
        }
    };
    let kib = before.saturating_sub(system::memory().free) >> 10;
    println!("{:x} {kib}", core::ptr::from_ref(table).addr());
    match how {
        "write" => {
            // SAFETY: none; the write is expected to end the program.
            unsafe { core::ptr::write_volatile(black_box(table.close as usize) as *mut u8, 0xC3) };
            println!("faults: I WROTE OVER THE CODE OF THE LIBRARY.");
            3
        }
        "mislead" => {
            let trust = (table.trust_new)(tls::TRUST_NOBODY);
            // SAFETY: none; the library reads the name, and is expected to end the program with that.
            let session = unsafe { (table.open)(trust, black_box(8) as *const u8, 8, 0) };
            println!("faults: THE LIBRARY HAS READ WHERE NOTHING IS, AND ANSWERS {session:#x}.");
            3
        }
        // Until I am ended from outside.
        "stay" => loop {
            if time::sleep_ms(1000).is_err() {
                return 3;
            }
        },
        "outlive" => outlive(table),
        _ => 2,
    }
}

/// Keeps the library until its file is another one, and uses it then.
fn outlive(table: &TlsTable) -> i32 {
    let modified = || fs::metadata(FILE).map(|file| file.modified);
    let before = modified();
    test_line!("faults", "I have the library open.");
    while modified() == before {
        if time::sleep_ms(100).is_err() {
            return 3;
        }
    }
    let is_there = library::open::<TlsTable>().is_ok_and(|again| core::ptr::eq(again, table));
    match first_words(table) {
        Ok(()) if is_there => test_line!("faults", "its file is another one now, and what I have works as before."),
        Ok(()) => test_line!("faults", "I GET ANOTHER LIBRARY THAN I HAVE."),
        Err(why) => test_line!("faults", "{why}"),
    }
    0
}

/// Writes the library as it was in a version before the first one.
pub fn write_older(path: &str) -> i32 {
    let older = || {
        let mut file = fs::read(FILE).map_err(|error| fs::describe(error).to_string())?;
        // Nothing else in it begins with this and goes on with a version and a length.
        let head = [&MAGIC.to_le_bytes()[..], &1u32.to_le_bytes(), &(size_of::<TlsTable>() as u32).to_le_bytes()].concat();
        let at = file.windows(head.len()).position(|bytes| bytes == head).ok_or("I DO NOT FIND ITS TABLE")?;
        file[at + 8] = 0;
        fs::write(path, &file).map_err(|error| fs::describe(error).to_string())
    };
    let done: Result<(), String> = older();
    match done {
        Ok(()) => println!("faults: wrote {path}, a library whose table has the version 0."),
        Err(why) => println!("faults: {path}: {why}"),
    }
    0
}
