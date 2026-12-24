//! Where a program is in its memory: at another place each time it is started, so
//! that whoever finds a mistake in it does not know where to go with that.

use alloc::vec::Vec;

use duffos_sdk::abi::layout::{HEAP_BASE, IMAGE_BASE, STACK_TOP};
use duffos_sdk::process::{self, Exit};
use duffos_sdk::{env, mem, println, thread};

/// How many copies of this program are started, one after the other.
const COPIES: usize = 12;
/// What each of them says about itself, and between which addresses that has to be.
const PARTS: [(&str, u64, u64); 4] = [
    ("code", IMAGE_BASE, 0x4700_0000_0000),
    ("memory", HEAP_BASE, HEAP_BASE + (1 << 40)),
    ("stack", STACK_TOP - (64 << 30), STACK_TOP),
    // The stacks of further threads hang below that of the first one.
    ("other stack", STACK_TOP - (65 << 30), STACK_TOP),
];
/// How far below the stack of the first thread the one of the second can be.
const STACKS_REACH: u64 = 256 << 20;

/// The address of something that lies on the stack of the thread that asks.
#[inline(never)]
fn on_the_stack() -> u64 {
    let something = 0u8;
    core::hint::black_box(&raw const something) as u64
}

/// A copy: says where its parts are, a number for each.
pub fn say() -> i32 {
    let (Ok(memory), Ok(other)) = (mem::map(mem::PAGE_BYTES), thread::spawn("places", on_the_stack)) else {
        return 3;
    };
    let code = say as fn() -> i32 as usize;
    println!("{code} {} {} {}", memory.as_ptr() as usize, on_the_stack(), other.join());
    0
}

/// Starts a copy and reads where it was.
fn places_of_a_copy() -> Option<[u64; PARTS.len()]> {
    let child = process::spawn(env::path(), &["places", "say"], true).ok()?;
    let mut said = Vec::new();
    let mut buffer = [0u8; 128];
    while let Ok(Some(count)) = child.read_output(&mut buffer, 1000) {
        said.extend_from_slice(&buffer[..count]);
    }
    if child.wait() != Ok(Exit::Exited(0)) {
        return None;
    }
    let mut numbers = core::str::from_utf8(&said).ok()?.split_whitespace().map(|number| number.parse().ok());
    let places = [numbers.next()??, numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(places)
}

/// Starts copies of this program and holds against each other where they were.
pub fn compare() -> i32 {
    let mut copies = Vec::new();
    for copy in 1..=COPIES {
        let Some(places) = places_of_a_copy() else {
            println!("faults: COPY {copy} OF ME DID NOT SAY WHERE IT WAS.");
            return 3;
        };
        for ((part, from, to), place) in PARTS.into_iter().zip(places) {
            if !(from..to).contains(&place) {
                println!("faults: THE {part} OF COPY {copy} WAS WHERE IT MUST NOT BE, AT {place:#x}.");
                return 3;
            }
        }
        let [_, _, first, other] = places;
        if other >= first || first - other > STACKS_REACH {
            println!("faults: THE STACKS OF COPY {copy} WERE NOT TOGETHER, AT {first:#x} AND {other:#x}.");
            return 3;
        }
        copies.push(places);
    }
    let mut all = true;
    for (index, (part, _, _)) in PARTS.into_iter().enumerate() {
        let mut places: Vec<u64> = copies.iter().map(|places| places[index]).collect();
        places.sort_unstable();
        places.dedup();
        println!("faults: the {part} of {COPIES} copies of me was at {} places.", places.len());
        all &= places.len() == COPIES;
    }
    println!("faults: {}", if all { "no two were at the same one, and I am still here." } else { "SOME WERE WHERE OTHERS HAD BEEN." });
    if all { 0 } else { 3 }
}
