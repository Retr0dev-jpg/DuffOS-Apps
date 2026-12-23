//! How urgent a program is beside the others: what the system refuses, and two programs
//! that show what the levels are for.

use core::hint::black_box;

use duffos_sdk::abi::{Error, call};
use duffos_sdk::process::{self, Level};
use duffos_sdk::{env, println, time};

use crate::{endless, refused};

/// Chooses between the two levels that every program may have, and asks for those it may
/// not, for itself and for others.
pub fn choose() -> i32 {
    let mut all = true;
    for (level, before) in [(Level::Background, Level::Normal), (Level::Normal, Level::Background)] {
        match process::set_level(level) {
            Ok(was) => {
                println!("faults: my level is {level:?} now and was {was:?}");
                all &= was == before;
            }
            Err(error) => {
                println!("faults: THE SYSTEM DOES NOT LET ME CHOOSE {level:?} ({}).", error.message());
                all = false;
            }
        }
    }
    let of_thread = |thread: u64, level: u64| [thread, level, 0, 0, 0, 0];
    for level in [Level::Front, Level::System, Level::Urgent] {
        let what = match level {
            Level::Front => "the level of the program in front",
            Level::System => "the level of the desktop",
            _ => "the level of sound",
        };
        all &= refused(what, call::THREAD_LEVEL, of_thread(0, level as u64), Error::NotAllowed);
    }
    all &= refused("a level that does not exist", call::THREAD_LEVEL, of_thread(0, 5), Error::BadArgument);
    all &= refused("the level of a thread that I do not have", call::THREAD_LEVEL, of_thread(2, 0), Error::NotFound);
    let own = u64::from(env::program());
    all &= refused("the level of a program, as only the system may", call::PROGRAM_LEVEL, [own, 0, 0, 0, 0, 0], Error::NotAllowed);
    // After all that it is what it was.
    all &= process::set_level(Level::Normal) == Ok(Level::Normal);
    if all {
        println!("faults: every one was refused, and my level is what I chose.");
        0
    } else {
        println!("faults: NOT EVERY ONE WAS REFUSED, OR MY LEVEL IS ANOTHER ONE.");
        3
    }
}

/// Computes without a pause, but says before that nobody waits for it.
pub fn endless_in_the_background() -> i32 {
    if let Err(error) = process::set_level(Level::Background) {
        println!("faults: THE SYSTEM DOES NOT LET ME CHOOSE A LOWER LEVEL ({}).", error.message());
        return 3;
    }
    endless()
}

/// Computes the same each time, and says how long it took: longer if others have the
/// processor meanwhile.
pub fn work() -> i32 {
    /// About half a second for an emulated processor.
    const STEPS: u64 = 200_000_000;
    let began = time::uptime_ms();
    let mut number = black_box(1u64);
    for _ in 0..STEPS {
        number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    }
    black_box(number);
    println!("faults: my work took {} ms.", time::uptime_ms() - began);
    0
}
