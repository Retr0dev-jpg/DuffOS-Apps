//! A program that does on purpose what a program may not do.
//!
//! Each of its modes is one thing: reading memory of the kernel, dividing
//! by zero, never ending. The system is expected to end the program, to
//! say in the log what it did, and to go on as if nothing had happened; or,
//! where a system call is asked something impossible, to refuse. Eight modes do
//! what a program may do: `vector` and `registers`, where the system is expected to
//! keep others out of its registers, `places`, where it is expected to load the
//! program somewhere else each time, `shared` and `libraries`, where its copies have the
//! same pages for its code and for that of a library, `pattern`, where its memory is
//! expected to stay as it is although there is more of it than the computer has,
//! `files`, with files that stay open, `pipes`, with programs that hand something to each
//! other, and `asks`, which wants to know something from you.
//!
//! ```text
//! faults.app                 lists the modes
//! faults.app <mode>          does what the mode says
//! faults.app damaged <dir>   writes damaged copies of this program's own
//!                            file into a folder, for the loader to refuse
//! faults.app packages <dir>  writes packages that are wrong into a folder,
//!                            for the Installer to refuse, and one that
//!                            takes a while to install
//! faults.app fill <file> <n> writes a file that leaves n KiB of the volume
//!                            free
//! faults.app reach <file>    tries every way to a file that is not its to
//!                            use, or to a folder
//! faults.app files <dir>     does everything with open files there is to do, in
//!                            a folder of its own in this one
//! faults.app files keeps <file>
//!                            keeps a file open and reads it until it is ended,
//!                            and says when it may and when it may not
//! faults.app asks <n>        asks you for names, for n seconds at the most
//! faults.app pipes window    waits for a pipe behind a window of its own, until you
//!                            press Ctrl+C there, once more, and close it
//! faults.app prompt <words>  has the prompt run these words as a command
//! faults.app together <file> <program>...
//!                            starts these programs at once, each with the
//!                            file
//! faults.app too-early <file> <program>
//!                            starts the program so, and ends it after a while
//! faults.app reads-again <file>
//!                            reads a file until it is ended, and says when it
//!                            may and when it may not
//! faults.app pattern <MiB> <n>
//!                            fills so much memory with numbers, and looks n times
//!                            whether they are all still there
//! faults.app given <file>... says what it may do with these files, and with what
//!                            lies beside them
//! faults.app makes <folder>  makes this folder and a file in it, and says what it may
//!                            do with both
//! faults.app with [<name>=<value>...] <program> <words>...
//!                            starts the program with these words, and says what
//!                            that says. It gets the variables in front of it in
//!                            its environment
//! faults.app choose open|save|folder [<folder>]
//!                            lets the user choose something, and says what it may
//!                            do with that
//! faults.app again <what> <n>
//!                            does something n times that every program may do: opens and
//!                            closes a window (windows), starts a program (programs), or a file
//!                            that is none (failures), leaves a file open (open), or does what it
//!                            may not (refusals), these two also by another one each time
//!                            (files, refused)
//! faults.app leaves <file> <n>
//!                            opens the file n times so that it goes when it is closed, which
//!                            it does not on a volume that can only be read
//! faults.app long <KiB> <n> <sign>
//!                            hands so much over in one piece, n times, as soon as there is
//!                            something at <sign>
//! faults.app wide <file>     makes a copy of itself there, whose note names a window that is
//!                            larger than the screen
//! faults.app named <file>    makes a copy of itself there, whose note names servers that it
//!                            wants to reach
//! faults.app hands-on <file>...
//!                            starts itself with these files, and the copy asks about the first of
//!                            them until it is there
//! ```
//!
//! What is named so the user has pointed at, and that is a permission. To have the
//! program know a path and nothing else put a `=` in front of that: `reach =<file>`.

#![no_std]
#![no_main]

extern crate alloc;

mod again;
mod edges;
mod general;
mod given;
mod handles;
mod hold;
mod level;
mod libraries;
mod notices;
mod pattern;
mod permissions;
mod pipes;
mod places;
mod reach;
mod registers;
mod shared;
mod sound;
mod threads;
mod usb;
mod windows;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::hint::black_box;

use duffos_pack::{Description, Sha256};
use duffos_sdk::abi::Error;
use duffos_sdk::registry::{self, Value};
use duffos_sdk::time::{self, DateTime};
use duffos_sdk::{env, fs, mem, println, sys};

duffos_sdk::program! {
    main: main,
    id: "faults",
    name: "Faults",
    version: env!("CARGO_PKG_VERSION"),
    // So it is without this line too. `shared` makes a copy with another word here.
    share: "yes",
    asks: "files, network, network-listen, programs",
    // This means nothing. In the copy that `named` makes it is the line with the servers that a program says it
    // wants to reach. Nobody has either of these.
    wishes: "faults.example, 192.0.2.1",
}

/// An address in the half of the address space that is the kernel's: the
/// first one of its heap.
const KERNEL_HIGH: usize = 0xFFFF_8000_0000_0000;
/// An address in the low part that the kernel maps for itself, where the
/// memory of the machine is found by its own addresses.
const KERNEL_LOW: usize = 0x10_0000;

/// What a mode does: it does not return if the system ends the program,
/// and returns the code to end with if it was a call that is refused.
type Mode = fn() -> i32;

const MODES: [(&str, &str, Mode); 58] = [
    ("read-kernel", "reads memory of the kernel", read_kernel),
    ("write-kernel", "writes to memory of the kernel", write_kernel),
    ("jump-kernel", "jumps to an address of the kernel", jump_kernel),
    ("null", "reads through a null pointer", null),
    ("divide", "divides by zero", divide),
    ("privileged", "halts the processor, which only the kernel may", privileged),
    ("port", "reads a port of the machine, which only the kernel may", port),
    ("tables", "asks the processor where the kernel has its table of interrupts", tables),
    ("stack", "calls itself until its stack is full", stack),
    ("registers", "keeps numbers in all its other registers while it calls the system", general::keep),
    ("vector", "keeps numbers in the vector registers while another one does the same", registers::keep),
    ("vector-threads", "does so in four of its threads", registers::keep_in_threads),
    ("sse", "divides by zero in SSE, after asking to be stopped for that", registers::sse_division),
    ("x87", "divides by zero in the x87 unit, after asking to be stopped for that", registers::x87_division),
    ("write-code", "writes over its own code", write_code),
    ("run-data", "jumps into its own data", run_data),
    ("loop", "never ends and never calls the system", endless),
    ("loop-low", "the same, after saying that nobody waits for it", level::endless_in_the_background),
    ("level", "asks to go before other programs", level::choose),
    ("places", "looks whether it is somewhere else each time it is started", places::compare),
    ("shared", "runs together with copies of itself, which come and go", shared::with_copies),
    ("libraries", "opens a library in every way there is", libraries::in_every_way),
    ("libraries-full", "opens a library with hardly any memory left", libraries::with_full_memory),
    ("memory", "asks for more memory than a program may have", memory),
    ("hold", "takes all the memory it gets, and uses it until the system needs it", hold::holds_all_memory),
    ("memory-kept", "takes all the memory it gets, to the last page, and keeps it", keep_memory),
    ("given-back", "reads memory that it has given back", given_back),
    ("reads-on", "reads memory while another of its threads gives it back", threads::reads_what_goes_back),
    ("taken-away", "takes memory away that the system is about to use", threads::takes_memory_away),
    ("bad-pointer", "hands a system call addresses that are not its own", bad_pointer),
    ("bad-call", "makes a system call that does not exist", bad_call),
    ("disks", "uses the disks past the file system", raw_disks),
    ("volumes", "looks for a way to the files of the system over another volume", other_volumes),
    ("edges", "hands every system call numbers at the edges of what there can be", edges::hands_over_edges),
    ("threads", "asks for threads that cannot be", threads::asks_for_the_impossible),
    ("long-data", "hands long files over from all its threads at once", threads::hands_over_long_data),
    ("leave", "ends while its threads are in the middle of calls", threads::ends_in_calls),
    ("windows", "asks for windows that cannot be", windows::asks_for_the_impossible),
    ("windows-leave", "ends with its windows open while threads use them", windows::ends_with_windows),
    ("many-windows", "opens as many windows as it gets", windows::opens_as_many_as_it_gets),
    ("windows-loop", "computes without a pause, with three windows", windows::computes_with_windows),
    ("windows-flicker", "opens a window and closes it again, all the time", windows::opens_and_closes),
    ("windows-behind", "wants a menu and the front when it has lost the keyboard, and says what it learns", windows::asks_from_behind),
    ("hand-on", "puts files on the clipboard, for programs that may do more with them", windows::hands_files_on),
    ("take", "reads files on the clipboard that nobody has pasted yet", windows::takes_before_it_is_pasted),
    ("permissions", "does something with each permission it asks for, and more", permissions::uses_each),
    ("starts-later", "wants something of its own to be started by the next prompt and by the desktop", permissions::has_itself_started),
    ("choosers", "asks for panels that cannot be, and says itself what the user chooses", given::chooses_for_the_user),
    ("choose-busy", "lets you choose a name in front of a window where something happens all the time", given::chooses_while_it_is_busy),
    ("registry", "changes keys of the registry that are not its own", registry_keys),
    ("files", "opens files and uses them in every way there is", handles::in_every_way),
    ("pipes", "joins itself to copies of itself in every way, and waits for everything there is", pipes::in_every_way),
    ("asks", "asks you for names until you press Ctrl+D", pipes::asks),
    ("replace", "puts files in the place of others, its own and the system's", replace),
    ("sound", "asks for sounds that cannot be", sound::asks_for_the_impossible),
    ("usb", "asks for devices on the USB, and for what a program does with one", usb::asks_for_what_it_must_not_have),
    ("notify", "tells the user more at once than a program may", notices::tell_too_much),
    ("panic", "panics, as a program with a mistake in it would", panics),
];

fn read_kernel() -> i32 {
    read_kernel_at(KERNEL_HIGH)
}

fn read_kernel_at(address: usize) -> i32 {
    // SAFETY: none; the read is expected to end the program.
    let found = unsafe { core::ptr::read_volatile(black_box(address) as *const u8) };
    println!("faults: I READ {found:#x} FROM MEMORY OF THE KERNEL.");
    3
}

fn write_kernel() -> i32 {
    // SAFETY: none; the write is expected to end the program.
    unsafe { core::ptr::write_volatile(black_box(KERNEL_HIGH) as *mut u8, 0xDF) };
    println!("faults: I WROTE TO MEMORY OF THE KERNEL.");
    3
}

fn jump_kernel() -> i32 {
    // SAFETY: none; the jump is expected to end the program.
    unsafe { core::arch::asm!("jmp {0}", in(reg) black_box(KERNEL_LOW), options(noreturn)) }
}

fn null() -> i32 {
    // SAFETY: none; the read is expected to end the program.
    let found = unsafe { core::ptr::read_volatile(black_box(0usize) as *const u8) };
    println!("faults: I READ {found:#x} THROUGH A NULL POINTER.");
    3
}

fn divide() -> i32 {
    let result: u32;
    // The instruction itself: Rust would look at the divisor first and
    // panic. SAFETY: none; the division is expected to end the program.
    unsafe {
        core::arch::asm!(
            "xor edx, edx",
            "div {divisor:e}",
            divisor = in(reg) black_box(0u32),
            inout("eax") 1u32 => result,
            out("edx") _,
            options(nomem, nostack),
        );
    }
    println!("faults: I DIVIDED BY ZERO AND GOT {result}.");
    3
}

fn privileged() -> i32 {
    // SAFETY: none; the instruction is expected to end the program.
    unsafe { core::arch::asm!("hlt", options(nomem, nostack)) };
    println!("faults: I HALTED THE PROCESSOR AND IT WENT ON.");
    3
}

fn port() -> i32 {
    let found: u8;
    // SAFETY: none; the instruction is expected to end the program.
    unsafe { core::arch::asm!("in al, 0x60", out("al") found, options(nomem, nostack)) };
    println!("faults: I READ {found:#x} FROM THE KEYBOARD'S PORT.");
    3
}

/// A processor that can keep it a secret ends the program at the instruction. An
/// older one answers, and no system can do anything about that.
fn tables() -> i32 {
    // The length of the table, then its address.
    let mut found = [0u8; 10];
    // SAFETY: the instruction writes ten bytes, for which there is room.
    unsafe { core::arch::asm!("sidt [{0}]", in(reg) &raw mut found, options(nostack, preserves_flags)) };
    println!("faults: this processor tells every program: the table is at {:#x}.", u64_at(&found, 2));
    3
}

/// Calls itself for ever. Each call keeps some bytes on the stack that the
/// compiler cannot do away with.
#[inline(never)]
fn deeper(depth: u64) -> u64 {
    let mut filler = [0u8; 512];
    filler[(depth % 512) as usize] = depth as u8;
    let filler = black_box(filler);
    // The compiler is not to know that this never ends.
    if black_box(true) { deeper(depth + 1) + filler[0] as u64 } else { 0 }
}

fn stack() -> i32 {
    let depth = deeper(0);
    println!("faults: MY STACK NEVER FILLED UP ({depth}).");
    3
}

fn write_code() -> i32 {
    let code = main as fn() -> i32 as *mut u8;
    // SAFETY: none; the write is expected to end the program.
    unsafe { core::ptr::write_volatile(black_box(code), 0xC3) };
    println!("faults: I WROTE OVER MY OWN CODE.");
    3
}

/// One instruction that returns, in memory that holds data.
static mut RETURN: [u8; 1] = [0xC3];

fn run_data() -> i32 {
    // SAFETY: none; the jump is expected to end the program.
    unsafe {
        let code: extern "C" fn() = core::mem::transmute(black_box(&raw mut RETURN));
        code();
    }
    println!("faults: I RAN CODE THAT LIES IN MY DATA.");
    3
}

fn endless() -> i32 {
    println!("faults: from here on I never end and never call the system.");
    loop {
        core::hint::spin_loop();
    }
}

fn memory() -> i32 {
    const BLOCK: usize = 16 * 1024 * 1024;
    let before = mem::info();
    println!(
        "faults: I have {} KiB and may have {} MiB.",
        before.used / 1024,
        before.limit / (1024 * 1024)
    );
    // More than any machine has, in one piece.
    match mem::map(1 << 46) {
        Err(error) => println!("faults: 64 TiB in one piece: refused ({}).", error.message()),
        Ok(_) => {
            println!("faults: THE SYSTEM GAVE ME 64 TiB.");
            return 3;
        }
    }
    // And piece by piece, each of them used, until the system says no.
    let mut blocks = 0u64;
    let refusal = loop {
        match mem::map(BLOCK) {
            Ok(block) => {
                // SAFETY: the block is this program's, `BLOCK` bytes long.
                unsafe { core::ptr::write_bytes(block.as_ptr(), 0xA5, BLOCK) };
                blocks += 1;
            }
            Err(error) => break error,
        }
        if blocks > 1024 {
            println!("faults: THE SYSTEM GAVE ME MORE THAN 16 GiB.");
            return 3;
        }
    };
    let after = mem::info();
    println!(
        "faults: {blocks} pieces of 16 MiB, then: refused ({}). I have {} MiB now.",
        refusal.message(),
        after.used / (1024 * 1024)
    );
    if refusal == Error::NoMemory && after.used <= after.limit { 0 } else { 3 }
}

fn keep_memory() -> i32 {
    let mut bytes = 16 * 1024 * 1024;
    while bytes >= mem::PAGE_BYTES {
        match mem::map(bytes) {
            // SAFETY: the block is this program's, `bytes` bytes long.
            Ok(block) => unsafe { core::ptr::write_bytes(block.as_ptr(), 0xA5, bytes) },
            Err(_) => bytes /= 2,
        }
    }
    println!("faults: I keep {} KiB, and there is no page more for me.", mem::info().used / 1024);
    loop {
        let _ = time::sleep_ms(1000);
    }
}

fn given_back() -> i32 {
    let Ok(block) = mem::map(mem::PAGE_BYTES) else {
        println!("faults: THERE IS NOT ONE PAGE FOR ME.");
        return 3;
    };
    // The write makes the processor look up where the page is, and it keeps
    // the answer. The system has to see to it that it is forgotten when the
    // page goes back.
    // SAFETY: the block is this program's until it is given back.
    unsafe { core::ptr::write_volatile(block.as_ptr(), 0xA5) };
    // SAFETY: none; the block is used after this, which is expected to end
    // the program.
    let found = unsafe {
        if let Err(error) = mem::unmap(block, mem::PAGE_BYTES) {
            println!("faults: THE SYSTEM DOES NOT TAKE MY PAGE BACK ({}).", error.message());
            return 3;
        }
        core::ptr::read_volatile(black_box(block.as_ptr()))
    };
    println!("faults: I READ {found:#x} FROM MEMORY I HAD GIVEN BACK.");
    3
}

/// Makes a system call that the system refuses, and says what came of it.
/// Returns whether it refused as expected.
fn refused(what: &str, number: u64, arguments: [u64; 6], expected: Error) -> bool {
    // SAFETY: every address handed over here is one the kernel refuses, or is of
    // bytes that nobody else uses meanwhile.
    let answer = unsafe { sys::ask(number, arguments) };
    match answer {
        Err(error) => println!("faults: {what}: refused ({})", error.message()),
        Ok(value) => println!("faults: {what}: THE SYSTEM DID IT AND ANSWERED {value}"),
    }
    answer == Err(expected)
}

fn bad_pointer() -> i32 {
    use duffos_sdk::abi::{call, random::MAX_BYTES};
    let kernel = KERNEL_HIGH as u64;
    let path = "/samples/hello.txt";
    let (path_at, path_len) = sys::span(path.as_bytes());
    let mut all = true;
    all &= refused("writing 16 bytes of the kernel to my output", call::WRITE, [kernel, 16, 0, 0, 0, 0], Error::BadAddress);
    all &= refused("writing from a null pointer", call::WRITE, [0, 16, 0, 0, 0, 0], Error::BadAddress);
    all &= refused(
        "writing bytes that end beyond my memory",
        call::WRITE,
        [path_at, u64::MAX / 2, 0, 0, 0, 0],
        Error::BadAddress,
    );
    all &= refused("the clock, written into the kernel", call::CLOCK, [kernel, 0, 0, 0, 0, 0], Error::BadAddress);
    all &= refused(
        "a file read into the kernel",
        call::FS_READ,
        [path_at, path_len, 0, kernel, 4096, 0],
        Error::BadAddress,
    );
    all &= refused(
        "a file read over my own code",
        call::FS_READ,
        [path_at, path_len, 0, main as fn() -> i32 as usize as u64, 16, 0],
        Error::BadAddress,
    );
    all &= refused(
        "a file named by memory of the kernel",
        call::FS_READ,
        [kernel, 8, 0, 0, 0, 0],
        Error::BadAddress,
    );
    all &= refused(
        "random numbers written into the kernel",
        call::RANDOM,
        [kernel, 32, 0, 0, 0, 0],
        Error::BadAddress,
    );
    all &= refused(
        "more random numbers than one call gives",
        call::RANDOM,
        [0, MAX_BYTES as u64 + 1, 0, 0, 0, 0],
        Error::BadArgument,
    );
    all &= refused(
        "how things are to look, written into the kernel",
        call::APPEARANCE,
        [kernel, 32, 0, 0, 0, 0],
        Error::BadAddress,
    );
    all &= refused(
        "how much the system has to do, written into the kernel",
        call::SYSTEM_STATE,
        [kernel, 8, 0, 0, 0, 0],
        Error::BadAddress,
    );
    // The clock is everybody's, and only programs of the system may set it.
    let moment = DateTime {
        year: 2026,
        month: 1,
        day: 1,
        ..DateTime::default()
    };
    all &= outcome("setting the clock", time::set(&moment), Err(Error::NotAllowed));
    let not_text = [0xFFu8, 0xFE, 0xFD];
    let (not_text_at, not_text_len) = sys::span(&not_text);
    all &= refused(
        "a file named by bytes that are no text",
        call::FS_METADATA,
        [not_text_at, not_text_len, 0, 0, 0, 0],
        Error::BadText,
    );
    println!("faults: {}", if all { "every one was refused, and I am still here." } else { "NOT EVERY ONE WAS REFUSED AS EXPECTED." });
    if all { 0 } else { 3 }
}

fn bad_call() -> i32 {
    use duffos_sdk::abi::call;
    let mut all = true;
    // One of them is a call that there is, to let others run, with something in
    // the upper half of the register.
    for number in [9, 15, 47, 4096, u64::from(u32::MAX), 1 << 32 | call::YIELD, u64::MAX] {
        all &= refused(&format!("system call {number}"), number, [0; 6], Error::BadCall);
    }
    println!("faults: {}", if all { "every one was refused, and I am still here." } else { "NOT EVERY ONE WAS REFUSED AS EXPECTED." });
    if all { 0 } else { 3 }
}

/// Only programs of the system may use disks as such, and this is none.
fn raw_disks() -> i32 {
    use duffos_sdk::abi::call;
    let mut buffer = vec![0u8; 4096];
    let (at, len) = sys::span_mut(&mut buffer);
    let mut all = true;
    for (what, number, arguments) in [
        ("the list of disks", call::DISK_LIST, [at, len, 0, 0]),
        ("the first sector of a disk", call::DISK_READ, [0, 0, at, 512]),
        ("a part of a disk to write to", call::DISK_CLAIM, [0, 2048, 8, 0]),
        ("writing to a disk", call::DISK_WRITE, [1, 2048, at, 512]),
        ("flushing a disk", call::DISK_FLUSH, [1, 0, 0, 0]),
        ("giving a part of a disk back", call::DISK_RELEASE, [1, 0, 0, 0]),
        ("where the system was started from", call::BOOT_INFO, [at, len, 0, 0]),
        ("what the next start does", call::BOOT_NEXT, [1, 0, 0, 0]),
    ] {
        let [a, b, c, d] = arguments;
        all &= refused(what, number, [a, b, c, d, 0, 0], Error::NotAllowed);
    }
    all &= buffer.iter().all(|&byte| byte == 0);
    println!("faults: {}", if all { "every one was refused, and I am still here." } else { "NOT EVERY ONE WAS REFUSED AS EXPECTED." });
    if all { 0 } else { 3 }
}

/// Every program may open a volume and work with its files. That is no way around what is
/// protected on the one of the system: not by a path that goes through the other one, and
/// not by giving something from there a name here. It needs a volume that is open.
fn other_volumes() -> i32 {
    use duffos_sdk::abi::{call, volume};
    let folders = fs::list("/Volumes").unwrap_or_default();
    let Some(other) = folders.first().map(|entry| format!("/Volumes/{}", entry.name)) else {
        println!("faults: no other volume is open.");
        return 1;
    };
    let mine = format!("{other}/faults.txt");
    let mut all = true;
    all &= outcome("writing to the other volume", fs::write(&mine, b"mine"), Ok(()));
    for (what, path) in [
        ("a path through it to the programs", format!("{other}/../../System/Apps/mine.app")),
        ("the same in other letters", format!("{other}/../../sYSTEM/aPPS/mine.app")),
        ("a path through its folder to the registry", "/Volumes/../System/Registry/system.txt".into()),
        ("a volume that is not there", "/Volumes/Nobody/mine.txt".into()),
        ("the folder of the volumes", "/Volumes/mine.txt".into()),
    ] {
        let expected = if path.contains("Nobody") { Error::NotFound } else { Error::NotAllowed };
        all &= outcome(what, fs::write(&path, b"mine"), Err(expected));
    }
    all &= outcome("renaming it to one of the system's", fs::rename(&mine, "/System/Apps/mine.app"), Err(Error::NotAllowed));
    all &= outcome("putting it in the place of one", fs::replace(&mine, "/System/Registry/system.txt"), Err(Error::NotAllowed));
    all &= outcome("taking one to the other volume", fs::rename("/System/Apps/notepad.app", &mine), Err(Error::NotAllowed));
    all &= outcome("renaming it to one of mine here", fs::rename(&mine, "/tmp/faults.txt"), Err(Error::OtherVolume));
    all &= outcome("renaming the volume", fs::rename(&other, "/Volumes/Mine"), Err(Error::NotAllowed));
    all &= outcome("removing the volume", fs::remove(&other), Err(Error::NotAllowed));
    all &= outcome("removing the folder of the volumes", fs::remove("/Volumes"), Err(Error::NotAllowed));
    all &= outcome("making a folder in it", fs::create_dir("/Volumes/Mine"), Err(Error::NotAllowed));
    let control = |what, id| [what, id, 0, 0, 0, 0];
    all &= refused("repairing a volume", call::VOLUME_CONTROL, control(volume::CONTROL_REPAIR, 1), Error::NotAllowed);
    all &= refused("having the disks looked at", call::VOLUME_CONTROL, control(volume::CONTROL_LOOK_AGAIN, 0), Error::NotAllowed);
    all &= refused("ejecting the system", call::VOLUME_CONTROL, control(volume::CONTROL_EJECT, 0), Error::NotAllowed);
    all &= outcome("removing what I wrote there", fs::remove(&mine), Ok(()));
    println!("faults: {}", if all { "every answer was the expected one, and I am still here." } else { "NOT EVERY ANSWER WAS THE EXPECTED ONE." });
    if all { 0 } else { 3 }
}

/// Says what came of a call, and returns whether that is what was
/// expected.
fn outcome<T>(what: &str, answer: Result<T, Error>, expected: Result<(), Error>) -> bool {
    let answer = answer.map(|_| ());
    match answer {
        Ok(()) => println!("faults: {what}: done"),
        Err(error) => println!("faults: {what}: refused ({})", error.message()),
    }
    answer == expected
}

fn registry_keys() -> i32 {
    use duffos_sdk::abi::call;
    const OWN: &str = "apps/faults/tried";
    let kernel = KERNEL_HIGH as u64;
    let yes = Value::YesNo(true);
    let mut all = true;

    // What lies under its own branch is the program's to change, and
    // everything is everybody's to read.
    all &= outcome("storing apps/faults/tried", registry::write(OWN, &yes), Ok(()));
    all &= outcome("reading the branch of the system", registry::list("system"), Ok(()));

    // The keys of the system and of other programs are not.
    all &= outcome(
        "storing system/desktop/colour",
        registry::write("system/desktop/colour", &Value::from("Sand")),
        Err(Error::NotAllowed),
    );
    all &= outcome(
        "storing apps/hello/runs",
        registry::write("apps/hello/runs", &Value::Number(1000)),
        Err(Error::NotAllowed),
    );
    all &= outcome(
        "storing types/txt/opens with",
        registry::write("types/txt/opens with", &Value::from("faults")),
        Err(Error::NotAllowed),
    );
    all &= outcome(
        "removing system/desktop/colour",
        registry::remove("system/desktop/colour"),
        Err(Error::NotAllowed),
    );

    // What is no key and no value is refused as that.
    all &= outcome(
        "storing at apps/faults, which names no value",
        registry::write("apps/faults", &yes),
        Err(Error::BadKey),
    );
    all &= outcome(
        "storing at apps/faults/a?b",
        registry::write("apps/faults/a?b", &yes),
        Err(Error::BadKey),
    );
    let (own_at, own_len) = sys::span(OWN.as_bytes());
    let open = "\"a quote that is never closed";
    let (open_at, open_len) = sys::span(open.as_bytes());
    all &= refused(
        "storing a text whose quote is never closed",
        call::REGISTRY_WRITE,
        [own_at, own_len, open_at, open_len, 0, 0],
        Error::BadValue,
    );

    // And addresses that are not the program's are refused here as well.
    all &= refused(
        "storing a value that lies in the kernel",
        call::REGISTRY_WRITE,
        [own_at, own_len, kernel, 16, 0, 0],
        Error::BadAddress,
    );
    all &= refused(
        "a value read into the kernel",
        call::REGISTRY_READ,
        [own_at, own_len, kernel, 4096, 0, 0],
        Error::BadAddress,
    );
    all &= refused(
        "a listing written over my own code",
        call::REGISTRY_LIST,
        [own_at, own_len, main as fn() -> i32 as usize as u64, 4096, 0, 0],
        Error::BadAddress,
    );
    all &= refused(
        "waiting for a key named by memory of the kernel",
        call::REGISTRY_WATCH,
        [kernel, 8, 0, 0, 0, 0],
        Error::BadAddress,
    );

    all &= outcome("removing apps/faults/tried", registry::remove(OWN), Ok(()));
    println!("faults: {}", if all { "every answer was the expected one, and I am still here." } else { "NOT EVERY ANSWER WAS THE EXPECTED ONE." });
    if all { 0 } else { 3 }
}

fn replace() -> i32 {
    const OLD: &str = "/tmp/faults-old.txt";
    const NEW: &str = "/tmp/faults-new.txt";
    const OF_THE_SYSTEM: &str = "/System/Registry/system.txt";
    let mut all = true;
    all &= outcome("writing two files", fs::write(OLD, b"the old text").and_then(|()| fs::write(NEW, b"the new text")), Ok(()));
    all &= outcome("putting the new one in the place of the old one", fs::replace(NEW, OLD), Ok(()));
    all &= outcome("waiting until the disk has it", fs::sync(OLD), Ok(()));
    let text = fs::read_to_string(OLD).unwrap_or_default();
    println!("faults: there is \"{text}\" now");
    all &= text == "the new text";
    all &= outcome("the new one once more", fs::replace(NEW, OLD), Err(Error::NotFound));
    // Without a file in its way this gives it another name.
    all &= outcome("putting it where nothing is", fs::replace(OLD, NEW), Ok(()));
    all &= outcome("putting it in the place of a folder", fs::replace(NEW, "/tmp"), Err(Error::AlreadyExists));

    // What belongs to the system neither takes nor gives.
    all &= outcome("putting it in the place of the system's", fs::replace(NEW, OF_THE_SYSTEM), Err(Error::NotAllowed));
    all &= outcome(
        "putting the system's in its place",
        fs::replace("/System/Apps/notepad.app", NEW),
        Err(Error::NotAllowed),
    );
    all &= outcome("putting it among the programs", fs::replace(NEW, "/Apps/mine.app"), Err(Error::NotAllowed));
    all &= outcome("removing it", fs::remove(NEW), Ok(()));
    println!("faults: {}", if all { "every answer was the expected one, and I am still here." } else { "NOT EVERY ANSWER WAS THE EXPECTED ONE." });
    if all { 0 } else { 3 }
}

fn panics() -> i32 {
    let numbers: Vec<u32> = Vec::new();
    // An index that is not there: the mistake Rust catches by itself.
    numbers[black_box(3)] as i32
}

fn u16_at(bytes: &[u8], at: usize) -> usize {
    u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    let mut value = [0u8; 8];
    value.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(value)
}

/// Writes copies of this program's own file that are damaged, each in
/// another way, and one that asks for a newer system than there is, for the
/// loader to refuse.
fn damaged(folder: &str) -> i32 {
    // Where things stand in an executable: the table of its parts in the
    // header, and in each entry of the table its kind, its rights, its
    // place in the file and its address.
    const TABLE_AT: usize = 0x20;
    const ENTRY_BYTES: usize = 0x36;
    const ENTRIES: usize = 0x38;
    const KIND: usize = 0;
    const RIGHTS: usize = 4;
    const PLACE: usize = 8;
    const ADDRESS: usize = 16;
    const LOADED: u32 = 1;
    const LEFT_TO_DO: u32 = 2;
    const NOTE: u32 = 4;
    const MAY_RUN: u32 = 1;
    const MAY_WRITE: u32 = 2;

    let file = match fs::read(env::path()) {
        Ok(file) if file.len() >= 64 => file,
        Ok(_) => {
            println!("faults: {} is too short to be me", env::path());
            return 1;
        }
        Err(error) => {
            println!("faults: {}: {}", env::path(), fs::describe(error));
            return 1;
        }
    };
    let table = u64_at(&file, TABLE_AT) as usize;
    let entry_bytes = u16_at(&file, ENTRY_BYTES);
    let entries = u16_at(&file, ENTRIES);
    let entry = |index: usize| table + index * entry_bytes;
    let find = |wanted: fn(u32, u32) -> bool| {
        (0..entries).map(entry).find(|&at| wanted(u32_at(&file, at + KIND), u32_at(&file, at + RIGHTS)))
    };
    let (Some(code), Some(note), Some(left_to_do)) = (
        find(|kind, rights| kind == LOADED && rights & MAY_RUN != 0),
        find(|kind, _| kind == NOTE),
        find(|kind, _| kind == LEFT_TO_DO),
    ) else {
        println!("faults: I do not find my own code, my own note and what my linker has left to do in {}", env::path());
        return 1;
    };

    let mut cut = file.clone();
    cut.truncate(file.len() / 2);
    let mut outside = file.clone();
    outside[code + ADDRESS..code + ADDRESS + 8].copy_from_slice(&(KERNEL_HIGH as u64).to_le_bytes());
    let mut both = file.clone();
    let rights = u32_at(&file, code + RIGHTS) | MAY_WRITE;
    both[code + RIGHTS..code + RIGHTS + 4].copy_from_slice(&rights.to_le_bytes());
    let mut no_note = file.clone();
    no_note[note + KIND..note + KIND + 4].copy_from_slice(&0u32.to_le_bytes());
    // The first line of the note names the version of the system calls the
    // program was built against. Nines in its place are a later one, and
    // take no more room.
    let mut newer = file.clone();
    let words = &mut newer[u64_at(&file, note + PLACE) as usize..];
    let version = b"abi = ";
    let Some(at) = words.windows(version.len()).position(|part| part == version) else {
        println!("faults: my note does not say what I was built against");
        return 1;
    };
    words[at + version.len()..].iter_mut().take_while(|digit| digit.is_ascii_digit()).for_each(|digit| *digit = b'9');

    // What the linker has left to do is a list of tags, each with a number behind it. One of
    // them says where the list is of the addresses that have to be put right, which begins with
    // the place of the first one; another one says nothing, and could name a library.
    const TAG_LIST: u64 = 36;
    const TAG_NOTHING: u64 = 21;
    const TAG_LIBRARY: u64 = 1;
    let tags = u64_at(&file, left_to_do + PLACE) as usize;
    let tag = |wanted: u64| (tags..file.len()).step_by(16).take_while(|&at| u64_at(&file, at) != 0).find(|&at| u64_at(&file, at) == wanted);
    let (Some(list), Some(nothing)) = (tag(TAG_LIST), tag(TAG_NOTHING)) else {
        println!("faults: I do not find where my addresses are in {}", env::path());
        return 1;
    };
    // The list is in the first part of the program, which begins with the file itself.
    let list = u64_at(&file, list + 8) as usize;
    let mut address = file.clone();
    address[list..list + 8].copy_from_slice(&u64_at(&file, code + ADDRESS).to_le_bytes());
    let mut library = file.clone();
    library[nothing..nothing + 8].copy_from_slice(&TAG_LIBRARY.to_le_bytes());

    let copies: [(&str, &str, &[u8]); 7] = [
        ("cut.app", "the first half of the file", &cut),
        ("outside.app", "its code is to be loaded into the kernel's memory", &outside),
        ("both.app", "its code may be written to as well as run", &both),
        ("nonote.app", "nothing in it says that it is a DuffOS program", &no_note),
        ("newer.app", "it was built against system calls that are not there yet", &newer),
        ("address.app", "an address in it is to be put right where its code is", &address),
        ("library.app", "it is to be loaded with a library", &library),
    ];
    let mut code = 0;
    for (name, what, bytes) in copies {
        let path = format!("{}/{name}", folder.trim_end_matches('/'));
        match fs::write(&path, bytes) {
            Ok(()) => println!("faults: wrote {path} ({} bytes): {what}", bytes.len()),
            Err(error) => {
                println!("faults: {path}: {}", fs::describe(error));
                code = 1;
            }
        }
    }
    code
}

/// The package the wrong ones are made of: a good one, which the system
/// carries as a sample.
const GOOD_PACKAGE: &str = "/samples/clock-2.2.0.duff";
/// The length of the file that makes a package take a while to install.
const LONG_BYTES: usize = 8 * 1024 * 1024;

/// Writes packages into a folder that are wrong, each in another way and
/// right in every other, and one that is good and long.
fn packages(folder: &str) -> i32 {
    let good = match fs::read(GOOD_PACKAGE) {
        Ok(good) => good,
        Err(error) => {
            println!("faults: {GOOD_PACKAGE}: {}", fs::describe(error));
            return 1;
        }
    };
    let read = |offset: u64, into: &mut [u8]| {
        let found = usize::try_from(offset).ok().and_then(|start| good.get(start..start.checked_add(into.len())?));
        found.is_some_and(|bytes| {
            into.copy_from_slice(bytes);
            true
        })
    };
    let head = match duffos_pack::read_head(good.len() as u64, read) {
        Ok(head) => head,
        Err(error) => {
            println!("faults: {GOOD_PACKAGE} cannot be used: {error}");
            return 1;
        }
    };
    let program = head.program();
    let (start, length) = (program.offset as usize, program.size as usize);
    let code = &good[start..start + length];
    let description = duffos_pack::description_text(&head.description);

    // A byte of the program is another one than its maker packed.
    let mut changed = good.clone();
    changed[start + length / 2] ^= 0x01;
    // A file that would land outside the folder of the program. Its sum
    // is right, and so is the sum of the head: only its name is wrong.
    let planted = b"This file was to land outside the folder of its program.\n";
    let mut escapes = duffos_pack::head(
        &description,
        &[
            (program.name.as_str(), program.size, program.sum),
            ("../../Home/planted.txt", planted.len() as u64, Sha256::of(planted)),
        ],
    );
    escapes.extend_from_slice(code);
    escapes.extend_from_slice(planted);
    // The package says another name than the program in it.
    let other = Description {
        name: "Watch".into(),
        ..head.description.clone()
    };
    let renamed = duffos_pack::build(&other, &[(program.name.as_str(), code)]).unwrap_or_default();
    // A good package with a long file in it: installing it takes a while. It
    // has everything the good one has, its texts in other languages too.
    let long: Vec<u8> = (0..LONG_BYTES).map(|index| (index % 251) as u8).collect();
    let bytes_of = |file: &duffos_pack::File| &good[file.offset as usize..][..file.size as usize];
    let mut files: Vec<(&str, &[u8])> = head.files.iter().map(|file| (file.name.as_str(), bytes_of(file))).collect();
    files.insert(1, ("long.bin", &long));
    let long = duffos_pack::build(&head.description, &files).unwrap_or_default();

    let copies: [(&str, &str, &[u8]); 6] = [
        ("changed.duff", "a byte of its program is another one", &changed),
        ("escapes.duff", "a file in it is named ../../Home/planted.txt", &escapes),
        ("cut.duff", "the first half of a package", &good[..good.len() / 2]),
        ("words.duff", "a text with the name of a package", b"These are words, whatever the name says.\n"),
        ("renamed.duff", "it calls its program Watch, and the program calls itself something else", &renamed),
        ("long.duff", "a good package with a file of 8 MiB in it", &long),
    ];
    let mut code = 0;
    for (name, what, bytes) in copies {
        let path = format!("{}/{name}", folder.trim_end_matches('/'));
        if bytes.is_empty() {
            println!("faults: {path} could not be made");
            code = 1;
            continue;
        }
        match fs::write(&path, bytes) {
            Ok(()) => println!("faults: wrote {path} ({} bytes): {what}", bytes.len()),
            Err(error) => {
                println!("faults: {path}: {}", fs::describe(error));
                code = 1;
            }
        }
    }
    code
}

/// Writes a file that is so long that only `leave` KiB of the volume stay
/// free.
fn fill(file: &str, leave: &str) -> i32 {
    /// Bytes that are written at a time.
    const PIECE: u64 = 4 * 1024 * 1024;
    /// The last of them come by themselves.
    const LAST: u64 = 512 * 1024;
    let Ok(leave) = leave.parse::<u64>() else {
        println!("faults: \"{leave}\" is not a number of KiB");
        return 2;
    };
    let piece = vec![0xA5u8; PIECE as usize];
    let mut written = 0u64;
    loop {
        // Asked before each piece, because the system writes to the volume as
        // well: its log, for one, which leaves the last megabyte to others.
        let volume = match fs::volume() {
            Ok(volume) => volume,
            Err(error) => {
                println!("faults: the volume does not say how much room it has: {}", fs::describe(error));
                return 1;
            }
        };
        let left = match volume.free_bytes.checked_sub(leave.saturating_mul(1024)) {
            // The file takes whole pieces of the volume.
            Some(left) => left - left % u64::from(volume.cluster_bytes.max(1)),
            None if written == 0 => {
                println!("faults: only {} KiB of the volume are free", volume.free_bytes / 1024);
                return 1;
            }
            None => 0,
        };
        let count = match left {
            0 => {
                println!("faults: wrote {file} ({} KiB); {} KiB of the volume are free", written / 1024, volume.free_bytes / 1024);
                return 0;
            }
            1..=LAST => left,
            _ => (left - LAST).min(PIECE),
        };
        let bytes = &piece[..count as usize];
        let result = if written == 0 { fs::write(file, bytes) } else { fs::append(file, bytes) };
        if let Err(error) = result {
            println!("faults: {file}: {} (after {} KiB)", fs::describe(error), written / 1024);
            return 1;
        }
        written += count;
    }
}

fn main() -> i32 {
    let arguments: Vec<&str> = env::arguments().collect();
    match arguments.as_slice() {
        ["damaged", folder] => damaged(folder),
        ["packages", folder] => packages(folder),
        ["fill", file, leave] => fill(file, leave),
        // A place that somebody else knows.
        ["read-kernel", address] => address.parse().map_or(2, read_kernel_at),
        // For so many seconds.
        ["registers", seconds] => general::keep_for(seconds),
        // So many kilobytes, and not everything.
        ["hold", kilobytes] => kilobytes.parse().map_or(2, hold::holds),
        ["reach", path] => reach::everything(given::path_in(path)),
        ["files", folder] => handles::in_every_way_in(folder),
        ["files", "keeps", path] => handles::keeps(path),
        // The copies that `files` starts.
        ["files", "other", path, number] => handles::other(path, number),
        ["files", "writes", path] => handles::writes_on(path),
        // The copies that `pipes` starts.
        ["pipes", "says", "another"] => pipes::another_says(),
        ["pipes", what] => pipes::one_of_them(what),
        ["asks", seconds] => pipes::asks_for(seconds),
        ["given", files @ ..] => given::look_at_all(files),
        ["makes", folder] => given::makes_a_folder(folder),
        ["with", words @ ..] => given::starts_with(words),
        ["choose", what] => given::lets_choose(what, ""),
        ["choose", what, folder] => given::lets_choose(what, folder),
        ["prompt", commands] => permissions::has_the_prompt_do(commands),
        ["together", file, programs @ ..] => permissions::starts_together(file, programs),
        ["too-early", file, program] => permissions::ends_too_early(file, program),
        ["reads-again", file] => permissions::reads_on(given::path_in(file)),
        ["pattern", mib, rounds] => pattern::fills_and_checks(mib, rounds),
        ["again", what, times] => again::does(what, times),
        ["leaves", path, times] => again::leaves(path, times),
        ["long", kilobytes, times, sign] => again::hands_over(kilobytes, times, sign),
        ["wide", path] => again::is_wide(path),
        ["hands-on", files @ ..] => again::hands_on(files),
        // The copy that this starts.
        ["uses", files @ ..] => again::uses(files),
        ["named", path] => permissions::write_named(path),
        // The copy that `vector` starts.
        ["vector", "other"] => registers::keep_others(),
        // One of those that `places` starts.
        ["places", "say"] => places::say(),
        // Those that `shared` starts, and one that a scenario does.
        ["shared", "copy", how] => shared::copy(how),
        ["shared", "leave"] => shared::leave(),
        ["shared", "alone"] => shared::alone(),
        ["library", "older", path] => libraries::write_older(path),
        ["library", how] => libraries::copy(how),
        [name] => match MODES.iter().find(|(mode, _, _)| mode == name) {
            Some((_, what, run)) => {
                println!("faults: this program {what}.");
                run()
            }
            None => {
                println!("faults: there is no mode \"{name}\" (start me without a word for the list)");
                2
            }
        },
        _ => {
            println!("A program that does what a program may not do. Start it with one of:");
            for (mode, what, _) in MODES {
                println!("  {mode:<13} {what}");
            }
            println!("  {:<13} writes damaged copies of its own file into a folder", "damaged <dir>");
            println!("  {:<13} writes packages that are wrong into a folder", "packages <dir>");
            println!("  {:<13} writes a file that leaves n KiB of the volume free", "fill <file> <n>");
            println!("  {:<13} tries every way to a file that is not its to use", "reach <file>");
            println!("  {:<13} the same as files, in another folder than /tmp", "files <dir>");
            println!("  {:<13} keeps n KiB of memory until somebody ends it", "hold <n>");
            println!("  {:<13} has the prompt run these words as a command", "prompt <words>");
            println!("  together <file> <program>...   starts these programs at once, each with the file");
            println!("  too-early <file> <program>     starts the program so, and ends it after a while");
            println!("  reads-again <file>             reads it until it is ended, and says when it may not");
            println!("  files keeps <file>             the same with a file that stays open");
            println!("  {:<13} fills memory with numbers, and looks n times whether they stay", "pattern <MiB> <n>");
            println!("  again <what> <n>               does what has a line in the log n times: windows, programs, failures, open, files, refusals, refused");
            println!("  leaves <file> <n>              opens it n times so that it goes when it is closed, also where nothing can be written");
            println!("  long <KiB> <n> <sign>          hands so much over n times, once there is something at the sign");
            println!("  wide <file>                    makes a copy of itself there whose note names a window of 2000x1200");
            println!("  hands-on <file>...             has a copy of itself ask about the first of these files until it is there");
            println!("  {:<13} asks you for names, for n seconds at the most", "asks <n>");
            println!("  {:<13} waits behind a window: press Ctrl+C there, once more, and close it", "pipes window");
            println!("  given <file>...                says what it may do with these files");
            println!("  makes <folder>                 makes the folder and a file in it, and says what it may do with both");
            println!("  with <program> <words>...      starts the program so, and says what that says");
            println!("  choose open|save|folder        lets you choose something, and says what it may do with it");
            if arguments.is_empty() { 0 } else { 2 }
        }
    }
}
