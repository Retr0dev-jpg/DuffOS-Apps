//! A program that has much memory and is ended because others need it.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_sdk::process::{self, Level};
use duffos_sdk::{fs, mem, println, test_line, thread, time};

/// How much is asked for at a time.
const BLOCK_BYTES: usize = 256 * 1024;
/// More blocks than a program can have.
const MOST_BLOCKS: usize = 4096;

/// Keeps so much memory until somebody ends it, for whoever wants to know which of several programs the
/// system chooses.
pub fn holds(kilobytes: usize) -> i32 {
    if let Err(error) = mem::map(kilobytes.saturating_mul(1024)) {
        println!("faults: there is no memory for that ({}).", error.message());
        return 1;
    }
    test_line!("faults", "has {kilobytes} KiB and waits");
    while time::sleep_ms(1000).is_ok() {}
    0
}

/// Takes all the memory it gets and goes on using it: one thread writes to all of it, the other one
/// has the kernel write there. When the system takes the memory away, both are in the
/// middle of that.
pub fn holds_all_memory() -> i32 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    // Nobody waits for what this program computes.
    if let Err(error) = process::set_level(Level::Background) {
        println!("faults: THE SYSTEM DOES NOT LET ME CHOOSE A LOWER LEVEL ({}).", error.message());
        return 3;
    }
    // First everything that wants memory itself.
    let mut blocks = Vec::with_capacity(MOST_BLOCKS);
    let reader = thread::spawn("has the kernel write", || loop {
        match LAST.load(Ordering::Acquire) {
            0 => time::yield_now(),
            address => {
                // SAFETY: the block is this program's until the end, and nobody else uses the first
                // bytes of the last one.
                let place = unsafe { core::slice::from_raw_parts_mut(address as *mut u8, mem::PAGE_BYTES) };
                // It may be refused, as everything may that needs memory.
                let _ = fs::read_at("/samples/hello.txt", 0, place);
            }
        }
    });
    if let Err(error) = reader {
        println!("faults: a thread did not start: {}", error.message());
        return 1;
    }
    while blocks.len() < MOST_BLOCKS
        && let Ok(block) = mem::map(BLOCK_BYTES)
    {
        blocks.push(block);
    }
    let Some(last) = blocks.pop() else {
        println!("faults: there is no memory.");
        return 1;
    };
    test_line!("faults", "has {} MiB and keeps them", ((blocks.len() + 1) * BLOCK_BYTES) >> 20);
    LAST.store(last.as_ptr() as u64, Ordering::Release);
    loop {
        for block in &blocks {
            for page in (0..BLOCK_BYTES).step_by(mem::PAGE_BYTES) {
                // SAFETY: the block is this program's and has so many bytes.
                unsafe {
                    let byte = block.as_ptr().add(page);
                    byte.write_volatile(byte.read_volatile().wrapping_add(1));
                }
            }
        }
    }
}
