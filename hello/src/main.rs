//! The first DuffOS program: says hello from outside the kernel.
//!
//! ```text
//! hello.app                  says where it runs and what it was given
//! hello.app <file>...        prints these files as well
//! hello.app --exit <code>    ends with this code
//! hello.app --twins          starts a second copy of itself and shows that
//!                            each has memory of its own
//! hello.app --runs           counts in the registry how often it was started
//!                            this way
//! hello.app --forget         takes away what it keeps in the registry
//! hello.app --watch          follows its branch of the registry while a
//!                            second copy of itself changes a value there
//! hello.app --look           says how the user wants things to look
//! hello.app --windows        opens three windows and says what happens to them
//! ```

#![no_std]
#![no_main]

extern crate alloc;

mod windows;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_sdk::lang::tr;
use duffos_sdk::process::Exit;
use duffos_sdk::registry::{self, Value, Watch};
use duffos_sdk::{appearance, env, fs, mem, print, println, process, time};

duffos_sdk::program! {
    main: main,
    id: "hello",
    name: "Hello",
    version: env!("CARGO_PKG_VERSION"),
    asks: "files-read",
}

/// A number in the program's data. Each copy of the program keeps its own, also
/// if two of them have it at the same address. That happens only in builds of the
/// system for tests: others load a program somewhere else each time.
static NUMBER: AtomicU64 = AtomicU64::new(0);

/// The branch of this program in the registry: `apps/` and its id.
const BRANCH: &str = "apps/hello";
/// Where it keeps how often it was started with `--runs`.
const RUNS: &str = "apps/hello/runs";
/// What the second copy writes for the first one to be told of.
const TOUCHED: &str = "apps/hello/touched";

/// The ring the processor is in: the two lowest bits of the code segment.
fn ring() -> u16 {
    let segment: u16;
    // SAFETY: reads a register and touches nothing else.
    unsafe { core::arch::asm!("mov {0:x}, cs", out(reg) segment, options(nomem, nostack, preserves_flags)) };
    segment & 3
}

/// A size with a unit that keeps the number short.
fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..0x10_0000 => format!("{} KiB", bytes / 1024),
        _ => format!("{} MiB", bytes / 0x10_0000),
    }
}

fn say_hello() {
    println!("{}", tr("Hello from outside the kernel!"));
    println!(
        "I am program {}, started from {}, and I run in ring {}.",
        env::program(),
        env::path(),
        ring()
    );
    let on_stack = 0u8;
    println!(
        "My code is at {:#x}, my data at {:#x}, my stack near {:#x}.",
        main as fn() -> i32 as usize,
        &raw const NUMBER as usize,
        &raw const on_stack as usize
    );
    let memory = mem::info();
    println!("I have {} of memory and may have up to {}.", size(memory.used), size(memory.limit));
    let uptime = time::uptime_ms();
    match time::now() {
        Some(now) => println!(
            "The system has run for {}.{} seconds; its clock says {:04}-{:02}-{:02} {:02}:{:02}:{:02}.",
            uptime / 1000,
            uptime % 1000 / 100,
            now.year,
            now.month,
            now.day,
            now.hour,
            now.minute,
            now.second
        ),
        None => println!("The system has run for {}.{} seconds.", uptime / 1000, uptime % 1000 / 100),
    }
}

/// Prints a file. Says so and returns `false` if it cannot be read.
fn show_file(path: &str) -> bool {
    match fs::read(path) {
        Ok(bytes) => {
            println!("{path} holds {}:", size(bytes.len() as u64));
            match core::str::from_utf8(&bytes) {
                Ok(text) => {
                    print!("{text}");
                    if !text.ends_with('\n') {
                        println!();
                    }
                }
                Err(_) => println!("(it is not text)"),
            }
            true
        }
        Err(error) => {
            println!("hello: {path}: {}", fs::describe(error));
            false
        }
    }
}

/// What the second copy ends with if it has found its own number, and had it at
/// another address than the first one.
const ELSEWHERE: i32 = 2;

/// The second copy: keeps `number`, and looks again after the first copy has
/// changed its own.
fn hold(number: u64, address_of_first: usize) -> i32 {
    let address = &raw const NUMBER as usize;
    NUMBER.store(number, Ordering::Relaxed);
    println!(
        "Second copy (program {}): I keep {number} at {address:#x}{}.",
        env::program(),
        if address == address_of_first { ", the same address" } else { ", another address" }
    );
    // Time for the first copy to write its number again.
    let _ = time::sleep_ms(300);
    let found = NUMBER.load(Ordering::Relaxed);
    println!("Second copy: after a while I find {found} there.");
    match (found == number, address == address_of_first) {
        (true, true) => 0,
        (true, false) => ELSEWHERE,
        (false, _) => 1,
    }
}

/// The first copy: keeps one number, starts the second copy with another,
/// and checks that neither sees the other's.
fn twins() -> i32 {
    const FIRST: u64 = 1111;
    const SECOND: u64 = 2222;
    const LATER: u64 = 3333;
    let address = &raw const NUMBER as usize;
    NUMBER.store(FIRST, Ordering::Relaxed);
    println!("First copy (program {}): I keep {FIRST} at {address:#x}.", env::program());

    let child = match process::spawn(env::path(), &["--hold", &format!("{SECOND}"), &format!("{address}")], true) {
        Ok(child) => child,
        Err(error) => {
            println!("hello: the second copy did not start: {}", error.message());
            return 1;
        }
    };
    // What the second copy writes is passed on as it comes. With its first
    // words it has written its number; this copy answers with a new one.
    let mut buffer = [0u8; 256];
    let mut answered = false;
    let mut untouched = true;
    loop {
        match child.read_output(&mut buffer, 1000) {
            Ok(Some(0)) => {}
            Ok(Some(count)) => {
                print!("{}", String::from_utf8_lossy(&buffer[..count]));
                if !answered {
                    answered = true;
                    let found = NUMBER.load(Ordering::Relaxed);
                    untouched = found == FIRST;
                    NUMBER.store(LATER, Ordering::Relaxed);
                    println!("First copy: I find {found} here as before, and now write {LATER}.");
                }
            }
            Ok(None) => break,
            Err(error) => {
                println!("hello: the second copy cannot be read: {}", error.message());
                break;
            }
        }
    }
    let end = child.wait();
    let mine = NUMBER.load(Ordering::Relaxed);
    println!("First copy: the second one is over, and I find {mine} here.");
    match end {
        Ok(Exit::Exited(0)) if untouched && mine == LATER => {
            println!("Two copies, one address, two numbers: each program has memory of its own.");
            0
        }
        Ok(Exit::Exited(ELSEWHERE)) if untouched && mine == LATER => {
            println!("Two copies, two addresses, two numbers: each program has memory of its own, somewhere else each time.");
            0
        }
        end => {
            println!("hello: THE TWO COPIES SHARED MEMORY, or the second one failed ({end:?}).");
            1
        }
    }
}

/// Counts in the registry how often the program was started with `--runs`.
/// The number is on the disk, so it goes on after a restart.
fn runs() -> i32 {
    let before = match registry::read(RUNS) {
        Ok(Some(Value::Number(runs))) => runs,
        Ok(Some(other)) => {
            println!("hello: {RUNS} holds {other}, which is no number; I begin again.");
            0
        }
        Ok(None) => 0,
        Err(error) => {
            println!("hello: {RUNS}: {}", error.message());
            return 1;
        }
    };
    let now = before.saturating_add(1);
    match registry::write(RUNS, &Value::Number(now)) {
        Ok(_) => {
            println!("This is run {now} with --runs on this volume; the registry keeps the number at {RUNS}.");
            0
        }
        Err(error) => {
            println!("hello: {RUNS}: {}", error.message());
            1
        }
    }
}

/// Takes away everything the program keeps in the registry.
fn forget() -> i32 {
    let entries = match registry::list(BRANCH) {
        Ok(entries) => entries,
        Err(error) => {
            println!("hello: {BRANCH}: {}", error.message());
            return 1;
        }
    };
    if entries.is_empty() {
        println!("I keep nothing in the registry.");
    }
    let mut code = 0;
    for (key, value) in &entries {
        match registry::remove(key) {
            Ok(_) => println!("Removed {key} from the registry (it held {value})."),
            Err(error) => {
                println!("hello: {key}: {}", error.message());
                code = 1;
            }
        }
    }
    code
}

/// The second copy of `--watch`: waits a moment and stores a value.
fn touch() -> i32 {
    let _ = time::sleep_ms(300);
    match registry::write(TOUCHED, &Value::Number(time::uptime_ms() as i64)) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

/// The first copy follows the program's branch of the registry and is told
/// when the second copy stores a value there.
fn watch() -> i32 {
    let mut watch = match Watch::new(BRANCH) {
        Ok(watch) => watch,
        Err(error) => {
            println!("hello: {BRANCH} cannot be followed: {}", error.message());
            return 1;
        }
    };
    // Nobody changes anything yet.
    let quiet = watch.wait(200);
    println!(
        "First copy (program {}): I follow {BRANCH} in the registry. For a moment nothing changes there{}.",
        env::program(),
        if quiet == Ok(false) { "" } else { ", OR SO IT SHOULD BE" }
    );
    let started = time::uptime_ms();
    let child = match process::spawn(env::path(), &["--touch"], false) {
        Ok(child) => child,
        Err(error) => {
            println!("hello: the second copy did not start: {}", error.message());
            return 1;
        }
    };
    println!("First copy: the second copy (program {}) is to store a value there.", child.id());
    let told = watch.wait(5000);
    let waited = time::uptime_ms().saturating_sub(started);
    let value = registry::read(TOUCHED);
    let end = child.wait();
    match (&told, &value) {
        (Ok(true), Ok(Some(value))) => {
            println!("First copy: the registry told me of a change after {waited} ms; {TOUCHED} holds {value} now.");
        }
        _ => println!("hello: THE CHANGE WAS NOT TOLD ({told:?}, {value:?})."),
    }
    // What was told once is not told again.
    let again = watch.wait(200);
    if quiet == Ok(false)
        && told == Ok(true)
        && again == Ok(false)
        && matches!(value, Ok(Some(Value::Number(_))))
        && end == Ok(Exit::Exited(0))
    {
        println!("A program can wait for a part of the registry to change.");
        0
    } else {
        println!("hello: FOLLOWING THE REGISTRY DID NOT WORK ({quiet:?}, {told:?}, {again:?}, {end:?}).");
        1
    }
}

/// Says what the user has chosen for all programs together. A program with
/// a window is told of every change; one without asks.
fn look() -> i32 {
    appearance::refresh();
    let look = appearance::look();
    println!(
        "The user wants things {}, with {} as the colour that stands out, at {} percent, in the language {}.",
        look.theme.name(),
        look.accent.name(),
        look.scale.percent(),
        look.language.tag()
    );
    0
}

fn main() -> i32 {
    let arguments: Vec<&str> = env::arguments().collect();
    match arguments.as_slice() {
        ["--twins"] => return twins(),
        ["--runs"] => return runs(),
        ["--forget"] => return forget(),
        ["--watch"] => return watch(),
        ["--touch"] => return touch(),
        ["--look"] => return look(),
        ["--windows"] => return windows::show(),
        ["--hold", number, address] => {
            return match (number.parse(), address.parse()) {
                (Ok(number), Ok(address)) => hold(number, address),
                _ => {
                    println!("hello: --hold takes two numbers");
                    2
                }
            };
        }
        _ => {}
    }

    say_hello();
    let mut code = 0;
    let mut files = 0;
    let mut index = 0;
    while index < arguments.len() {
        match arguments[index] {
            "--exit" => {
                index += 1;
                match arguments.get(index).and_then(|code| code.parse::<i32>().ok()) {
                    Some(wanted) => code = wanted,
                    None => {
                        println!("hello: --exit takes a number");
                        return 2;
                    }
                }
            }
            path => {
                files += 1;
                if !show_file(path) {
                    code = 1;
                }
            }
        }
        index += 1;
    }
    if files == 0 && arguments.is_empty() {
        println!("Name a file after my name and I print it.");
    }
    if code != 0 {
        println!("I end with code {code}.");
    }
    code
}
