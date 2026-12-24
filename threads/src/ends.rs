//! How a program with several threads comes to its end: as a whole, whichever of them it
//! begins with, and whatever the others are doing. Only threads that were started for that
//! end alone.

use alloc::vec::Vec;
use core::hint::{black_box, spin_loop};
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_sdk::sync::{Mutex, bounded};
use duffos_sdk::thread::{self, Builder, JoinHandle, USUAL_STACK_BYTES};
use duffos_sdk::{env, mem, println, time};

use crate::THREADS;
use crate::checks::{refused, start, use_memory};

/// Starts the threads for what follows, or says why not.
fn begin<T: Send + 'static>(work: impl Fn(usize) -> T + Send + Sync + 'static) -> Option<Vec<JoinHandle<T>>> {
    start(work).map_err(|words| println!("threads: {words}")).ok()
}

/// What one of eight does that never comes to an end: each something else, so that they are
/// everywhere in the system when the program ends.
fn never_ends(own: usize) {
    static SHARED: Mutex<u64> = Mutex::new(0);
    match own {
        // In ring 3 for good.
        0 | 1 => loop {
            spin_loop();
        },
        // Mostly in the system: memory, the clock, a lock that is mostly taken, sleeping.
        2 => loop {
            if let Ok(block) = mem::map(64 * 1024) {
                // SAFETY: the block is this thread's, and nobody else has heard of it.
                let _ = unsafe { mem::unmap(block, 64 * 1024) };
            }
        },
        3 => loop {
            black_box(time::now());
        },
        4 | 5 => loop {
            *SHARED.lock() += 1;
        },
        6 => loop {
            let _ = time::sleep_ms(1);
        },
        // Waiting for what never comes: nobody else has the other end, and it stays.
        _ => {
            let (sender, receiver) = bounded::<()>(1);
            receiver.recv();
            drop(sender);
        }
    }
}

/// A program with eight threads from its start to its end, in a moment. Every other one
/// waits for them, and the rest leave them as they are.
pub fn eight() -> i32 {
    static DONE: AtomicU32 = AtomicU32::new(0);
    let waits = env::program().is_multiple_of(2);
    let Some(threads) = begin(move |own| {
        let is_whole = use_memory(own, 100).is_some();
        DONE.fetch_add(u32::from(is_whole), Ordering::Relaxed);
        if !waits {
            never_ends(own);
        }
    }) else {
        return 1;
    };
    if waits {
        threads.into_iter().for_each(JoinHandle::join);
        return if DONE.load(Ordering::Relaxed) == THREADS as u32 { 0 } else { 3 };
    }
    // At another moment each time.
    let _ = time::sleep_ms(u64::from(env::program() % 7));
    0
}

/// Eight threads that never come to an end. Neither does the program.
pub fn busy() -> i32 {
    let Some(threads) = begin(never_ends) else {
        return 1;
    };
    println!("threads: {} threads are busy from here on, and never come to an end", threads.len());
    threads.into_iter().for_each(JoinHandle::join);
    3
}

/// Starts a thread that brings the program to its end, while seven others are busy.
fn ended_by(what: &str, work: fn()) -> i32 {
    let started = begin(|own| {
        if own < THREADS - 1 {
            never_ends(own);
        }
    });
    if started.is_none() {
        return 1;
    }
    println!("threads: one of them {what}, while the others are busy");
    match thread::spawn("the last one", work) {
        Ok(thread) => thread.join(),
        Err(error) => println!("threads: {}", refused(error)),
    }
    println!("threads: IT DID, AND I AM STILL HERE");
    3
}

pub fn full_stack() -> i32 {
    /// Calls itself without an end.
    fn deeper(depth: usize) -> usize {
        let block = black_box([depth as u8; 1024]);
        if depth > USUAL_STACK_BYTES as usize {
            return depth;
        }
        deeper(depth + 1) + usize::from(block[depth % 1024])
    }
    ended_by("calls itself until its stack is full", || {
        black_box(deeper(0));
    })
}

pub fn fault() -> i32 {
    ended_by("reads through a null pointer", || {
        // SAFETY: none; the read is expected to end the program.
        black_box(unsafe { core::ptr::read_volatile(black_box(0usize) as *const u8) });
    })
}

pub fn panics() -> i32 {
    ended_by("panics", || panic!("this one was asked to"))
}

/// Threads that end alone: one that takes all the memory it can get, one that panics, and one
/// that does its work. The program goes on, and there is memory left for it.
pub fn alone() -> i32 {
    const LEAVES: usize = 8 << 20;
    /// What the threads have said at last.
    static SAID: AtomicU32 = AtomicU32::new(0);
    static DONE: AtomicU32 = AtomicU32::new(0);
    let hears = |number: &AtomicU32, expected: u32| {
        (0..3000).any(|_| number.load(Ordering::Acquire) == expected || time::sleep_ms(10).is_err())
    };
    let grows = || {
        let mut blocks: Vec<Vec<u8>> = Vec::new();
        loop {
            blocks.push(black_box(alloc::vec![1; 1 << 20]));
        }
    };
    let last_words = || _ = SAID.fetch_add(1, Ordering::Release);
    if Builder::new("grows").spawn_alone(LEAVES, grows, last_words).is_err() || !hears(&SAID, 1) {
        println!("threads: THE ONE THAT GROWS HAS NOT ENDED");
        return 3;
    }
    let info = mem::info();
    let left = info.limit.saturating_sub(info.used);
    println!("threads: one took {} MiB and ended; {} MiB are left for the others", info.used >> 20, left >> 20);
    let panics = || panic!("this one ends alone");
    let works = || DONE.store(1, Ordering::Release);
    let started = Builder::new("panics").spawn_alone(LEAVES, panics, last_words).is_ok()
        && Builder::new("works").spawn_alone(0, works, last_words).is_ok();
    let is_whole = started && hears(&SAID, 2) && hears(&DONE, 1) && left >= LEAVES as u64;
    println!("threads: {} have ended with a word, and I am still here", SAID.load(Ordering::Acquire));
    if is_whole { 0 } else { 3 }
}
