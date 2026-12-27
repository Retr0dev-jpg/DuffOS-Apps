//! A program that starts copies of itself while the memory of the computer is full.
//!
//! The code and the constants of a program are in memory once, however often it runs
//! (`faults.app shared` shows that). What one more copy takes for itself is asked for page by page, and the
//! memory can run out at each of them. Here it does, at one after the other: a copy is started while there is
//! not one page for it, then with one, with two, and so on, until it runs. The program is
//! started as often as it needs pages, so it does nothing else and is as small as it can be.
//!
//! ```text
//! copies.app         does that, with copies that have my code together with me and with one that
//!                    shares nothing
//! copies.app copy    a copy: says what its code and its constants add up to
//! copies.app keep    takes all the memory it gets, to the last page, and keeps it
//! ```

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr::NonNull;

use duffos_sdk::abi::{EXIT_PANIC, Error};
use duffos_sdk::process::{self, Child, Exit};
use duffos_sdk::{env, fs, mem, println, time};

duffos_sdk::program! {
    main: main,
    id: "copies",
    name: "Copies",
    version: env!("CARGO_PKG_VERSION"),
    // So it is without this line too. The copy that shares nothing has another word here.
    share: "yes",
    asks: "files, programs",
}

/// The copy of this program that shares nothing, and the line of the note that makes the difference.
const ALONE: &str = "/tmp/copies-alone.app";
const SHARED: &[u8] = b"share = yes";
const NOT_SHARED: &[u8] = b"share = no ";

/// The last words of a copy that has all the memory it gets.
const NO_MORE: &str = "no page more for me.";
/// How long a copy may take to say something.
const PATIENCE_MS: u64 = 20_000;
/// Pages for what a program takes besides its file and its parts: its stack, its tables, and what
/// it asks for before it has said its line.
const OTHER_PAGES: usize = 200;

unsafe extern "C" {
    /// Where the constants begin, and where the code ends, which comes behind them. The linker
    /// knows.
    static __executable_start: u8;
    static etext: u8;
}

/// What my constants and my code add up to. It is the same for each copy of me, since no address stands in them.
fn own_sum() -> String {
    let (start, end) = (&raw const __executable_start, &raw const etext);
    // SAFETY: both parts are loaded one right behind the other, they can be read, and nobody
    // can write to them.
    let parts = unsafe { core::slice::from_raw_parts(start, end.addr() - start.addr()) };
    let sum = parts.iter().fold(0xCBF2_9CE4_8422_2325, |sum, &byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3));
    format!("{sum:x}")
}

/// Takes all the memory there is for me, to the last page, and keeps it until somebody ends me.
fn keep() -> i32 {
    let mut bytes = 16 * 1024 * 1024;
    while bytes >= mem::PAGE_BYTES {
        match mem::map(bytes) {
            // SAFETY: the block is this program's, `bytes` bytes long.
            Ok(block) => unsafe { core::ptr::write_bytes(block.as_ptr(), 0xA5, bytes) },
            Err(_) => bytes /= 2,
        }
    }
    println!("copies: I keep {} KiB, and there is {NO_MORE}", mem::info().used / 1024);
    loop {
        let _ = time::sleep_ms(1000);
    }
}

/// The last whole line of what a copy has written since it was asked the last time.
fn line_of(child: &Child) -> Result<String, String> {
    let mut said = Vec::new();
    let mut buffer = [0u8; 512];
    while !said.contains(&b'\n') {
        match child.read_output(&mut buffer, PATIENCE_MS) {
            Ok(Some(count)) if count > 0 => said.extend_from_slice(&buffer[..count]),
            _ => return Err("it says nothing".into()),
        }
    }
    let said = String::from_utf8(said).map_err(|_| "it says what is no text")?;
    Ok(said.lines().last().unwrap_or("").into())
}

/// Starts the program at `path` until there is enough memory for it and for what it asks for
/// itself, and gives back one of `pages` before each further attempt. So the memory runs out at
/// each of its pages in turn. Returns how many it took.
fn pages_needed(path: &str, pages: &mut Vec<NonNull<u8>>, expected: Option<&str>) -> Result<usize, String> {
    let mut given_back = 0;
    loop {
        match process::spawn(path, &["copy"], true) {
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

/// Copies that take the memory I do not get: a program gets no more than a part of it, so several do.
fn fill_the_memory(hogs: &mut Vec<Child>) -> Result<(), String> {
    loop {
        match process::spawn(env::path(), &["keep"], true) {
            Ok(child) => {
                let mut said = line_of(&child);
                while said.as_ref().is_ok_and(|line| !line.ends_with(NO_MORE)) {
                    said = line_of(&child);
                }
                hogs.push(child);
                // There was not even enough for the few words.
                if said.is_err() {
                    return Ok(());
                }
            }
            Err(Error::NoMemory) if !hogs.is_empty() => return Ok(()),
            Err(error) => return Err(process::describe(error)),
        }
    }
}

/// Copies are started while the memory is full, but for a page, for two, and so on.
fn start_copies(mine: &str, hogs: &mut Vec<Child>) -> Result<(), String> {
    let told = |path: &str, error| format!("{path}: {}", fs::describe(error));
    let mut file = fs::read(env::path()).map_err(|error| told(env::path(), error))?;
    // My note is in front of everything else that has its words in it.
    let at = file.windows(SHARED.len()).position(|bytes| bytes == SHARED).ok_or("I DO NOT FIND MY NOTE IN MY FILE")?;
    file[at..at + NOT_SHARED.len()].copy_from_slice(NOT_SHARED);
    fs::write(ALONE, &file).map_err(|error| told(ALONE, error))?;
    // More than a copy of me takes: the whole file is in memory while its parts are made of it.
    let most = 2 * file.len().div_ceil(mem::PAGE_BYTES) + OTHER_PAGES;
    drop(file);
    // What is wanted while there is no memory has to be there before.
    let (mut pages, mut rest) = (Vec::with_capacity(most), Vec::with_capacity(most));
    take_pages(&mut pages);
    fill_the_memory(hogs)?;
    take_pages(&mut rest);
    if rest.len() == rest.capacity() {
        return Err("THERE IS MORE MEMORY THAN I CAN TAKE".into());
    }
    let shared = pages_needed(env::path(), &mut pages, Some(mine))?;
    // What was given back is free again. It is taken once more, and there is as little as before.
    take_pages(&mut pages);
    let again = pages_needed(env::path(), &mut pages, Some(mine))?;
    take_pages(&mut pages);
    let alone = pages_needed(ALONE, &mut pages, None)?;
    println!("copies: a copy of me starts with {shared} pages, and once more with {again}; one that shares nothing needs {alone}.");
    Ok(())
}

fn main() -> i32 {
    let mut arguments = env::arguments();
    match arguments.next() {
        Some("copy") => {
            println!("{}", own_sum());
            return 0;
        }
        Some("keep") => return keep(),
        _ => {}
    }
    let mine = own_sum();
    let mut hogs = Vec::new();
    let done = start_copies(&mine, &mut hogs);
    for hog in &hogs {
        let _ = hog.kill();
        let _ = hog.wait_timeout(PATIENCE_MS);
    }
    let _ = fs::remove(ALONE);
    if let Err(why) = done {
        println!("copies: {why}");
        return 3;
    }
    if own_sum() != mine {
        println!("copies: MY CODE IS ANOTHER ONE.");
        return 3;
    }
    println!("copies: my code is what it was, and I am still here.");
    0
}
