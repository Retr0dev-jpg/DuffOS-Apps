//! What a program with several threads can do that it may not, or that would be a mistake in a
//! kernel that looks at the memory of a program once and uses it later.

use alloc::vec::Vec;
use core::hint::spin_loop;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use duffos_sdk::abi::{Error, ThreadSpec, call, thread as limits};
use duffos_sdk::sync::Mutex;
use duffos_sdk::thread::Level;
use duffos_sdk::{env, fs, mem, println, process, sys, thread, time};

use crate::{KERNEL_HIGH, refused};

/// An address of the kernel, as a call takes one.
const KERNEL: u64 = KERNEL_HIGH as u64;

/// Asks for threads and for waiting in ways that cannot be.
pub fn asks_for_the_impossible() -> i32 {
    // Where a thread would begin if one of these did start after all.
    extern "sysv64" fn begins() -> ! {
        println!("faults: A THREAD STARTED THAT I ASKED FOR IN A WAY THAT CANNOT BE.");
        loop {
            let _ = sys::ask_plain(call::THREAD_EXIT, [0; 6]);
        }
    }
    let good = ThreadSpec {
        entry: begins as extern "sysv64" fn() -> ! as usize as u64,
        ..ThreadSpec::default()
    };
    let wrong = [
        ("a thread that begins in the kernel", ThreadSpec { entry: KERNEL, ..good }, Error::BadAddress),
        ("a thread with FS in the kernel", ThreadSpec { base: KERNEL, ..good }, Error::BadAddress),
        ("a thread with a name in the kernel", ThreadSpec { name: KERNEL, name_len: 8, ..good }, Error::BadAddress),
        ("a thread with a stack of a gigabyte", ThreadSpec { stack_bytes: 1 << 30, ..good }, Error::BadArgument),
        ("a thread with a stack of one page", ThreadSpec { stack_bytes: 4096, ..good }, Error::BadArgument),
        ("a thread with a flag that does not exist", ThreadSpec { flags: 1 << 31, ..good }, Error::BadArgument),
        ("a thread with a level it does not say it has", ThreadSpec { level: 1, ..good }, Error::BadArgument),
        (
            "a thread that goes before other programs",
            ThreadSpec { level: Level::Front as u32, flags: limits::WITH_LEVEL, ..good },
            Error::NotAllowed,
        ),
    ];
    let spec_len = size_of::<ThreadSpec>() as u64;
    let mut all = true;
    for (what, spec, expected) in &wrong {
        all &= refused(what, call::THREAD_START, [core::ptr::from_ref(spec) as u64, spec_len, 0, 0, 0, 0], *expected);
    }
    all &= refused("a thread as the kernel says", call::THREAD_START, [KERNEL, spec_len, 0, 0, 0, 0], Error::BadAddress);
    all &= refused(
        "a thread with half a record",
        call::THREAD_START,
        [core::ptr::from_ref(&good) as u64, spec_len / 2, 0, 0, 0, 0],
        Error::BadArgument,
    );

    all &= refused("waiting for a thread that I do not have", call::THREAD_JOIN, [99, 0, 0, 0, 0, 0], Error::NotFound);
    all &= refused("waiting for myself", call::THREAD_JOIN, [0, 0, 0, 0, 0, 0], Error::BadArgument);
    all &= refused("letting go of a thread that I do not have", call::THREAD_DETACH, [99, 0, 0, 0, 0, 0], Error::NotFound);
    all &= refused("letting FS point into the kernel", call::THREAD_BASE, [KERNEL, 0, 0, 0, 0, 0], Error::BadAddress);
    all &= refused("ending with a number of 64 bits", call::THREAD_EXIT, [u64::MAX, 0, 0, 0, 0, 0], Error::BadArgument);

    let number = AtomicU32::new(0);
    let at = number.as_ptr() as u64;
    all &= refused("waiting at a number in the kernel", call::FUTEX_WAIT, [KERNEL, 0, 0, 0, 0, 0], Error::BadAddress);
    all &= refused("waiting at a crooked address", call::FUTEX_WAIT, [at + 1, 0, 0, 0, 0, 0], Error::BadArgument);
    all &= refused("waiting for a number of 64 bits", call::FUTEX_WAIT, [at, 1 << 32, 0, 0, 0, 0], Error::BadArgument);
    all &= refused("waiting for nobody", call::FUTEX_WAIT, [at, 0, 20, 0, 0, 0], Error::TimedOut);
    all &= refused("waking at a crooked address", call::FUTEX_WAKE, [at + 1, 1, 0, 0, 0, 0], Error::BadArgument);
    println!("faults: {}", if all { "every one was refused, and I am still here." } else { "NOT EVERY ONE WAS REFUSED AS EXPECTED." });
    if all { 0 } else { 3 }
}

/// How long one thread hands addresses to calls while another one takes the memory away.
const FOR_MS: u64 = 3000;
/// The most it takes until enough of them were done and enough refused.
const AT_MOST_MS: u64 = 30_000;
/// So many of both are enough.
const ENOUGH: u32 = 1000;
/// The memory that comes and goes: two pages. What the calls are given lies across the border
/// between them, so that some of it can be there and the rest not.
const PAGES_BYTES: usize = 2 * mem::PAGE_BYTES;
const BEFORE_BORDER: u64 = 64;
/// Turns of a loop for which it stays.
const THERE_TURNS: u32 = 1000;

/// One thread takes memory and gives it back without a pause. Another one hands its address to
/// calls that read and write there, one after the other. Each is done or refused, and the kernel
/// is not to be found where the memory has just been.
pub fn takes_memory_away() -> i32 {
    static PLACE: AtomicU64 = AtomicU64::new(0);
    static ENDS: AtomicBool = AtomicBool::new(false);
    let comes_and_goes = thread::spawn("comes and goes", || {
        let mut times = 0u32;
        while !ENDS.load(Ordering::Relaxed) {
            let Ok(block) = mem::map(PAGES_BYTES) else {
                return None;
            };
            PLACE.store(block.as_ptr() as u64, Ordering::Relaxed);
            // About as long as it is away.
            (0..THERE_TURNS).for_each(|_| spin_loop());
            // SAFETY: this program does not use the block. That the kernel is told to use it, and
            // finds it or not, is the point.
            if unsafe { mem::unmap(block, PAGES_BYTES) }.is_err() {
                return None;
            }
            times += 1;
        }
        Some(times)
    });
    let comes_and_goes = match comes_and_goes {
        Ok(thread) => thread,
        Err(error) => {
            println!("faults: a thread did not start: {}", error.message());
            return 1;
        }
    };
    println!("faults: one thread takes memory and gives it back, and I hand its address to calls.");
    while PLACE.load(Ordering::Relaxed) == 0 {
        time::yield_now();
    }

    let path = "/samples/hello.txt";
    // One that this program may store at.
    let key = "apps/faults/tried";
    let ((path_at, path_len), (key_at, key_len)) = (sys::span(path.as_bytes()), sys::span(key.as_bytes()));
    let start = time::uptime_ms();
    let (mut done, mut refused, mut otherwise) = (0u32, 0u32, 0u32);
    // From here on nothing asks the heap of this program for memory: it would come from where the
    // block has been, and the calls would write into it.
    loop {
        let took = time::uptime_ms() - start;
        if took >= AT_MOST_MS || took >= FOR_MS && done.min(refused) >= ENOUGH {
            break;
        }
        let at = PLACE.load(Ordering::Relaxed) + mem::PAGE_BYTES as u64 - BEFORE_BORDER;
        let calls = [
            // Those that write into the memory ...
            (call::RANDOM, [at, 512, 0, 0, 0, 0]),
            (call::CLOCK, [at, 0, 0, 0, 0, 0]),
            (call::MEMORY_INFO, [at, 0, 0, 0, 0, 0]),
            (call::SYSTEM_INFO, [at, 0, 0, 0, 0, 0]),
            (call::SYSTEM_STATE, [at, 512, 0, 0, 0, 0]),
            (call::APPEARANCE, [at, 512, 0, 0, 0, 0]),
            (call::NET_INFO, [at, 0, 0, 0, 0, 0]),
            (call::SCREEN_SIZES, [at, 48, 0, 0, 0, 0]),
            (call::FOLDER, [at, 512, 0, 0, 0, 0]),
            (call::FS_READ, [path_at, path_len, 0, at, 512, 0]),
            (call::FS_METADATA, [path_at, path_len, at, 512, 0, 0]),
            (call::REGISTRY_LIST, [key_at, key_len, at, 512, 0, 0]),
            // ... and those that read from it. What is there is zero: no path, no key, and nowhere
            // for a thread to begin.
            (call::FS_READ, [at, 128, 0, 0, 0, 0]),
            (call::FS_WRITE, [at, 128, at, 128, 0, 0]),
            (call::REGISTRY_READ, [at, 128, 0, 0, 0, 0]),
            (call::REGISTRY_WRITE, [key_at, key_len, at, 128, 0, 0]),
            (call::NET_RESOLVE, [at, 128, at, 0, 0, 0]),
            (call::THREAD_START, [at, size_of::<ThreadSpec>() as u64, 0, 0, 0, 0]),
            (call::FUTEX_WAIT, [at, 1, 0, 0, 0, 0]),
        ];
        for (number, arguments) in calls {
            // SAFETY: what a call writes goes into the block that nobody uses, or nowhere.
            match unsafe { sys::ask(number, arguments) } {
                Ok(_) => done += 1,
                Err(Error::BadAddress) => refused += 1,
                // The memory was there, and what was in it was of no use.
                Err(_) => otherwise += 1,
            }
        }
    }
    ENDS.store(true, Ordering::Relaxed);
    let Some(times) = comes_and_goes.join() else {
        println!("faults: THE SYSTEM DID NOT GIVE ME MEMORY, OR DID NOT TAKE IT BACK.");
        return 3;
    };
    println!("faults: it was there {times} times; {done} calls were done, {refused} refused, {otherwise} had something else to say.");
    if done.min(refused) < ENOUGH {
        println!("faults: THAT IS NOT WHAT I EXPECTED.");
        return 3;
    }
    gives_back_twice()
}

/// Two threads give the same block back at the same moment. One of them is refused, each time.
fn gives_back_twice() -> i32 {
    const TIMES: u32 = 2000;
    static BLOCK: AtomicU64 = AtomicU64::new(0);
    /// Counts up with each block, and each of the two says here how far it is.
    static ROUND: AtomicU32 = AtomicU32::new(0);
    static OTHER: AtomicU32 = AtomicU32::new(0);
    static TAKEN_BACK: AtomicU32 = AtomicU32::new(0);
    fn wait_for(number: &AtomicU32, round: u32) {
        let mut looks = 0u32;
        while number.load(Ordering::Acquire) < round {
            looks += 1;
            // With one processor the other one needs this one.
            if looks.is_multiple_of(100) { time::yield_now() } else { spin_loop() }
        }
    }
    fn give_back() {
        if let Some(block) = NonNull::new(BLOCK.load(Ordering::Relaxed) as *mut u8) {
            // SAFETY: nobody uses the block. That it is named twice is the point.
            TAKEN_BACK.fetch_add(u32::from(unsafe { mem::unmap(block, PAGES_BYTES) }.is_ok()), Ordering::Relaxed);
        }
    }
    let other = thread::spawn("the other one", || {
        for round in 1..=TIMES {
            wait_for(&ROUND, round);
            give_back();
            OTHER.store(round, Ordering::Release);
        }
    });
    let Ok(other) = other else {
        println!("faults: a thread did not start.");
        return 1;
    };
    for round in 1..=TIMES {
        let Ok(block) = mem::map(PAGES_BYTES) else {
            println!("faults: THERE IS NO MEMORY FOR ME.");
            return 3;
        };
        BLOCK.store(block.as_ptr() as u64, Ordering::Relaxed);
        ROUND.store(round, Ordering::Release);
        give_back();
        // The next block may lie where this one was.
        wait_for(&OTHER, round);
    }
    other.join();
    let taken_back = TAKEN_BACK.load(Ordering::Relaxed);
    if taken_back != TIMES {
        println!("faults: I GAVE {TIMES} BLOCKS BACK TWICE, AND THE SYSTEM TOOK {taken_back}.");
        return 3;
    }
    println!("faults: two threads gave {TIMES} blocks back at the same moment, and each was taken once. I am still here.");
    0
}

/// One thread reads memory without a pause while another one gives it back. The processor of the
/// first one has just used it and still remembers where it was.
pub fn reads_what_goes_back() -> i32 {
    static LOOKS: AtomicU32 = AtomicU32::new(0);
    let Ok(block) = mem::map(mem::PAGE_BYTES) else {
        println!("faults: THERE IS NOT ONE PAGE FOR ME.");
        return 3;
    };
    let address = block.as_ptr() as usize;
    let reader = thread::spawn("reader", move || {
        loop {
            // SAFETY: the block is there at first. That it is not later is the point, and this read
            // is expected to end the program then.
            unsafe { core::ptr::read_volatile(address as *const u8) };
            LOOKS.fetch_add(1, Ordering::Relaxed);
        }
    });
    if let Err(error) = reader {
        println!("faults: a thread did not start: {}", error.message());
        return 1;
    }
    while LOOKS.load(Ordering::Relaxed) < 1000 {
        time::yield_now();
    }
    // SAFETY: as above.
    let answer = unsafe { mem::unmap(block, mem::PAGE_BYTES) };
    let before = LOOKS.load(Ordering::Relaxed);
    let _ = time::sleep_ms(1000);
    let after = LOOKS.load(Ordering::Relaxed);
    println!("faults: I GAVE THE MEMORY BACK ({answer:?}) AND READ IT {} TIMES.", after - before);
    3
}

/// Comes to its end while its threads are in the middle of calls, each in another one, and at
/// another moment each time.
pub fn ends_in_calls() -> i32 {
    static HELD: Mutex<()> = Mutex::new(());
    let calls: [fn(); 8] = [
        // Reading a file, and a long list; writing to whoever has started this program.
        || {
            let _ = duffos_sdk::fs::read("/samples/hello.txt");
        },
        || {
            let _ = duffos_sdk::registry::list("system");
        },
        || {
            let _ = duffos_sdk::io::write(&[b'.'; 80]);
        },
        // Memory, a folder, and threads that come and go.
        || {
            if let Ok(block) = mem::map(1024 * 1024) {
                // SAFETY: the block is this thread's, and nobody else has heard of it.
                let _ = unsafe { mem::unmap(block, 1024 * 1024) };
            }
        },
        || {
            let _ = duffos_sdk::fs::list("/System");
        },
        || {
            let _ = thread::spawn("in between", || {}).map(thread::JoinHandle::join);
        },
        // Waiting: for a lock that is never free, and for the time.
        || drop(HELD.lock()),
        || {
            let _ = time::sleep_ms(5);
        },
    ];
    // Never dropped: this function does not come back before the program ends.
    let _held = HELD.lock();
    for work in calls {
        let started = thread::spawn("in a call", move || {
            loop {
                work();
            }
        });
        if let Err(error) = started {
            println!("faults: a thread did not start: {}", error.message());
            return 1;
        }
    }
    let _ = time::sleep_ms(u64::from(env::program() % 23));
    // Every other time another thread than the first one ends the program.
    if env::program().is_multiple_of(2) {
        let _ = thread::spawn("the end", || duffos_sdk::process::exit(0)).map(thread::JoinHandle::join);
    }
    0
}

/// The most that one call writes to a file.
const LONG: usize = 16 << 20;
/// A file of that length that is no program.
const LONG_FILE: &str = "/tmp/faults-long";

/// Has the system keep something long for each of the threads at once: what goes into a file, in a
/// folder that does not exist, and the file of a program, which is none. The system has to refuse
/// that because of the folder and because of the file, and not because it has no memory left.
pub fn hands_over_long_data() -> i32 {
    let Ok(data) = mem::map(LONG) else {
        println!("faults: THERE IS NO MEMORY FOR ME.");
        return 3;
    };
    // SAFETY: the memory is this program's, has zeros in it, and nobody writes to it.
    let data = unsafe { core::slice::from_raw_parts(data.as_ptr(), LONG) };
    if let Err(error) = fs::write(LONG_FILE, data) {
        println!("faults: I CANNOT WRITE A LONG FILE: {}", error.message());
        return 3;
    }
    let writes: fn(&[u8]) -> bool = |data| fs::write("/tmp/faults-nowhere/file", data) == Err(Error::NotFound);
    let starts: fn(&[u8]) -> bool = |_| matches!(process::spawn(LONG_FILE, &[], false), Err(Error::NotAProgram));
    let (mut calls, mut as_expected) = (0, 0);
    for (work, times) in [(writes, 8), (starts, 1)] {
        let mut threads = Vec::new();
        while let Ok(thread) = thread::spawn("long", move || (0..times).filter(|_| work(data)).count()) {
            threads.push(thread);
            calls += times;
        }
        // The memory of those before is back, unless the system has kept what it had for them.
        if threads.len() + 1 < thread::MAX_THREADS {
            println!("faults: I GET {} THREADS ONLY.", threads.len());
            return 3;
        }
        as_expected += threads.into_iter().map(thread::JoinHandle::join).sum::<usize>();
    }
    let _ = fs::remove(LONG_FILE);
    if as_expected == calls {
        println!("faults: {calls} times something long was handed over, and each time it was looked at.");
        0
    } else {
        println!("faults: OF {calls} CALLS ONLY {as_expected} WERE LOOKED AT.");
        3
    }
}
