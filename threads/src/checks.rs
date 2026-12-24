//! What threads can do, one thing after the other.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::hint::{black_box, spin_loop};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use duffos_sdk::sync::{Condvar, Mutex, NoValue, Once, bounded, channel};
use duffos_sdk::thread::{self, Builder, JoinHandle, MAX_THREADS};
use duffos_sdk::{Error, mem, println, time};

use crate::THREADS;

/// What came of something: words that say it, or what is wrong.
type Outcome = Result<String, String>;

const CHECKS: [fn() -> Outcome; 10] = [
    names,
    one_lock,
    at_the_same_time,
    workers,
    time_limits,
    once,
    memory,
    stacks,
    one_after_the_other,
    as_many_as_there_can_be,
];

/// Goes through all of them.
pub fn all() -> i32 {
    println!("threads: there are {} processors for me", thread::available());
    let mut wrong = 0;
    for check in CHECKS {
        match check() {
            Ok(words) => println!("threads: {words}"),
            Err(words) => {
                println!("threads: WRONG: {words}");
                wrong += 1;
            }
        }
    }
    if wrong == 0 {
        println!("threads: everything is as it has to be");
        0
    } else {
        println!("threads: {wrong} THINGS ARE NOT AS THEY HAVE TO BE");
        3
    }
}

/// A thread was not started.
pub fn refused(error: Error) -> String {
    format!("a thread did not start: {}", error.message())
}

/// Starts [`THREADS`] threads; each does the same with its own number, from 0 on.
pub fn start<T: Send + 'static>(work: impl Fn(usize) -> T + Send + Sync + 'static) -> Result<Vec<JoinHandle<T>>, String> {
    let work = Arc::new(work);
    (0..THREADS)
        .map(|own| {
            let work = work.clone();
            thread::spawn(&format!("worker {own}"), move || work(own)).map_err(refused)
        })
        .collect()
}

/// The same, and waits for what they come to.
fn together<T: Send + 'static>(work: impl Fn(usize) -> T + Send + Sync + 'static) -> Result<Vec<T>, String> {
    Ok(start(work)?.into_iter().map(JoinHandle::join).collect())
}

/// Where threads wait until all of them may go on.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    fn pass(&self) {
        let (is_open, opened) = &*self.0;
        drop(opened.wait_while(is_open.lock(), |is_open| !*is_open));
    }

    fn open(&self) {
        let (is_open, opened) = &*self.0;
        *is_open.lock() = true;
        opened.notify_all();
    }
}

/// Each finds out who it is, and so does whoever has started it.
fn names() -> Outcome {
    let first = thread::current();
    if first.number() != 1 || !first.name().is_empty() {
        return Err(format!("the first thread takes itself for {} \"{}\"", first.number(), first.name()));
    }
    let threads = start(|own| {
        // Others run in between and ask as well.
        time::yield_now();
        let current = thread::current();
        (own, current.number(), String::from(current.name()))
    })?;
    let mut numbers = Vec::new();
    for handle in threads {
        let started = handle.thread().clone();
        let (own, number, name) = handle.join();
        if number != started.number() || name != started.name() || name != format!("worker {own}") || numbers.contains(&number) {
            return Err(format!("thread {} \"{}\" takes itself for {number} \"{name}\"", started.number(), started.name()));
        }
        numbers.push(number);
    }
    Ok(format!("{THREADS} threads know their numbers and their names"))
}

/// Many additions behind one lock, none of which gets lost.
fn one_lock() -> Outcome {
    const TIMES: u32 = 100_000;
    let sum = Arc::new(Mutex::new(0));
    let start = time::uptime_ms();
    let behind = sum.clone();
    together(move |_| (0..TIMES).for_each(|_| *behind.lock() += 1))?;
    let took = time::uptime_ms() - start;
    let sum = *sum.lock();
    let expected = THREADS as u32 * TIMES;
    if sum != expected {
        return Err(format!("{expected} additions behind one lock came to {sum}"));
    }
    Ok(format!("{THREADS} threads added 1 behind the same lock {TIMES} times each: {sum}, in {took} ms"))
}

/// Two of them answer each other without ever giving their processor away. With one processor
/// an answer takes a turn of the scheduler, and there is hardly one in the time of a tick. With
/// several there are many, as soon as both really run at the same time.
///
/// When that is, is not up to the system alone: a virtual machine has its processors only when
/// the computer it runs on has some to spare. So they go on until it has happened.
fn at_the_same_time() -> Outcome {
    /// How long two that have to take turns are watched.
    const TURNS_MS: u64 = 300;
    /// How long it may take until two that need not have run at the same time.
    const PATIENCE_MS: u64 = 20_000;
    /// More answers than there can be turns in one tick.
    const MANY: u32 = 100;
    /// The number they answer each other with, and the most answers in one tick so far.
    #[derive(Default)]
    struct Game {
        ball: AtomicU32,
        most: AtomicU32,
    }
    let has_several = thread::available() > 1;
    let end = time::uptime_ms() + if has_several { PATIENCE_MS } else { TURNS_MS };
    let play = move |game: &Game, mine: u32| {
        while game.most.load(Ordering::Relaxed) <= MANY {
            // The time goes on with each tick, and stands still in between.
            let tick = time::uptime_ms();
            if tick >= end {
                break;
            }
            let before = game.ball.load(Ordering::Acquire);
            for _ in 0..1000 {
                if game.ball.load(Ordering::Acquire) % 2 == mine {
                    game.ball.fetch_add(1, Ordering::Release);
                }
                spin_loop();
            }
            let answers = game.ball.load(Ordering::Acquire) - before;
            if time::uptime_ms() == tick {
                game.most.fetch_max(answers, Ordering::Relaxed);
            }
        }
    };
    let game = Arc::new(Game::default());
    let others = game.clone();
    let partner = thread::spawn("partner", move || play(&others, 1)).map_err(refused)?;
    play(&game, 0);
    partner.join();
    let most = game.most.load(Ordering::Relaxed);
    match (most > MANY, has_several) {
        (true, true) => Ok(format!("two of them ran at the same time and gave {most} answers in one tick")),
        (false, false) => Ok(format!("two of them took turns on one processor and gave {most} answers in one tick")),
        (_, _) => Err(format!("two of them gave {most} answers in one tick with {} processors", thread::available())),
    }
}

/// Jobs go to some of them and results to others, through channels that are mostly full.
fn workers() -> Outcome {
    const JOBS: u64 = 5000;
    let (jobs, to_do) = bounded::<u64>(4);
    let (results, done) = bounded::<u64>(4);
    let threads = start(move |_| {
        let mut count = 0;
        for job in to_do.iter() {
            if results.send(job * job).is_err() {
                break;
            }
            count += 1;
        }
        count
    })?;
    let sender = thread::spawn("jobs", move || (0..JOBS).all(|job| jobs.send(job).is_ok())).map_err(refused)?;
    // It ends when the last of the workers is gone, and with it the last end to send at.
    let (mut count, mut sum) = (0, 0);
    for result in done.iter() {
        count += 1;
        sum += result;
    }
    let all_sent = sender.join();
    let by_threads: u64 = threads.into_iter().map(JoinHandle::join).sum();
    let expected = (0..JOBS).map(|job| job * job).sum();
    if !all_sent || count != JOBS || by_threads != JOBS || sum != expected {
        return Err(format!("of {JOBS} jobs {count} came back, {by_threads} were done, and the sum is {sum}, not {expected}"));
    }
    Ok(format!("{JOBS} jobs went to {THREADS} threads through a channel with 4 places, and as many results came back"))
}

/// Waiting for what does not happen ends, not too early and not much too late.
fn time_limits() -> Outcome {
    const LIMIT_MS: u64 = 200;
    let (nothing, changed) = (Mutex::new(()), Condvar::new());
    let start = time::uptime_ms();
    let (guard, in_time) = changed.wait_while_for(nothing.lock(), LIMIT_MS, |()| true);
    drop(guard);
    let (_sender, receiver) = channel::<()>();
    let came = receiver.recv_for(LIMIT_MS);
    let took = time::uptime_ms() - start;
    if in_time || came != Err(NoValue::Yet) || !(2 * LIMIT_MS..10 * LIMIT_MS).contains(&took) {
        return Err(format!("waiting twice for {LIMIT_MS} ms took {took} ms (the first in time: {in_time}, the second: {came:?})"));
    }
    Ok(format!("waiting for what does not happen ended when the time was up, twice {LIMIT_MS} ms"))
}

/// All of them want the same value, and one makes it.
fn once() -> Outcome {
    static VALUE: Once<u32> = Once::new();
    static MADE: AtomicU32 = AtomicU32::new(0);
    let found = together(|_| {
        *VALUE.get_or_init(|| {
            let _ = time::sleep_ms(50);
            MADE.fetch_add(1, Ordering::Relaxed) + 7
        })
    })?;
    let made = MADE.load(Ordering::Relaxed);
    if made != 1 || found.iter().any(|&value| value != 7) {
        return Err(format!("a value that is made once was made {made} times, and they found {found:?}"));
    }
    Ok(format!("{THREADS} threads needed the same value, and it was made once"))
}

/// Takes pieces of memory of many sizes and gives them back, and finds in each what it has
/// put there. Returns how many there were, or `None` if something was not there any more.
pub fn use_memory(own: usize, times: usize) -> Option<usize> {
    let mut kept: Vec<Vec<u8>> = Vec::new();
    let mark = |turn: usize| (turn * 31 + own * 7) as u8;
    for turn in 0..times {
        // Small ones mostly, and one now and then that comes from the system directly.
        let bytes = if turn % 64 == 63 { 300 * 1024 } else { 16 << (turn * (own + 3) % 9) };
        kept.push(vec![mark(turn); bytes]);
        if kept.len() > 8 {
            let gone = kept.remove(turn % 8);
            let first = *gone.first()?;
            if gone.iter().any(|&byte| byte != first) {
                return None;
            }
        }
    }
    Some(times)
}

fn memory() -> Outcome {
    const TIMES: usize = 3000;
    let counts = together(|own| use_memory(own, TIMES))?;
    if counts.iter().any(Option::is_none) {
        return Err(String::from("a piece of memory of one thread was changed by another one"));
    }
    Ok(format!("{THREADS} threads took memory and gave it back, {TIMES} pieces each, and every one was whole"))
}

/// Uses `bytes` of the stack. Returns something that depends on all of it.
fn use_stack(bytes: usize) -> usize {
    let block = black_box([bytes as u8; 4096]);
    let below = if bytes > 8192 { use_stack(bytes - 8192) } else { 0 };
    // Looked at after the call, so that the block is still needed then.
    below + usize::from(block.iter().all(|&byte| byte == bytes as u8))
}

/// Each has a stack of the size it asked for.
fn stacks() -> Outcome {
    const LARGE_KIB: usize = 2048;
    let before = mem::info().used;
    let large = Builder::new("large stack").stack_bytes(LARGE_KIB as u64 * 1024);
    // All at once, so that they would get into each other's way.
    let gate = Gate::default();
    let threads = (0..4)
        .map(|_| {
            let gate = gate.clone();
            large.spawn(move || {
                gate.pass();
                use_stack((LARGE_KIB - 256) * 1024 / 2)
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(refused)?;
    let taken = mem::info().used - before;
    gate.open();
    let whole = threads.into_iter().map(JoinHandle::join).all(|blocks| blocks == (LARGE_KIB - 256) / 2 / 8);
    if !whole {
        return Err(String::from("what a thread had on its stack was changed"));
    }
    if (taken as usize) < 4 * LARGE_KIB * 1024 {
        return Err(format!("four stacks of {LARGE_KIB} KiB took {} KiB", taken / 1024));
    }
    Ok(format!("four threads with stacks of {LARGE_KIB} KiB used them"))
}

/// What a thread has had is there again for the next one.
fn one_after_the_other() -> Outcome {
    const COUNT: usize = 200;
    let before = mem::info().used;
    let mut last = 0;
    let (sender, receiver) = channel();
    for turn in 0..COUNT {
        let sender = sender.clone();
        let handle = thread::spawn("short", move || {
            let _ = sender.send(turn);
        })
        .map_err(refused)?;
        last = handle.thread().number();
        // Half of them are waited for. The others go when they have done their work.
        if turn % 2 == 0 {
            handle.join();
        } else {
            drop(handle);
            let _ = receiver.recv_for(0);
        }
    }
    drop(sender);
    // Whoever has sent something is not over yet. Now there is nobody left who sends.
    receiver.iter().count();
    let mut after = mem::info().used;
    for _ in 0..100 {
        if after <= before {
            break;
        }
        let _ = time::sleep_ms(10);
        after = mem::info().used;
    }
    // The heap may have grown by one step.
    if after > before + 256 * 1024 {
        return Err(format!("{COUNT} threads one after the other left {} KiB behind", (after - before) / 1024));
    }
    if (last as usize) < COUNT {
        return Err(format!("the last one of {COUNT} had the number {last}"));
    }
    Ok(format!("{COUNT} threads one after the other left nothing behind"))
}

/// Starts them until the system says no, and waits for all of them. Returns how many there
/// were, how many of them ran, and what the system said. For so long it is asked again if
/// there were fewer than there can be.
fn until_refused(patience_ms: u64) -> (usize, usize, Error) {
    let gate = Gate::default();
    let running = Arc::new(AtomicUsize::new(0));
    let mut threads = Vec::new();
    let start = time::uptime_ms();
    let refusal = loop {
        let (gate, running) = (gate.clone(), running.clone());
        let next = thread::spawn("one of many", move || {
            running.fetch_add(1, Ordering::Relaxed);
            gate.pass();
        });
        match next {
            Ok(thread) => threads.push(thread),
            Err(_) if threads.len() < MAX_THREADS - 1 && time::uptime_ms() - start < patience_ms => {
                let _ = time::sleep_ms(10);
            }
            Err(error) => break error,
        }
    };
    let count = threads.len();
    gate.open();
    threads.into_iter().for_each(JoinHandle::join);
    (count, running.load(Ordering::Relaxed), refusal)
}

/// There are as many as there can be, and again right after the first ones are over.
fn as_many_as_there_can_be() -> Outcome {
    // Before this there were threads that nobody has waited for. They can still be on their way
    // out. After it there are none.
    for patience_ms in [2000, 0] {
        let (count, ran, refusal) = until_refused(patience_ms);
        if count != MAX_THREADS - 1 || refusal != Error::TooManyThreads || ran != count {
            return Err(format!("{count} threads beside the first one, of which {ran} ran, then: {}", refusal.message()));
        }
    }
    Ok(format!("twice {} threads beside the first one, then: {}", MAX_THREADS - 1, Error::TooManyThreads.message()))
}
