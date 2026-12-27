//! Files that stay open: everything a program can do with one, by itself, with its threads and
//! together with a copy of itself, and what it cannot.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;
use core::panic::Location;
use core::sync::atomic::{AtomicU32, Ordering};

use duffos_sdk::abi::{HandleState, call, handle};
use duffos_sdk::fs::{self, File, Keep, Options, Seek};
use duffos_sdk::process::{self, Child};
use duffos_sdk::time::DateTime;
use duffos_sdk::{Error, env, println, sys, thread, time};

use crate::KERNEL_HIGH;
use crate::given::path_in;

const MIB: usize = 1024 * 1024;

/// Whether something is as it should be; says where it is not.
#[track_caller]
pub fn holds(is_so: bool) -> bool {
    if !is_so {
        println!("faults: NOT AS IT SHOULD BE, LINE {}", Location::caller().line());
    }
    is_so
}

/// All of them, and not only until the first one that is not.
pub fn all<const N: usize>(checks: [bool; N]) -> bool {
    checks.into_iter().all(|is_so| is_so)
}

/// Whether nobody lets this happen, because a file is open, and says who has it open.
fn is_in_use<T>(result: Result<T, Error>) -> bool {
    matches!(result, Err(Error::InUse)) && fs::error_detail() == "Faults"
}

/// A file with these bytes and nothing else, open for reading and writing.
fn with(path: &str, bytes: &[u8]) -> Result<File, Error> {
    let file = File::create(path)?;
    file.write_all(bytes)?;
    file.seek(Seek::Start(0))?;
    Ok(file)
}

/// So many bytes from a place of a file, or as many as there are.
fn at(file: &File, offset: u64, bytes: usize) -> Result<Vec<u8>, Error> {
    let mut found = vec![0; bytes];
    let count = file.read_at(offset, &mut found)?;
    found.truncate(count);
    Ok(found)
}

/// A call about a handle by its number, which may be one that nobody has.
pub fn ask(number: u64, handle: u64, [first, second, third]: [u64; 3]) -> Result<u64, Error> {
    sys::ask_plain(number, [handle, first, second, third, 0, 0])
}

/// The place in the file, which moves with what is read and written, and reading and writing past it.
fn places(folder: &str) -> Result<bool, Error> {
    let path = format!("{folder}/places.txt");
    let file = with(&path, b"0123456789")?;
    let mut three = [0; 3];
    let mut good = all([
        holds(file.read(&mut three)? == 3 && &three == b"012"),
        holds(file.read(&mut three)? == 3 && &three == b"345"),
        holds(at(&file, 7, 9)? == b"789"),
        holds(file.state()?.position == 6),
        holds(file.seek(Seek::Here(-4))? == 2),
        holds(file.seek(Seek::End(-1))? == 9),
        // In front of the start there is nothing, and behind the end nothing yet.
        holds(file.seek(Seek::Here(-10)) == Err(Error::BadArgument)),
        holds(file.state()?.position == 9),
        holds(file.read(&mut three)? == 1 && three[0] == b'9'),
        holds(file.read(&mut three)? == 0),
        holds(file.seek(Seek::End(100))? == 110),
        holds(file.read(&mut three)? == 0),
    ]);
    file.write_all_at(3, b"xyz")?;
    good &= holds(file.state()?.position == 110);
    file.seek(Seek::Start(1))?;
    file.write_all(b"-")?;
    good &= holds(fs::read(&path)? == b"0-2xyz6789");

    // Whoever adds to the end does so wherever the end is by then.
    let adds = Options::new().append().open(&path)?;
    file.write_all_at(10, b"ab")?;
    good &= holds(adds.write(b"cd")? == 2);
    adds.seek(Seek::Start(0))?;
    adds.write_all(b"e")?;
    good &= holds(fs::read(&path)? == b"0-2xyz6789abcde");
    good &= holds(adds.state()?.position == 15);
    // It is one file for both, and another one than any other.
    let other = with(&format!("{folder}/other.txt"), b"")?;
    good &= holds(adds.state()?.number == file.state()?.number);
    good &= holds(other.state()?.number != file.state()?.number && other.state()?.volume == file.state()?.volume);
    drop(other);
    drop((file, adds));
    good &= holds(fs::remove(&path).is_ok() && fs::remove(&format!("{folder}/other.txt")).is_ok());
    Ok(good)
}

/// Longer and shorter, with zeros where nobody has written anything, and the time of the last change.
fn lengths(folder: &str) -> Result<bool, Error> {
    let path = format!("{folder}/lengths.bin");
    let file = with(&path, b"0123456789")?;
    file.write_all_at(100_000, b"end")?;
    let found = at(&file, 0, 200_000)?;
    let mut good = all([
        holds(found.len() == 100_003 && found.starts_with(b"0123456789") && found.ends_with(b"end")),
        holds(found[10..100_000].iter().all(|byte| *byte == 0)),
    ]);
    file.set_len(5)?;
    good &= holds(fs::metadata(&path)?.size == 5);
    // What was cut off does not come back.
    file.set_len(9_000)?;
    let found = at(&file, 0, 10_000)?;
    good &= holds(found.len() == 9_000 && &found[..5] == b"01234" && found[5..].iter().all(|byte| *byte == 0));

    // Much longer, and then what nothing has room for.
    let long = 21 * MIB as u64;
    file.write_all_at(long, b"far")?;
    good &= holds(file.state()?.size == long + 3);
    for place in [9_000, long / 2, long - MIB as u64] {
        good &= holds(at(&file, place, MIB)?.iter().all(|byte| *byte == 0));
    }
    good &= holds(at(&file, long, 9)? == b"far");
    // It was that long before, and is not any more: nobody goes by how long it was.
    file.set_len(2)?;
    file.write_all_at(long, b"again")?;
    good &= holds(file.state()?.size == long + 5 && at(&file, 0, 3)? == b"01\0" && at(&file, long - 1, 9)? == b"\0again");
    good &= holds(matches!(file.set_len(1 << 50), Err(Error::NoSpace | Error::FileTooLarge)));
    good &= holds(file.set_len(u64::MAX) == Err(Error::BadArgument));
    good &= holds(matches!(file.write_at(1 << 50, b"nowhere"), Err(Error::NoSpace | Error::FileTooLarge)));
    good &= holds(file.write_at(u64::MAX - 2, b"nowhere") == Err(Error::BadArgument));
    good &= holds(file.state()?.size == long + 5);
    file.set_len(0)?;
    file.sync()?;
    good &= holds(fs::metadata(&path)?.size == 0);

    let then = DateTime { year: 2001, month: 2, day: 3, hour: 4, minute: 5, second: 6, valid: 1 };
    fs::set_modified(&path, then)?;
    good &= holds(file.state()?.modified == Some(then) && fs::metadata(&path)?.modified == Some(then));
    let never = DateTime { day: 30, ..then };
    good &= holds(fs::set_modified(&path, never) == Err(Error::BadArgument));
    file.write_all(b"now")?;
    good &= holds(fs::metadata(&path)?.modified.is_some_and(|now| now.year > 2020));
    drop(file);
    fs::set_modified(folder, then)?;
    good &= holds(fs::metadata(folder)?.modified == Some(then));

    // Thrown away, and not made twice.
    good &= holds(Options::new().write().create_new().open(&path) == Err(Error::AlreadyExists));
    good &= holds(fs::metadata(&path)?.size == 3);
    drop(Options::new().write().empty().open(&path)?);
    good &= holds(fs::metadata(&path)?.size == 0);
    fs::remove(&path)?;
    good &= holds(Options::new().write().empty().open(&path) == Err(Error::NotFound));
    Ok(good)
}

/// The numbers: the lowest that is free, so many and no more, and nothing behind any other one.
fn numbers(folder: &str) -> Result<bool, Error> {
    let path = format!("{folder}/numbers.txt");
    let first = with(&path, b"0123456789")?;
    let second = File::open(&path)?;
    let mut good = holds(first.handle() == 3 && second.handle() == 4);
    drop(first);
    let first = File::open(&path)?;
    good &= holds(first.handle() == 3);
    let mut many = Vec::new();
    let refused = loop {
        match File::open(&path) {
            Ok(file) => many.push(file),
            Err(error) => break error,
        }
    };
    good &= holds(refused == Error::TooManyOpen && many.len() == handle::MAX_HANDLES as usize - 5);
    drop(many);

    // What nobody has. The place in memory is good, so it is not that.
    let mut room = [0u8; 8];
    let (room_at, room_len) = sys::span_mut(&mut room);
    let nobodys = (5..handle::MAX_HANDLES.into()).chain([64, 65, 1000, 1 << 32, 1 << 63, u64::MAX]);
    for number in nobodys {
        let answers = [
            (call::HANDLE_READ, [room_at, room_len, 0]),
            (call::HANDLE_WRITE, [room_at, room_len, 0]),
            (call::HANDLE_SEEK, [0; 3]),
            (call::HANDLE_STATE, [room_at, room_len, 0]),
            (call::HANDLE_SIZE, [0; 3]),
            (call::HANDLE_SYNC, [0; 3]),
            (call::HANDLE_LOCK, [0; 3]),
            (call::HANDLE_COPY, [handle::ANY, 0, 0]),
            (call::HANDLE_CLOSE, [0; 3]),
        ]
        .map(|(call, arguments)| ask(call, number, arguments));
        good &= holds(answers.iter().all(|answer| *answer == Err(Error::BadHandle)));
    }

    // What is there but cannot do this.
    let current = handle::CURRENT;
    let mut state = [HandleState::default(); 1];
    let state_at = state.as_mut_ptr() as u64;
    good &= all([
        holds(ask(call::HANDLE_WRITE, 0, [room_at, room_len, current]) == Err(Error::BadHandle)),
        holds(ask(call::HANDLE_READ, 1, [room_at, room_len, current]) == Err(Error::BadHandle)),
        // What is written to somebody has no place and no length.
        holds(ask(call::HANDLE_SEEK, 1, [0; 3]) == Err(Error::BadArgument)),
        holds(ask(call::HANDLE_WRITE, 1, [room_at, room_len, 0]) == Err(Error::BadArgument)),
        holds(ask(call::HANDLE_READ, 0, [room_at, room_len, 0]) == Err(Error::BadArgument)),
        holds(ask(call::HANDLE_SIZE, 2, [0; 3]) == Err(Error::BadArgument)),
        holds(ask(call::HANDLE_STATE, 2, [state_at, size_of::<HandleState>() as u64, 0]) == Ok(size_of::<HandleState>() as u64)),
        holds(state[0].kind == handle::WRITTEN && state[0].flags == handle::WRITE),
        holds(first.write(b"x") == Err(Error::BadHandle)),
        holds(first.set_len(0) == Err(Error::BadHandle)),
        holds(first.lock(0..1, Keep::Alone) == Err(Error::BadHandle)),
    ]);
    let writes = Options::new().write().open(&path)?;
    good &= holds(writes.read(&mut room) == Err(Error::BadHandle));

    // Memory that is not the program's, and flags that make no sense.
    let kernel = KERNEL_HIGH as u64;
    let (path_at, path_len) = sys::span(path.as_bytes());
    good &= holds(ask(call::HANDLE_READ, 3, [kernel, 4, current]) == Err(Error::BadAddress));
    good &= holds(ask(call::HANDLE_WRITE, writes.handle().into(), [kernel, 4, current]) == Err(Error::BadAddress));
    good &= holds(first.state()?.position == 0 && writes.state()?.position == 0);
    for flags in [0, handle::CREATE, handle::READ | handle::EMPTY, handle::READ | 1 << 7, handle::APPEND] {
        // SAFETY: the kernel only reads the path.
        let answer = unsafe { sys::ask(call::FILE_OPEN, [path_at, path_len, flags.into(), 0, 0, 0]) };
        good &= holds(answer == Err(Error::BadArgument));
    }
    good &= holds(File::open(folder) == Err(Error::IsAFolder));
    good &= holds(File::open("/System/random seed") == Err(Error::NotAllowed));
    good &= holds(Options::new().write().open("/System/Apps/notepad.app") == Err(Error::NotAllowed));
    good &= holds(Options::new().write().create().open("/System/mine.txt") == Err(Error::NotAllowed));
    drop((first, second, writes));
    fs::remove(&path)?;
    Ok(good)
}

/// Nobody takes away what is open, nor a folder above it, and what is to go when it is closed goes
/// with the last one who has it open.
fn stays(folder: &str) -> Result<bool, Error> {
    let (path, other) = (format!("{folder}/stays.txt"), format!("{folder}/other.txt"));
    let file = with(&path, b"here")?;
    fs::write(&other, b"other")?;
    let mut good = all([
        holds(is_in_use(fs::remove(&path))),
        holds(is_in_use(fs::rename(&path, &format!("{folder}/elsewhere.txt")))),
        holds(is_in_use(fs::rename(folder, &format!("{folder}-elsewhere")))),
        holds(is_in_use(fs::replace(&other, &path))),
        holds(is_in_use(fs::replace(&path, &other))),
        // To write it anew by its name takes nothing away.
        holds(fs::write(&path, b"anew").is_ok()),
        holds(at(&file, 0, 9)? == b"anew"),
    ]);
    drop(file);
    good &= holds(fs::replace(&other, &path).is_ok() && fs::remove(&path).is_ok());

    let passing = Options::new().read().write().create().remove_when_closed();
    let one = passing.open(&path)?;
    one.write_all(b"for a moment")?;
    let another = File::open(&path)?;
    drop(one);
    good &= holds(at(&another, 0, 99)? == b"for a moment");
    drop(another);
    good &= holds(!fs::exists(&path));
    Ok(good)
}

/// Two handles for one open file, and one of them in the place of the output.
fn copies(folder: &str) -> Result<bool, Error> {
    let path = format!("{folder}/copies.txt");
    let file = with(&path, b"")?;
    let same = file.copy()?;
    same.write_all(b"one, ")?;
    file.write_all(b"two")?;
    let mut good = holds(same.state()?.position == 8 && fs::read(&path)? == b"one, two");
    drop(file);
    same.set_len(0)?;
    same.seek(Seek::Start(0))?;

    // What a program says goes to handle 1, whatever that is.
    let output = u64::from(handle::OUTPUT);
    let before = ask(call::HANDLE_COPY, output, [handle::ANY, 0, 0])?;
    good &= holds(ask(call::HANDLE_COPY, same.handle().into(), [output, 0, 0]) == Ok(output));
    println!("This goes into the file.");
    good &= ask(call::HANDLE_COPY, before, [output, 0, 0]) == Ok(output);
    ask(call::HANDLE_CLOSE, before, [0; 3])?;
    good &= holds(fs::read(&path)? == b"This goes into the file.\n");
    drop(same);
    // Nothing has it open any more, the output neither.
    good &= holds(fs::remove(&path).is_ok());
    Ok(good)
}

/// What a child has written, line by line, until it is over. Returns whether it has ended as one
/// that found everything as it should be.
pub fn pass_on(child: Child) -> Result<bool, Error> {
    let (mut said, mut piece) = (Vec::new(), [0; 256]);
    while let Some(count) = child.read_output(&mut piece, 10_000)? {
        said.extend_from_slice(&piece[..count]);
    }
    for line in String::from_utf8_lossy(&said).lines() {
        println!("{line}");
    }
    Ok(matches!(child.wait()?, process::Exit::Exited(0)))
}

/// Two programs with one file. This one keeps some of it from the other one, which finds out.
fn two_programs(folder: &str) -> Result<bool, Error> {
    let path = format!("{folder}/two.txt");
    let file = with(&path, b"0123456789")?;
    file.lock(2..4, Keep::Alone)?;
    file.lock(6..8, Keep::Shared)?;
    // Its own locks are in nobody's way.
    let mut good = holds(at(&file, 0, 10)? == b"0123456789" && file.write_at(3, b"3")? == 1);
    let number = format!("{}", file.state()?.number);
    let child = process::spawn(env::path(), &["files", "other", &path, &number], true)?;
    good &= holds(pass_on(child)?);
    good &= holds(at(&file, 0, 99)? == b"AB23456789!");
    // The other one had some of it when it ended.
    good &= holds(file.lock(4..6, Keep::Alone).is_ok());
    drop(file);
    fs::remove(&path)?;
    Ok(good)
}

/// The other one of the two.
pub fn other(path: &str, number: &str) -> i32 {
    match finds_locks(path, number) {
        Ok(true) => 0,
        Ok(false) => 3,
        Err(error) => {
            println!("faults: the other one: {}", error.message());
            3
        }
    }
}

fn finds_locks(path: &str, number: &str) -> Result<bool, Error> {
    // The handles of the one that has started it are its own, whatever number is asked for.
    let mut room = [0u8; 4];
    let (room_at, room_len) = sys::span_mut(&mut room);
    let mut good = holds((3..100).all(|number| {
        [call::HANDLE_READ, call::HANDLE_WRITE].iter().all(|call| ask(*call, number, [room_at, room_len, 0]) == Err(Error::BadHandle))
    }));
    // It was given nothing to read, so it is at the end from the start.
    good &= holds(ask(call::HANDLE_READ, 0, [room_at, room_len, handle::CURRENT]) == Ok(0));
    let file = Options::new().read().write().open(path)?;
    good &= all([
        holds(format!("{}", file.state()?.number) == number),
        holds(at(&file, 0, 2)? == b"01"),
        holds(is_in_use(at(&file, 1, 2))),
        holds(is_in_use(file.write_at(3, b"x"))),
        // What is kept so that others may read there as well.
        holds(at(&file, 4, 6)? == b"456789"),
        holds(is_in_use(file.write_at(7, b"x"))),
        holds(is_in_use(file.set_len(7))),
        // Its name leads no way around that.
        holds(is_in_use(fs::read(path))),
        holds(is_in_use(fs::write(path, b"mine"))),
        holds(fs::append(path, b"!").is_ok()),
        holds(is_in_use(file.lock(0..3, Keep::Shared))),
        holds(is_in_use(file.lock(7..u64::MAX, Keep::Alone))),
        holds(file.lock(6..8, Keep::Shared).is_ok()),
        holds(file.lock(4..6, Keep::Alone).is_ok()),
        holds(file.write_at(0, b"AB")? == 2),
        // The name of it is that of the other one, not its own.
        holds(is_in_use(fs::remove(path))),
    ]);
    // It ends with the file open, and with what it keeps of it.
    core::mem::forget(file);
    Ok(good)
}

/// Threads that read a file through one handle get every byte once, and what they add to its end
/// is there whole.
fn threads_together(folder: &str) -> Result<bool, Error> {
    const THREADS: usize = 4;
    const NUMBERS: usize = 8 * 1024;
    const RECORDS: usize = 100;
    let path = format!("{folder}/threads.bin");
    let bytes: Vec<u8> = (0..NUMBERS as u32).flat_map(u32::to_le_bytes).collect();
    let file = Arc::new(with(&path, &bytes)?);
    let seen: Arc<Vec<AtomicU32>> = Arc::new((0..NUMBERS).map(|_| AtomicU32::new(0)).collect());
    let mut readers = Vec::new();
    for _ in 0..THREADS {
        let (file, seen) = (file.clone(), seen.clone());
        readers.push(thread::spawn("reads", move || {
            let mut piece = [0; 28];
            let mut pieces = 0u32;
            while let Ok(count @ 1..) = file.read(&mut piece) {
                pieces += 1;
                for &number in piece[..count].as_chunks().0 {
                    if let Some(times) = seen.get(u32::from_le_bytes(number) as usize) {
                        times.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            pieces
        })?);
    }
    let pieces: Vec<u32> = readers.into_iter().map(thread::JoinHandle::join).collect();
    let mut good = holds(seen.iter().all(|times| times.load(Ordering::Relaxed) == 1));
    good &= holds(pieces.iter().sum::<u32>() as usize == bytes.len().div_ceil(28));

    file.set_len(0)?;
    file.seek(Seek::Start(0))?;
    let mut writers = Vec::new();
    for thread in 0..THREADS {
        let file = file.clone();
        writers.push(thread::spawn("writes", move || {
            (0..RECORDS).all(|record| file.write_all(format!("{thread} {record:05}\n").as_bytes()).is_ok())
        })?);
    }
    good &= holds(writers.into_iter().all(thread::JoinHandle::join));
    let text = fs::read_to_string(&path)?;
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort_unstable();
    let expected = (0..THREADS).flat_map(|thread| (0..RECORDS).map(move |record| format!("{thread} {record:05}")));
    good &= holds(lines.len() == THREADS * RECORDS && expected.zip(&lines).all(|(expected, line)| expected == *line));
    drop(file);
    fs::remove(&path)?;
    Ok(good)
}

/// What one round of [`writes_on`] writes at once: three requests for the volume.
const LONG: usize = 3 * MIB;
const PASSING: &str = "-passing";

/// Writes a file over and over, with another byte each time, and keeps it all from others, until
/// it is ended.
pub fn writes_on(path: &str) -> i32 {
    let everything: Range<u64> = 0..u64::MAX;
    let passing = Options::new().write().create().remove_when_closed().open(&format!("{path}{PASSING}"));
    let file = File::create(path);
    let (Ok(file), Ok(_passing)) = (file, passing) else {
        println!("faults: the one that writes: no file");
        return 3;
    };
    if file.lock(everything, Keep::Alone).is_err() {
        println!("faults: the one that writes: no lock");
        return 3;
    }
    for round in (1..=250u8).cycle() {
        if let Err(error) = file.write_all_at(0, &vec![round; LONG]) {
            println!("faults: the one that writes: {}", fs::describe(error));
            return 3;
        }
        if round == 1 {
            println!("begun");
        }
    }
    0
}

/// A program is ended in the middle of a write. What it was writing is there in whole pieces, each
/// of one round, and nothing of the program is in anybody's way.
fn ended_in_a_write(folder: &str) -> Result<bool, Error> {
    let path = format!("{folder}/ended.bin");
    let mut good = true;
    for time in [0, 13, 37, 71, 150] {
        let child = process::spawn(env::path(), &["files", "writes", &path], true)?;
        let mut words = [0; 64];
        good &= holds(child.read_output(&mut words, 30_000)?.is_some_and(|count| words[..count].starts_with(b"begun")));
        good &= holds(is_in_use(fs::read(&path)));
        time::sleep_ms(time)?;
        child.kill()?;
        good &= holds(matches!(child.wait()?, process::Exit::Killed));
        let file = Options::new().read().write().open(&path)?;
        good &= holds(file.lock(0..u64::MAX, Keep::Alone).is_ok());
        let found = at(&file, 0, 2 * LONG)?;
        good &= holds(found.len() == LONG);
        good &= holds(found.chunks(MIB).all(|piece| piece.iter().all(|byte| *byte == piece[0])));
        good &= holds(!fs::exists(&format!("{path}{PASSING}")));
        drop(file);
        fs::remove(&path)?;
    }
    Ok(good)
}

/// Opens a file and reads it over and over until it is ended: through what is open, by its name and
/// by opening it once more. Says each time that something else comes of one of the three.
pub fn keeps(word: &str) -> i32 {
    let path = path_in(word);
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) => {
            println!("faults: {path}: {}", fs::describe(error));
            return 1;
        }
    };
    let mut before = [None; 3];
    loop {
        let mut start = [0; 4];
        let ways = [
            ("what is open", file.read_at(0, &mut start).map(drop)),
            ("its name", fs::read_at(path, 0, &mut start).map(drop)),
            ("opening it once more", File::open(path).map(drop)),
        ];
        for ((what, now), before) in ways.into_iter().zip(&mut before) {
            if *before != Some(now) {
                println!("faults: {what}: {}", now.map_or_else(Error::message, |()| "I may read it"));
                *before = Some(now);
            }
        }
        let _ = time::sleep_ms(200);
    }
}

type Part = fn(&str) -> Result<bool, Error>;

/// Does all of it in a folder of its own in this one.
pub fn in_every_way_in(word: &str) -> i32 {
    let folder = path_in(word);
    let parts: [(&str, Part); 8] = [
        ("the place in a file", places),
        ("the length of a file", lengths),
        ("the numbers of open files", numbers),
        ("what is open stays where it is", stays),
        ("two handles for one open file", copies),
        ("two programs with one file", two_programs),
        ("threads with one open file", threads_together),
        ("a program ended while it writes", ended_in_a_write),
    ];
    let work = format!("{}/faults files", folder.trim_end_matches('/'));
    if let Err(error) = fs::create_dir(&work) {
        println!("faults: {work}: {}", fs::describe(error));
        return 1;
    }
    let mut good = true;
    for (what, part) in parts {
        let result = part(&work);
        match result {
            Ok(true) => println!("faults: {what}: as it should be"),
            Ok(false) => println!("faults: {what}: NOT AS IT SHOULD BE"),
            Err(error) => println!("faults: {what}: NOT AS IT SHOULD BE ({})", fs::describe(error)),
        }
        good &= result == Ok(true);
    }
    good &= holds(fs::remove(&work).is_ok());
    println!("faults: {}", if good { "every file was as it should be, and I am still here." } else { "NOT EVERY FILE WAS AS IT SHOULD BE." });
    if good { 0 } else { 3 }
}

pub fn in_every_way() -> i32 {
    in_every_way_in("/tmp")
}
