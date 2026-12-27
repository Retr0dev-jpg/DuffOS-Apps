//! Hands every system call numbers that lie at the edges of what there can be, from many threads
//! at the same time. What comes back does not matter, only that the system is still there: a sum
//! in it that does not fit any more would stop the whole computer.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use duffos_sdk::abi::contract::CALLS;
use duffos_sdk::abi::{FOREVER, ThreadSpec, WindowSpec, call, handle};
use duffos_sdk::process::{self, Exit};
use duffos_sdk::thread::{self, JoinHandle, MAX_THREADS};
use duffos_sdk::{Error, env, mem, println, sys, time};

use crate::{KERNEL_HIGH, KERNEL_LOW, windows};

/// How long it goes on.
const FOR_MS: u64 = 3000;
/// The memory that calls are given to read from and to write to. It ends where this program has
/// none any more.
const ROOM: usize = 4 * mem::PAGE_BYTES;
/// What stands in it at the beginning, again and again: something that can be a path, and that
/// nobody misses. That holds for each beginning of it as well, since a call can be told any
/// length: one that begins with "/tmp" would sooner or later rename that folder.
const TEXT: &[u8; 16] = b"/faults/any/one\0";
/// Calls that are left out: the end of this program; the start of another one, in its two forms, which
/// ends up in the log each time it fails; and two that would mix what is in the memory into what
/// this program says.
const NOT_THESE: [u64; 5] = [call::EXIT, call::SPAWN, call::PROGRAM_START, call::WRITE, call::TEST_LINE];
/// Calls that get memory of their own, into which no other call writes: those that change files,
/// because what comes to stand in the rest can be the name of a file that somebody needs; and the
/// one that starts a thread, which would begin wherever a number in the rest says.
const APART: [u64; 8] = [
    call::FS_WRITE,
    call::FS_CREATE_DIR,
    call::FS_REMOVE,
    call::FS_RENAME,
    call::FS_REPLACE,
    call::FS_SET_TIME,
    call::FILE_OPEN,
    call::THREAD_START,
];
/// Calls about something that is open. What this program says goes out by the handles 1 and 2, and
/// nothing is to be done to those: neither to say more, nor to close them, nor to put something
/// else in their place.
const ABOUT_HANDLES: [u64; 9] = [
    call::HANDLE_READ,
    call::HANDLE_WRITE,
    call::HANDLE_SEEK,
    call::HANDLE_STATE,
    call::HANDLE_SIZE,
    call::HANDLE_SYNC,
    call::HANDLE_LOCK,
    call::HANDLE_COPY,
    call::HANDLE_CLOSE,
];
/// Calls that mostly do not come back with numbers like these, or do not when what is open is a
/// pipe that nobody else has. They are made less often than the others, or soon there would be no
/// thread left to make any.
const RARELY: [u64; 14] = [
    call::SLEEP,
    call::WINDOW_EVENT,
    call::WINDOW_EVENT_ANY,
    call::WAIT,
    call::OUTPUT_READ,
    call::REGISTRY_WATCH,
    call::THREAD_EXIT,
    call::THREAD_JOIN,
    call::FUTEX_WAIT,
    call::SOUND_WRITE,
    call::SOUND_CONTROL,
    call::HANDLE_READ,
    call::HANDLE_WRITE,
    call::POLL,
];

/// How many calls were answered.
static ANSWERED: AtomicU32 = AtomicU32::new(0);

/// Numbers as if by chance, always the same ones after the same beginning.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() >> 33) as usize % limit
    }
}

/// What the numbers are made of that are others each time this program runs.
#[derive(Clone, Copy)]
struct Known {
    /// The memory for the calls of [`APART`], and that for all others.
    apart: u64,
    room: u64,
    /// The first address above the stack of the first thread. The path of this program ends there.
    /// It is looked up before the first call, because one of them may write over the path.
    stack_end: u64,
    /// The number of a program that this one has started, and that of a window it has.
    child: u64,
    window: u64,
}

/// A number for a call. `room` is where its memory is.
fn number(chance: &mut Chance, room: u64, known: &Known) -> u64 {
    // What there is right beside a number is as interesting as the number.
    let beside = chance.below(17) as u64;
    match chance.below(12) {
        // Few of something, and none of it.
        0..=2 => beside,
        // For ever, and nearly so.
        3 => u64::MAX - beside,
        // Where the sign is, in numbers of 64 and of 32 bits, and where those are at their end.
        4 => (1u64 << [31, 32, 63][chance.below(3)]).wrapping_add(beside).wrapping_sub(8),
        // Sizes, and what is just no such size any more.
        5 => {
            let records = [size_of::<ThreadSpec>() as u64, size_of::<WindowSpec>() as u64];
            [records[0], records[1], 512, 4096, 65536][chance.below(5)] + beside % 2
        }
        // The memory: somewhere in it, and so close to its end that not everything fits.
        6 | 7 => room + (chance.below(ROOM / 16) * 16) as u64,
        8 => room + ROOM as u64 - beside,
        // Where only the kernel is, and the end of the stack, behind which there is nothing.
        9 => [KERNEL_HIGH as u64, KERNEL_LOW as u64, known.stack_end - beside][chance.below(3)],
        10 => known.child,
        _ => chance.next(),
    }
}

/// Memory with [`TEXT`] in it.
fn room() -> Result<u64, Error> {
    let room = mem::map(ROOM)?;
    for at in (0..ROOM).step_by(TEXT.len()) {
        // SAFETY: the room is this program's, and nobody else has heard of it.
        unsafe { room.as_ptr().add(at).cast::<[u8; 16]>().write(*TEXT) };
    }
    Ok(room.as_ptr() as u64)
}

/// Makes calls until the program ends, or until one of them does not come back.
fn calls(mut chance: Chance, known: Known) {
    loop {
        let call = CALLS[chance.below(CALLS.len())].number;
        if NOT_THESE.contains(&call) || RARELY.contains(&call) && chance.below(16) != 0 {
            continue;
        }
        let memory = if APART.contains(&call) { known.apart } else { known.room };
        let arguments = [0; 6].map(|_: u64| number(&mut chance, memory, &known));
        // A call with fewer arguments mostly wants the rest to be zero.
        let used = chance.below(7);
        let arguments = core::array::from_fn(|index| if index < used { arguments[index] } else { 0 });
        let is_said_by = |number: u64| number == u64::from(handle::OUTPUT) || number == u64::from(handle::ERRORS);
        if ABOUT_HANDLES.contains(&call) && (is_said_by(arguments[0]) || call == call::HANDLE_COPY && is_said_by(arguments[1])) {
            continue;
        }
        // The upper half of the register can say which window a call is about.
        let upper = match chance.below(8) {
            0 => known.window,
            1 => number(&mut chance, memory, &known),
            _ => 0,
        };
        let call = call | upper << 32;
        // SAFETY: a call can write into the room, which nobody relies on; into memory that another
        // of these calls has just asked for; into the end of the path of this program, which is
        // not read any more; or nowhere. The stacks of the threads and the memory
        // of the heap are at none of the numbers but by a chance of one in millions, and the worst
        // that can come of it is that the system ends this program.
        let _ = unsafe { sys::call(call, arguments) };
        ANSWERED.fetch_add(1, Ordering::Relaxed);
    }
}

/// Nearly for ever: the longest limits there are that are not without one. A kernel that reckons
/// how long that is in another measure comes past the end of all numbers. Returns whether each
/// wait went on until something came.
fn waits_nearly_for_ever() -> Result<bool, Error> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    static WOKEN: AtomicU32 = AtomicU32::new(0);
    let own_file = env::path();
    let mut all = true;
    for less in [1, 2, 9, 14, 15] {
        let limit = FOREVER - less;
        NUMBER.store(0, Ordering::SeqCst);
        let waits = thread::spawn("nearly for ever", move || {
            let answer = sys::ask_plain(call::FUTEX_WAIT, [NUMBER.as_ptr() as u64, 0, limit, 0, 0, 0]);
            WOKEN.fetch_add(1, Ordering::SeqCst);
            answer.is_ok()
        })?;
        let number = waits.thread().number();
        // It gets the time to begin, and is not to come back by itself.
        time::sleep_ms(30)?;
        all &= !waits.is_finished();
        NUMBER.store(1, Ordering::SeqCst);
        sys::ask_plain(call::FUTEX_WAKE, [NUMBER.as_ptr() as u64, 1, 0, 0, 0, 0])?;
        let joined = sys::ask_plain(call::THREAD_JOIN, [number.into(), limit, 0, 0, 0, 0]);
        // This one asks the system again, which does not know the thread any more.
        all &= joined.is_ok() && waits.join();

        // A program that says something after a moment, and ends after another one.
        let child = process::spawn(own_file, &["bad-call"], true)?;
        let mut words = [0; 64];
        let read = child.read_output(&mut words, limit)?;
        all &= read.is_some_and(|read| read > 0);
        while child.read_output(&mut words, limit)?.is_some() {}
        all &= matches!(child.wait_timeout(limit)?, Some(Exit::Exited(0)));
    }
    Ok(all && WOKEN.load(Ordering::SeqCst) == 5)
}

pub fn hands_over_edges() -> i32 {
    match waits_nearly_for_ever() {
        Ok(true) => println!("faults: I waited nearly for ever, and each time only until something came."),
        Ok(false) => {
            println!("faults: A WAIT DID NOT GO ON UNTIL SOMETHING CAME.");
            return 3;
        }
        Err(error) => {
            println!("faults: I CANNOT WAIT NEARLY FOR EVER: {}", error.message());
            return 3;
        }
    }
    let (Ok(apart), Ok(room)) = (room(), room()) else {
        println!("faults: THERE IS NO MEMORY FOR ME.");
        return 3;
    };
    let Ok(child) = process::spawn(env::path(), &["loop"], true) else {
        println!("faults: a program did not start.");
        return 1;
    };
    let seed = AtomicU64::new(0);
    // SAFETY: the kernel writes eight bytes into a number that has them.
    let _ = unsafe { sys::ask(call::RANDOM, [seed.as_ptr() as u64, 8, 0, 0, 0, 0]) };
    let seed = seed.into_inner() | 1;
    println!("faults: numbers from the edges for every call, beginning with {seed:#x}.");
    let known = Known {
        apart,
        room,
        stack_end: env::path().as_bytes().as_ptr_range().end as u64,
        child: u64::from(child.id()),
        window: windows::open_some(),
    };
    let start = time::uptime_ms();
    let mut started = 0u64;
    while time::uptime_ms() - start < FOR_MS {
        // Sooner or later each of them waits for something that never comes. Others take over, as
        // long as there is room for them; whoever ends is waited for by the others, if at all.
        let chance = Chance(seed.wrapping_add(started.wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1);
        if let Ok(handle) = thread::spawn("edges", move || calls(chance, known)) {
            started += 1;
            core::mem::forget::<JoinHandle<()>>(handle);
        }
        let _ = time::sleep_ms(if started < 4 { 0 } else { FOR_MS / MAX_THREADS as u64 });
    }
    let _ = child.kill();
    println!(
        "faults: {} calls were answered, to {started} threads, and I am still here.",
        ANSWERED.load(Ordering::Relaxed)
    );
    0
}
