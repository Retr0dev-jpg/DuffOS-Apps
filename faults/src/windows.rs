//! What a program can ask of windows that there cannot be, or that are not its own. This program
//! has none from its start: the first one that it opens becomes its main window.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use duffos_sdk::abi::{Error, FOREVER, WindowSpec, call, clipboard, event, window as limits};
use duffos_sdk::clipboard::files as files_on_the_clipboard;
use duffos_sdk::{env, fs, println, process, sys, thread, time};

use crate::{KERNEL_HIGH, endless, refused};

/// An address of the kernel, as a call takes one.
const KERNEL: u64 = KERNEL_HIGH as u64;
/// The bytes of an event.
const EVENT_BYTES: usize = 24;
/// The first number of an event that says who has the keyboard: this window if the second one is 1.
const FOCUS: u32 = 8;
/// What a small window of these tests is like.
const SMALL: WindowSpec =
    WindowSpec { title: 0, title_len: 0, flags: 0, width: 200, height: 100, min_width: 0, min_height: 0 };

/// The number for a call about the window `window`.
const fn about(call: u64, window: u32) -> u64 {
    call | (window as u64) << 32
}

/// Opens a window. Returns its number.
fn open(spec: &WindowSpec) -> Result<u32, Error> {
    let arguments = [core::ptr::from_ref(spec) as u64, size_of::<WindowSpec>() as u64, 0, 0, 0, 0];
    // SAFETY: the kernel only reads the record, and the title it names.
    unsafe { sys::ask(call::WINDOW_OPEN, arguments) }.map(|number| number as u32)
}

fn close(window: u32) -> Result<u64, Error> {
    sys::ask_plain(about(call::WINDOW_CLOSE, window), [0; 6])
}

/// Opens a few windows for a program that is about to hand numbers to every call. Returns the
/// number of the last one.
pub fn open_some() -> u64 {
    (0..3).fold(0, |last, _| open(&SMALL).unwrap_or(last)).into()
}

/// Opens as many windows as it gets, says how many those were, and stays until it is ended.
pub fn opens_as_many_as_it_gets() -> i32 {
    let mut windows = 0;
    let refusal = loop {
        match open(&SMALL) {
            Ok(_) => windows += 1,
            Err(error) => break error,
        }
    };
    println!("{windows} windows, then: {}", refusal.message());
    while time::sleep_ms(1000).is_ok() {}
    0
}

/// Computes without a pause, with a main window, another one and a tool: whichever of them the
/// user works in, the program is the one in front.
pub fn computes_with_windows() -> i32 {
    let tool = WindowSpec { flags: limits::OPEN_TOOL, ..SMALL };
    if [SMALL, SMALL, tool].iter().any(|spec| open(spec).is_err()) {
        println!("faults: A WINDOW THAT CAN BE WAS REFUSED.");
        return 3;
    }
    endless()
}

/// Opens a window, draws into it and closes it, again and again until it is ended: each comes to the
/// front, and wants to have the keyboard.
pub fn opens_and_closes() -> i32 {
    if open(&SMALL).is_err() {
        println!("faults: A WINDOW THAT CAN BE WAS REFUSED.");
        return 3;
    }
    println!("faults: from here on a window comes and goes.");
    let picture = [0x00FF_0000u32; 200 * 4];
    loop {
        if let Ok(window) = open(&SMALL) {
            // SAFETY: the kernel only reads the picture.
            let _ = unsafe { sys::ask(about(call::WINDOW_DRAW, window), [picture.as_ptr() as u64, 200, 0, 0, 200, 4]) };
            let _ = close(window);
        }
    }
}

/// Opens a window and closes it again. Returns whether both was done.
pub fn opens_and_closes_one() -> bool {
    // The first one is the main window of the program, and stays as long as it runs.
    static HAS_MAIN: AtomicBool = AtomicBool::new(false);
    if !HAS_MAIN.swap(true, Ordering::Relaxed) && open(&SMALL).is_err() {
        return false;
    }
    loop {
        match open(&SMALL) {
            Ok(window) => return close(window).is_ok(),
            // The desktop still has the ones before.
            Err(Error::TooManyWindows) if time::sleep_ms(5).is_ok() => {}
            Err(_) => return false,
        }
    }
}

/// Waits for what happens next to a window. Returns the numbers of the event.
fn next_event(window: u32) -> Result<[u32; EVENT_BYTES / 4], Error> {
    let mut record = [0u32; EVENT_BYTES / 4];
    // SAFETY: the kernel writes one event to the address, which is that of the record.
    let answer =
        unsafe { sys::ask(about(call::WINDOW_EVENT, window), [record.as_mut_ptr() as u64, FOREVER, 0, 0, 0, 0]) };
    answer.map(|_| record)
}

/// Opens a window, and as soon as that has the keyboard, puts files on the clipboard, one after the other:
/// one that everybody may read, the same to be moved away, one of the user, and one that whoever pastes it
/// would look for in a folder of his own. Says what came of each.
pub fn hands_files_on() -> i32 {
    const GUIDE: &str = "/docs/programs.txt";
    let ways = [
        ("a file for everybody", GUIDE, clipboard::FILES_COPIED),
        ("the same, to be moved", GUIDE, clipboard::FILES_CUT),
        ("a file of the user", "/Home/Documents/Welcome.txt", clipboard::FILES_COPIED),
        ("a file without a folder", "Documents/Welcome.txt", clipboard::FILES_COPIED),
    ];
    let Ok(window) = open(&SMALL) else {
        println!("faults: A WINDOW THAT CAN BE WAS REFUSED.");
        return 3;
    };
    loop {
        match next_event(window) {
            Ok([FOCUS, 1, ..]) => break,
            Ok(_) => {}
            Err(_) => return 3,
        }
    }
    for (what, path, kind) in ways {
        let bytes = [path.as_bytes(), &[0]].concat();
        let (at, length) = sys::span(&bytes);
        // SAFETY: the kernel only reads the path.
        let answer = unsafe { sys::ask(call::CLIPBOARD_WRITE, [kind, at, length, 0, 0, 0]) };
        println!("faults: handing on {what}: {}", answer.map_or_else(Error::message, |_| "done"));
    }
    0
}

/// Opens a window, and reads the first of the files that lie on the clipboard: as soon as it has the keyboard, and
/// after each key. Until the user has pasted them they are none of its business. Says how it was each time.
pub fn takes_before_it_is_pasted() -> i32 {
    /// What an event of a key begins with.
    const KEY: u32 = 1;

    let Ok(window) = open(&SMALL) else {
        println!("faults: A WINDOW THAT CAN BE WAS REFUSED.");
        return 3;
    };
    while let Ok([what, about_it, ..]) = next_event(window) {
        let when = match (what, about_it) {
            (FOCUS, 1) => "nobody has pasted",
            (KEY, _) => "a key",
            _ => continue,
        };
        let file = files_on_the_clipboard().and_then(|(paths, _)| paths.into_iter().next());
        let Some(file) = file else {
            println!("faults: there is no file on the clipboard");
            return 3;
        };
        let answer = fs::read(&file).map(drop);
        println!("faults: {when}, and {file} on the clipboard: {}", answer.map_or_else(Error::message, |()| "I could read it"));
        if answer.is_ok() {
            return 0;
        }
    }
    3
}

/// Opens a window, and as soon as something else has the keyboard, asks for a menu and to be brought
/// to the front. Says what became of the menu, and when its window has the keyboard again, how many
/// keys and movements of the mouse it was told of in between.
pub fn asks_from_behind() -> i32 {
    /// What an event is, as the crate `duffos-gfx` writes it: the first of its numbers.
    const KEYS_AND_MOUSE: [u32; 5] = [1, 2, 3, 4, 6];
    const MENU: u32 = 9;
    /// A menu with one item, which has the number 1 and is called "X".
    const ITEMS: [u8; 7] = [1, 0, 1, 0, 1, b'X', 0];

    let Ok(window) = open(&SMALL) else {
        println!("faults: A WINDOW THAT CAN BE WAS REFUSED.");
        return 3;
    };
    let mut told = None;
    while let Ok([what, about_it, ..]) = next_event(window) {
        match (what, about_it, &mut told) {
            (FOCUS, 0, None) => {
                told = Some(0);
                // SAFETY: the kernel only reads the items.
                let asked = unsafe {
                    sys::ask(about(call::WINDOW_MENU, window), [0, 0, ITEMS.as_ptr() as u64, ITEMS.len() as u64, 0, 0])
                };
                if asked.is_err() || sys::ask_plain(call::WINDOW_RAISE, [window.into(), 0, 0, 0, 0, 0]).is_err() {
                    println!("faults: WHAT CAN BE ASKED FROM BEHIND WAS REFUSED.");
                    return 3;
                }
            }
            (MENU, 0, _) => println!("faults: nothing was chosen in my menu."),
            (MENU, ..) => println!("faults: something was chosen in my menu."),
            (FOCUS, 1, Some(told)) => {
                println!("faults: I have the keyboard again, and was told of {told} keys and movements.");
                return 0;
            }
            (what, _, Some(told)) if KEYS_AND_MOUSE.contains(&what) => *told += 1,
            _ => {}
        }
    }
    3
}

/// Ends while its windows are open, and while its threads wait for what happens to them, draw
/// into them, and open and close others.
pub fn ends_with_windows() -> i32 {
    static WAITING: AtomicU32 = AtomicU32::new(0);
    let window = open_some() as u32;
    let waits = |call: u64| {
        let mut record = [0u8; EVENT_BYTES];
        let (at, _) = sys::span_mut(&mut record);
        WAITING.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the kernel writes one event to the address, which is that of the record.
        while unsafe { sys::ask(call, [at, FOREVER, 0, 0, 0, 0]) }.is_ok() {}
    };
    let draws = move || {
        let picture = [0u32; 64 * 4];
        WAITING.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the kernel only reads the picture.
        while unsafe { sys::ask(about(call::WINDOW_DRAW, window), [picture.as_ptr() as u64, 64, 0, 0, 64, 4]) }.is_ok() {}
    };
    let opens = || {
        WAITING.fetch_add(1, Ordering::Relaxed);
        while matches!(open(&SMALL).and_then(close), Ok(_) | Err(Error::TooManyWindows)) {}
    };
    let threads = [
        thread::spawn("waits for any", move || waits(call::WINDOW_EVENT_ANY)),
        thread::spawn("waits for one", move || waits(about(call::WINDOW_EVENT, window))),
        thread::spawn("draws", draws),
        thread::spawn("opens", opens),
    ];
    if window == 0 || threads.iter().any(Result::is_err) {
        println!("faults: THERE IS NO WINDOW OR NO THREAD FOR ME.");
        return 3;
    }
    while (WAITING.load(Ordering::Relaxed) as usize) < threads.len() {
        time::yield_now();
    }
    0
}

/// Every call about a window, with arguments that would be right.
fn is_no_window(what: &str, window: u32) -> bool {
    let mut event = [0u8; EVENT_BYTES];
    let (at, _) = sys::span_mut(&mut event);
    let calls = [
        ("asking about", call::WINDOW_INFO, [at, 0, 0, 0, 0, 0]),
        ("naming", call::WINDOW_SET_TITLE, [at, 0, 0, 0, 0, 0]),
        ("changing", call::WINDOW_SET, [limits::UNSAVED, 0, 0, 0, 0, 0]),
        ("waiting for an event of", call::WINDOW_EVENT, [at, 0, 0, 0, 0, 0]),
        ("drawing into", call::WINDOW_DRAW, [at, 1, 0, 0, 1, 1]),
        ("drawing a part of", call::WINDOW_DRAW_PART, [at, 0, 0, 1, 1, 0]),
        ("a menu for", call::WINDOW_MENU, [0, 0, at, 0, 0, 0]),
        ("looking for Ctrl+C in", call::WINDOW_INTERRUPT, [0; 6]),
        ("carrying something from", call::DRAG_BEGIN, [2, at, 8, 0, at, 0]),
        ("reading what is carried over", call::DRAG_READ, [at, 8, 0, 0, 0, 0]),
        ("posting to", call::WINDOW_POST, [1, 0, 0, 0, 0, 0]),
        ("closing", call::WINDOW_CLOSE, [0; 6]),
    ];
    let mut all = true;
    for (does, call, arguments) in calls {
        all &= refused(&format!("{does} {what}"), about(call, window), arguments, Error::NoWindow);
    }
    all
}

/// Windows that cannot be.
fn wrong_windows() -> bool {
    let no_text = [0xFFu8; 4];
    let wrong = [
        ("a window of no size", WindowSpec { width: 0, height: 0, ..SMALL }, Error::BadArgument),
        ("a window with one side", WindowSpec { height: 0, ..SMALL }, Error::BadArgument),
        ("a window as wide as no screen", WindowSpec { width: 1 << 20, ..SMALL }, Error::BadArgument),
        ("a window that must be higher than any screen", WindowSpec { min_width: 1, min_height: u32::MAX, ..SMALL }, Error::BadArgument),
        ("a window with a flag that does not exist", WindowSpec { flags: 1 << 31, ..SMALL }, Error::BadArgument),
        ("a tool of a window that is not there", WindowSpec { flags: limits::OPEN_TOOL, ..SMALL }, Error::BadArgument),
        ("a window with a title in the kernel", WindowSpec { title: KERNEL, title_len: 8, ..SMALL }, Error::BadAddress),
        (
            "a window with a title that is no text",
            WindowSpec { title: no_text.as_ptr() as u64, title_len: 4, ..SMALL },
            Error::BadText,
        ),
        ("a window with a title of a gigabyte", WindowSpec { title: KERNEL, title_len: 1 << 30, ..SMALL }, Error::BadArgument),
    ];
    let spec_len = size_of::<WindowSpec>() as u64;
    let mut all = true;
    for (what, spec, expected) in &wrong {
        all &= refused(what, call::WINDOW_OPEN, [core::ptr::from_ref(spec) as u64, spec_len, 0, 0, 0, 0], *expected);
    }
    let good = core::ptr::from_ref(&SMALL) as u64;
    all &= refused("a window as the kernel says", call::WINDOW_OPEN, [KERNEL, spec_len, 0, 0, 0, 0], Error::BadAddress);
    all &= refused("a window with half a record", call::WINDOW_OPEN, [good, spec_len / 2, 0, 0, 0, 0], Error::BadArgument);
    all &= refused("a window with more than there is", call::WINDOW_OPEN, [good, spec_len, 1, 0, 0, 0], Error::BadArgument);
    all
}

fn post(window: u32, value: u64) -> Result<u64, Error> {
    sys::ask_plain(about(call::WINDOW_POST, window), [value, 0, 0, 0, 0, 0])
}

/// The value in an event, if somebody has posted it.
fn value_in(record: &[u32; EVENT_BYTES / 4]) -> Option<u64> {
    (record[0] == event::POSTED).then(|| u64::from(record[5]) << 32 | u64::from(record[1]))
}

/// Takes the events that wait in a window, and returns the values among them that were posted.
fn posted(window: u32) -> Vec<u64> {
    let mut values = Vec::new();
    loop {
        let mut record = [0u32; EVENT_BYTES / 4];
        // SAFETY: the kernel writes one event to the address, which is that of the record.
        let answer = unsafe { sys::ask(about(call::WINDOW_EVENT, window), [record.as_mut_ptr() as u64, 0, 0, 0, 0, 0]) };
        if answer.is_err() {
            return values;
        }
        values.extend(value_in(&record));
    }
}

/// Posts more values to a window than can wait there. None is to get lost, and none to change.
fn posts_too_much(window: u32) -> bool {
    let value = |index: usize| u64::MAX - (index as u64 * 0x1_0001_0001);
    let mut taken = 0;
    let refusal = loop {
        match post(window, value(taken)) {
            Ok(_) => taken += 1,
            Err(error) => break error,
        }
        if taken > 1000 {
            println!("faults: THE SYSTEM KEEPS WHATEVER I POST.");
            return false;
        }
    };
    let came = posted(window);
    let all_came = came.iter().copied().eq((0..taken).map(value));
    println!(
        "faults: {taken} values posted, then: refused ({}); {}.",
        refusal.message(),
        if all_came { "all of them came, each as it was" } else { "THEY DID NOT COME AS THEY WERE" }
    );
    refusal == Error::Busy && taken == limits::MAX_POSTED && all_came
}

/// How long threads open and close windows at the same time.
const FOR_MS: u64 = 2000;

/// Threads that open windows, draw into them, post to them and close them, all at the same time,
/// while others use windows whose numbers may have gone, and close such as may be there next. No
/// window is to stay. What is posted to one of these windows goes with it, so that the number of
/// events says nothing; what one thread posts to the main window all the while has to come.
/// Returns whether nothing went wrong.
fn all_at_once(main: u32) -> bool {
    static ENDS: AtomicBool = AtomicBool::new(false);
    /// The number of a window that was there a moment ago.
    static LAST: AtomicU32 = AtomicU32::new(0);
    static OPENED: AtomicU32 = AtomicU32::new(0);
    static EVENTS: AtomicU32 = AtomicU32::new(0);
    static GUESSED: AtomicU32 = AtomicU32::new(0);
    /// How many values the main window was sent, and how many of them have come.
    static POSTED: AtomicU32 = AtomicU32::new(0);
    static CAME: AtomicU32 = AtomicU32::new(0);
    /// The value that ends a thread that waits.
    const ENOUGH: u64 = 0;
    static WRONG: AtomicU32 = AtomicU32::new(0);
    // The first of the windows that were closed before this.
    LAST.store(main + 1, Ordering::Relaxed);
    let opens = || {
        let picture = [0u32; 64 * 4];
        while !ENDS.load(Ordering::Relaxed) {
            match open(&SMALL) {
                Ok(window) => {
                    OPENED.fetch_add(1, Ordering::Relaxed);
                    LAST.store(window, Ordering::Relaxed);
                    let draws = [picture.as_ptr() as u64, 64, 0, 0, 64, 4];
                    // SAFETY: the kernel only reads the picture.
                    let drawn = unsafe { sys::ask(about(call::WINDOW_DRAW, window), draws) };
                    // Somebody else may have closed it.
                    let fine = |answer| matches!(answer, Ok(_) | Err(Error::NoWindow));
                    if !fine(drawn) || !fine(close(window)) {
                        WRONG.fetch_add(1, Ordering::Relaxed);
                    }
                }
                // The others have as many as there can be. Or the pictures of those that were just
                // closed are still there.
                Err(Error::TooManyWindows | Error::NoMemory) => time::yield_now(),
                Err(_) => {
                    WRONG.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    };
    let uses = || {
        while !ENDS.load(Ordering::Relaxed) {
            let window = LAST.load(Ordering::Relaxed);
            for (call, arguments) in [
                (call::WINDOW_POST, [7, 0, 0, 0, 0, 0]),
                (call::WINDOW_SET, [limits::UNSAVED, 1, 0, 0, 0, 0]),
                (call::WINDOW_INTERRUPT, [0; 6]),
            ] {
                match sys::ask_plain(about(call, window), arguments) {
                    Ok(_) | Err(Error::NoWindow | Error::Busy) => {}
                    Err(_) => {
                        WRONG.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    };
    let guesses = || {
        while !ENDS.load(Ordering::Relaxed) {
            let last = LAST.load(Ordering::Relaxed);
            let closed = (last + 1..last + 4).filter(|window| close(*window).is_ok()).count();
            GUESSED.fetch_add(closed as u32, Ordering::Relaxed);
        }
    };
    // One value after the other: the next one when the last one has come, so that a thread has to
    // be woken for each.
    let posts = move || {
        while !ENDS.load(Ordering::Relaxed) {
            let value = POSTED.fetch_add(1, Ordering::Relaxed) + 1;
            if post(main, value.into()).is_err() {
                WRONG.fetch_add(1, Ordering::Relaxed);
            }
            while CAME.load(Ordering::Relaxed) < value && !ENDS.load(Ordering::Relaxed) {
                time::yield_now();
            }
        }
    };
    let waits = move || {
        loop {
            let mut record = [0u32; EVENT_BYTES / 4];
            let arguments = [record.as_mut_ptr() as u64, FOREVER, 0, 0, 0, 0];
            // SAFETY: the kernel writes one event to the address, which is that of the record.
            let answer = unsafe { sys::ask(call::WINDOW_EVENT_ANY, arguments) };
            match (answer, value_in(&record)) {
                (Ok(window), Some(ENOUGH)) if window == main.into() => return,
                (Ok(window), Some(value)) if window == main.into() => {
                    if value != u64::from(CAME.fetch_add(1, Ordering::Relaxed)) + 1 {
                        WRONG.fetch_add(1, Ordering::Relaxed);
                    }
                }
                (Ok(_), _) => {
                    EVENTS.fetch_add(1, Ordering::Relaxed);
                }
                (Err(_), _) => {
                    WRONG.fetch_add(1, Ordering::Relaxed);
                    return;
                }
            }
        }
    };
    let waiting = [thread::spawn("waits", waits), thread::spawn("waits", waits)];
    let waiting: Vec<_> = waiting.into_iter().flatten().collect();
    let busy: Vec<_> = [
        thread::spawn("opens", opens),
        thread::spawn("opens", opens),
        thread::spawn("opens", opens),
        thread::spawn("uses", uses),
        thread::spawn("guesses", guesses),
        thread::spawn("posts", posts),
    ]
    .into_iter()
    .flatten()
    .collect();
    let started = busy.len() + waiting.len();
    let _ = time::sleep_ms(FOR_MS);
    ENDS.store(true, Ordering::Relaxed);
    busy.into_iter().for_each(|thread| thread.join());
    let told = waiting.iter().all(|_| post(main, ENOUGH).is_ok());
    waiting.into_iter().for_each(|thread| thread.join());
    let wrong = WRONG.load(Ordering::Relaxed);
    println!(
        "faults: {started} threads opened and closed {} windows ({} of them by a guess) and took {} events; {wrong} calls had another answer.",
        OPENED.load(Ordering::Relaxed),
        GUESSED.load(Ordering::Relaxed),
        EVENTS.load(Ordering::Relaxed)
    );
    let sent = POSTED.load(Ordering::Relaxed);
    let all_came = sent > 0 && CAME.load(Ordering::Relaxed) == sent;
    println!(
        "faults: {sent} values posted to my main window meanwhile; {}.",
        if all_came { "all of them came, one after the other" } else { "THEY DID NOT ALL COME" }
    );
    // The main window is still there and works.
    let works = post(main, 1).is_ok() && posted(main) == [1];
    started == 8 && wrong == 0 && told && all_came && works && OPENED.load(Ordering::Relaxed) > 20
}

/// Several programs that open as many windows as they get. Returns what they said.
fn from_several_programs() -> Vec<String> {
    let children: Vec<_> = (0..4).filter_map(|_| process::spawn(env::path(), &["many-windows"], true).ok()).collect();
    let mut said = Vec::new();
    for child in &children {
        let mut words = [0; 128];
        // The first line is what every mode begins with.
        let mut text = String::new();
        while text.lines().count() < 2 {
            match child.read_output(&mut words, 10_000) {
                Ok(Some(length)) if length > 0 => text.push_str(core::str::from_utf8(&words[..length]).unwrap_or("?")),
                _ => break,
            }
        }
        said.extend(text.lines().nth(1).map(String::from));
    }
    for child in children {
        let _ = child.kill();
        let _ = child.wait_timeout(5000);
    }
    said
}

/// Asks for windows in ways that cannot be, and uses windows that are not there.
pub fn asks_for_the_impossible() -> i32 {
    let mut all = is_no_window("a window, and I have none", 0);
    let mut record = [0u8; EVENT_BYTES];
    let (at, _) = sys::span_mut(&mut record);
    all &= refused("waiting for an event of any window", call::WINDOW_EVENT_ANY, [at, 0, 0, 0, 0, 0], Error::NoWindow);
    all &= wrong_windows();

    let main = match open(&SMALL) {
        Ok(number) => number,
        Err(error) => {
            println!("faults: A WINDOW THAT CAN BE WAS REFUSED ({}).", error.message());
            return 3;
        }
    };
    // Whose number that is does not matter, only that it is not one of mine. The Desktop and the
    // prompt that has started me came first.
    all &= is_no_window("the window of somebody else", main - 1);
    all &= refused("closing my main window", about(call::WINDOW_CLOSE, main), [0; 6], Error::BadArgument);
    all &= refused("closing it by zero", call::WINDOW_CLOSE, [0; 6], Error::BadArgument);
    all &= refused("a window for a call that is about none", about(call::CLIPBOARD_KIND, main), [0; 6], Error::BadCall);
    all &= refused("a window for opening another one", about(call::WINDOW_OPEN, main), [0; 6], Error::BadCall);
    // With that it could look like the panel in which the system asks for a password.
    all &= refused("the whole screen", about(call::WINDOW_SET, main), [limits::FULL_SCREEN, 1, 0, 0, 0, 0], Error::NotAllowed);
    all &= refused(
        "an event of any window, written into the kernel",
        call::WINDOW_EVENT_ANY,
        [KERNEL, FOREVER, 0, 0, 0, 0],
        Error::BadAddress,
    );

    // As many as there can be.
    let mut windows: Vec<u32> = Vec::new();
    let refusal = loop {
        match open(&SMALL) {
            Ok(number) => windows.push(number),
            Err(error) => break error,
        }
    };
    println!("faults: {} more windows, then: refused ({}).", windows.len(), refusal.message());
    all &= refusal == Error::TooManyWindows && windows.len() + 1 == limits::MAX_WINDOWS;
    // Each has events of its own.
    all &= windows.iter().all(|window| post(*window, (*window).into()).is_ok());
    all &= windows.iter().all(|window| posted(*window) == [u64::from(*window)]);
    let closed = windows.pop().unwrap_or(0);
    all &= close(closed).is_ok() && is_no_window("a window that I have closed", closed);
    all &= posts_too_much(windows[0]) && posts_too_much(main);
    all &= windows.into_iter().all(|window| close(window).is_ok());
    all &= all_at_once(main);

    let said = from_several_programs();
    println!("faults: four programs opened as many as they got: {}.", said.join("; "));
    let count = |said: &String| said.split(' ').next().and_then(|count| count.parse::<usize>().ok()).unwrap_or(0);
    // Each has a main window, and those do not count among the 24 that all of them share.
    all &= said.len() == 4 && said.iter().map(count).sum::<usize>() == 24 + 4;

    println!(
        "faults: {}",
        if all { "every one was refused, and I am still here." } else { "NOT EVERYTHING WENT AS EXPECTED." }
    );
    if all { 0 } else { 3 }
}
