//! Everything at once, for as long as one likes: threads that lock, send, take memory, start
//! other threads and wait, and hold all the time against each other what has to be so.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_sdk::sync::{Condvar, Mutex, Receiver, Sender, bounded};
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::{println, time};

use crate::THREADS;
use crate::checks::{refused, start, use_memory};

/// Two numbers that are the same whenever the lock is free, and who changes them.
struct Shared {
    twins: Mutex<(u64, u64)>,
    changed: Condvar,
    /// Threads that the threads have started.
    started: AtomicU32,
}

/// What each has at hand.
#[derive(Clone)]
struct Hands {
    shared: Arc<Shared>,
    /// What one sends any of them takes out.
    out: Sender<u64>,
    into: Receiver<u64>,
}

pub fn run(seconds: u64) -> i32 {
    println!("threads: {THREADS} threads do everything at once for {seconds} s");
    match all_at_once(seconds) {
        Ok(words) => {
            println!("threads: {words}");
            0
        }
        Err(words) => {
            println!("threads: WRONG: {words}");
            3
        }
    }
}

fn all_at_once(seconds: u64) -> Result<String, String> {
    let shared = Arc::new(Shared {
        twins: Mutex::new((0, 0)),
        changed: Condvar::new(),
        started: AtomicU32::new(0),
    });
    // Room for half of them: some always have to wait.
    let (out, into) = bounded(THREADS / 2);
    let hands = Hands { shared: shared.clone(), out, into };
    let end = time::uptime_ms() + seconds * 1000;
    let threads = {
        // Moved in, so that the last end of the channel goes with the last thread.
        start(move |own| work(own, &hands, end))?
    };
    let mut rounds = 0;
    for thread in threads {
        rounds += thread.join()?;
    }
    let (one, other) = *shared.twins.lock();
    if one != other || one != rounds {
        return Err(format!("{rounds} rounds, and the numbers that are the same say {one} and {other}"));
    }
    if rounds < THREADS as u64 {
        return Err(format!("only {rounds} rounds in all that time"));
    }
    let started = shared.started.load(Ordering::Relaxed);
    Ok(format!("{rounds} rounds, {started} threads started on the way, and everything adds up"))
}

/// What one of them does until the time is up. Returns how many rounds it has done.
fn work(own: usize, hands: &Hands, end: u64) -> Result<u64, String> {
    let shared = &*hands.shared;
    let mut round = 0;
    while time::uptime_ms() < end {
        // Both numbers, with something in between that lets others run now and then.
        {
            let mut twins = shared.twins.lock();
            twins.0 += 1;
            if round % 16 == own as u64 {
                time::yield_now();
            }
            twins.1 += 1;
            if twins.0 != twins.1 {
                return Err(format!("behind a lock {} and {} were not the same", twins.0, twins.1));
            }
        }
        shared.changed.notify_all();

        // One goes in and one comes out, so nobody waits for good. With a limit all the same: a
        // wake-up that got lost would be noticed.
        if hands.out.send(round).is_err() {
            return Err(String::from("nobody was there any more to take something out of the channel"));
        }
        if hands.into.recv_for(20_000).is_err() {
            return Err(String::from("something was sent, and nothing came in 20 s"));
        }

        if use_memory(own, 40).is_none() {
            return Err(String::from("a piece of memory was changed by another thread"));
        }

        // Half of the rounds start a thread of their own. There is room for as many at once.
        if round % 2 == 0 {
            let (own, number) = (own as u64, round);
            let answer = thread::spawn("helper", move || own * 1000 + number % 1000).map(JoinHandle::join);
            match answer {
                Ok(answer) if answer == own * 1000 + number % 1000 => {}
                Ok(answer) => return Err(format!("thread {own} asked {number} and heard {answer}")),
                Err(error) => return Err(refused(error)),
            }
            shared.started.fetch_add(1, Ordering::Relaxed);
        }

        // And now and then one waits until the others have got a step further, if they do.
        if round % 8 == 7 {
            let twins = shared.twins.lock();
            let seen = twins.0;
            drop(shared.changed.wait_while_for(twins, 5, |twins| twins.0 == seen));
        }
        round += 1;
    }
    Ok(round)
}
