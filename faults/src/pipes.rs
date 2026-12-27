//! Pipes, waiting for several things at a time, and programs that get what they read and write from
//! the one that starts them: everything that can be done with them, what comes of it when one of two
//! programs goes, and what cannot be asked.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use duffos_sdk::abi::handle::{self, ANY, CURRENT, MAX_HANDLES, PIPE_BYTES, PIPE_TOGETHER};
use duffos_sdk::abi::{FOREVER, HandleState, PollRecord, StartRecord, Text, call, poll as abi, sound, start};
use duffos_sdk::fs::{self, File, Options, Seek};
use duffos_sdk::gui::window::{Spec, Window, WindowEvent};
use duffos_sdk::poll::{self, Wait, Windows};
use duffos_sdk::process::{self, Child, Command, Exit};
use duffos_sdk::sound::Output;
use duffos_sdk::stream::{self, Reader, Stream, Writer};
use duffos_sdk::{Error, env, io, mem, print, println, sys, thread, time};

use crate::KERNEL_HIGH;
use crate::handles::{all, ask, holds, pass_on};

/// How long something may take that does not have to wait for anything. The machine may have a lot
/// else to do.
const LONG_MS: u64 = 60_000;
/// How long after something has happened the wait for it is over at the latest.
const SOON_MS: u64 = 1_500;
/// How long nothing happens before that.
const NOTHING_MS: u64 = 250;
/// How long somebody writes on whom nobody ends, and who is to be ended long before.
const ENDLESS_MS: u64 = 20_000;
/// More than anybody keeps of what a program writes.
const MUCH: usize = 1024 * 1024;
/// The code of a copy that wrote until nobody read any more.
const NOBODY_READS: i32 = 4;
/// What each of the many pipes holds.
const EACH: usize = 1000;

/// Bytes that are others at every place, and others again for another `kind`. None can be missing, be there
/// twice or change places without somebody seeing it.
fn byte_at(kind: usize, place: usize) -> u8 {
    ((place as u64 ^ (kind as u64) << 40).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8
}

fn bytes(kind: usize, places: core::ops::Range<usize>) -> Vec<u8> {
    places.map(|place| byte_at(kind, place)).collect()
}

/// What stands behind a handle.
fn state_of(stream: &impl Stream) -> Result<HandleState, Error> {
    let mut state = [HandleState::default()];
    let (state_at, state_len) = (state.as_mut_ptr() as u64, size_of::<HandleState>() as u64);
    ask(call::HANDLE_STATE, stream.handle().into(), [state_at, state_len, 0])?;
    Ok(state[0])
}

/// Everything that is read until the end.
fn rest(reader: &Reader) -> Result<Vec<u8>, Error> {
    let (mut all, mut piece) = (Vec::new(), vec![0; PIPE_BYTES]);
    while let count @ 1.. = reader.read_timeout(&mut piece, LONG_MS)? {
        all.extend_from_slice(&piece[..count]);
    }
    Ok(all)
}

/// A copy of this program that does what the word says.
fn copy<'a>(words: &[&str]) -> Command<'a> {
    Command::new(env::path()).arg("pipes").args(words)
}

/// How a program ends that has nothing to wait for any more.
fn ends_as(child: &Child, end: Exit) -> Result<bool, Error> {
    Ok(child.wait_timeout(LONG_MS)? == Some(end))
}

/// A pipe with both ends in this program: what goes in comes out, and as much fits in as it says.
fn both_ends() -> Result<bool, Error> {
    let (reader, writer) = stream::pipe()?;
    let mut room = vec![0; 2 * PIPE_BYTES];
    let (reads, writes) = (state_of(&reader)?, state_of(&writer)?);
    let mut good = all([
        holds((reads.kind, reads.flags, reads.size) == (handle::PIPE, handle::READ, 0)),
        holds((writes.kind, writes.flags, writes.size) == (handle::PIPE, handle::WRITE, 0)),
        holds(!reader.is_terminal()),
        holds(reader.read_timeout(&mut room, 0) == Err(Error::TimedOut)),
        holds(writer.write(b"Anna, ")? == 6 && writer.write(b"Bruno")? == 5),
        holds(reader.waiting()? == 11 && writer.waiting()? == 11),
        holds(reader.read(&mut room[..4])? == 4 && &room[..4] == b"Anna"),
        holds(reader.read(&mut room)? == 7 && &room[..7] == b", Bruno"),
        // Nothing is asked for, and nothing is written: neither waits.
        holds(reader.read(&mut [])? == 0 && writer.write(&[])? == 0),
    ]);

    // It takes what fits, but what belongs together only whole.
    let long = bytes(0, 0..2 * PIPE_BYTES);
    let short = PIPE_TOGETHER - 1;
    good &= all([
        holds(writer.write_timeout(&long, 0)? == PIPE_BYTES),
        holds(writer.write_timeout(b"x", 0)? == 0),
        holds(poll::wait(&mut [Wait::to_write(&writer)], 0)? == 0),
        holds(reader.read(&mut room[..short])? == short && room[..short] == long[..short]),
        holds(writer.write_timeout(&long[..PIPE_TOGETHER], 0)? == 0),
        holds(writer.write_timeout(&long[..short], 0)? == short),
    ]);
    drop(writer);
    let rest = rest(&reader)?;
    good &= holds(rest.len() == PIPE_BYTES && rest[..PIPE_BYTES - short] == long[short..PIPE_BYTES]);
    good &= holds(rest.ends_with(&long[..short]) && reader.read(&mut room)? == 0);

    // The other way round there is nobody to write for.
    let (reader, writer) = stream::pipe()?;
    writer.write_all(b"nobody reads this")?;
    drop(reader);
    good &= holds(writer.write(b"nor this") == Err(Error::BrokenPipe));
    let mut things = [Wait::to_write(&writer)];
    good &= holds(poll::wait(&mut things, FOREVER)? == 1 && things[0].can_write() && things[0].has_ended());

    // A copy of an end is as good as the end.
    let (reader, writer) = stream::pipe()?;
    let copy = ask(call::HANDLE_COPY, writer.handle().into(), [ANY, 0, 0])?;
    drop(writer);
    good &= holds(reader.read_timeout(&mut room, 0) == Err(Error::TimedOut));
    ask(call::HANDLE_CLOSE, copy, [0; 3])?;
    good &= holds(reader.read(&mut room)? == 0);
    Ok(good)
}

/// One that behaves like a terminal: whoever reads gets a line at a time.
fn by_lines() -> Result<bool, Error> {
    let (reader, writer) = stream::terminal()?;
    let mut room = [0; 64];
    let mut read = |most: usize| reader.read_timeout(&mut room[..most], 0).map(|count| room[..count].to_vec());
    let is_asked = || -> Result<bool, Error> {
        let mut things = [Wait::to_be_asked(&writer)];
        Ok(poll::wait(&mut things, 0)? == 1 && things[0].is_asked())
    };
    Ok(all([
        holds(state_of(&reader)?.kind == handle::TERMINAL && reader.is_terminal()),
        holds(!is_asked()?),
        holds(read(64) == Err(Error::TimedOut) && is_asked()?),
        holds(writer.write_all(b"Anna\n\nBruno\nEv").is_ok() && !is_asked()?),
        holds(read(64)? == b"Anna\n" && read(64)? == b"\n"),
        holds(read(3)? == b"Bru" && read(3)? == b"no\n"),
        // What nobody has ended yet is no reason to wait.
        holds(read(64)? == b"Ev" && !is_asked()?),
        holds(read(64) == Err(Error::TimedOut) && is_asked()?),
    ]))
}

/// Threads at both ends: each byte arrives once, and what one of them has written at once is not torn.
fn threads_together() -> Result<bool, Error> {
    const THREADS: usize = 4;
    const NUMBERS: usize = 64 * 1024;
    let (reader, writer) = stream::pipe()?;
    let (reader, writer) = (Arc::new(reader), Arc::new(writer));
    let seen: Arc<Vec<AtomicU32>> = Arc::new((0..NUMBERS).map(|_| AtomicU32::new(0)).collect());
    let mut readers = Vec::new();
    for _ in 0..THREADS {
        let (reader, seen) = (reader.clone(), seen.clone());
        readers.push(thread::spawn("reads", move || {
            // Everybody writes and reads whole numbers, so nobody gets half of one.
            let mut piece = vec![0; 1000 * size_of::<u64>()];
            while let Ok(count @ 1..) = reader.read(&mut piece) {
                for &number in piece[..count].as_chunks().0 {
                    if let Some(times) = seen.get(u64::from_le_bytes(number) as usize) {
                        times.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        })?);
    }
    let mut writers = Vec::new();
    for thread in 0..THREADS {
        let writer = writer.clone();
        writers.push(thread::spawn("writes", move || {
            let own: Vec<u8> = (thread..NUMBERS).step_by(THREADS).flat_map(|number| (number as u64).to_le_bytes()).collect();
            own.chunks(4000).all(|piece| writer.write_all(piece).is_ok())
        })?);
    }
    drop(writer);
    let mut good = holds(writers.into_iter().all(thread::JoinHandle::join));
    readers.into_iter().for_each(thread::JoinHandle::join);
    good &= holds(seen.iter().all(|times| times.load(Ordering::Relaxed) == 1));

    // Pieces that say how long they are, and which each writer fills with a letter of its own.
    let (reader, writer) = stream::pipe()?;
    let writer = Arc::new(writer);
    let mut writers = Vec::new();
    for thread in 0..THREADS {
        let writer = writer.clone();
        writers.push(thread::spawn("writes", move || {
            (0..300).all(|round| {
                let mut piece = vec![b'a' + thread as u8; 3 + (round * 131 + thread * 17) % (PIPE_TOGETHER - 2)];
                let length = piece.len() as u16;
                piece[..2].copy_from_slice(&length.to_le_bytes());
                writer.write(&piece) == Ok(piece.len())
            })
        })?);
    }
    drop(writer);
    let all = rest(&reader)?;
    good &= holds(writers.into_iter().all(thread::JoinHandle::join));
    let (mut rest, mut pieces) = (&all[..], 0);
    while let Some(length) = rest.first_chunk().map(|length| usize::from(u16::from_le_bytes(*length))) {
        let Some((piece, behind)) = rest.split_at_checked(length).filter(|_| length > 2) else {
            break;
        };
        good &= piece[2..].iter().all(|byte| *byte == piece[2]);
        (rest, pieces) = (behind, pieces + 1);
    }
    good &= holds(rest.is_empty() && pieces == 300 * THREADS && good);
    Ok(good)
}

/// The numbers of the ends, and what cannot be asked of them.
fn refusals() -> Result<bool, Error> {
    let kernel = KERNEL_HIGH as u64;
    let (reader, writer) = stream::pipe()?;
    let (reads, writes) = (u64::from(reader.handle()), u64::from(writer.handle()));
    let mut room = [0u8; 8];
    let (room_at, room_len) = sys::span_mut(&mut room);
    writer.write_all(b"whole")?;
    let (nothing, wrong) = (Err(Error::BadHandle), Err(Error::BadArgument));
    let mut good = holds((reads, writes) == (3, 4));
    good &= all([
        holds(ask(call::HANDLE_READ, writes, [room_at, room_len, CURRENT]) == nothing),
        holds(ask(call::HANDLE_WRITE, reads, [room_at, room_len, CURRENT]) == nothing),
        // There is no place in a pipe, no length that could be another one, and nothing to keep from others.
        holds(ask(call::HANDLE_READ, reads, [room_at, room_len, 0]) == wrong),
        holds(ask(call::HANDLE_WRITE, writes, [room_at, room_len, 0]) == wrong),
        holds(ask(call::HANDLE_SEEK, reads, [0; 3]).is_err() && ask(call::HANDLE_SEEK, writes, [0; 3]).is_err()),
        holds(ask(call::HANDLE_SIZE, reads, [0; 3]).is_err() && ask(call::HANDLE_SIZE, writes, [0; 3]).is_err()),
        holds(ask(call::HANDLE_LOCK, reads, [0, 1, 0]).is_err()),
        holds(ask(call::HANDLE_READ, reads, [kernel, 5, CURRENT]) == Err(Error::BadAddress)),
        holds(ask(call::HANDLE_WRITE, writes, [kernel, 5, CURRENT]) == Err(Error::BadAddress)),
        holds(ask(call::HANDLE_WRITE, writes, [room_at, u64::MAX, CURRENT]).is_err()),
        holds(sys::ask_plain(call::PIPE, [kernel, 0, 0, 0, 0, 0]) == Err(Error::BadAddress)),
        holds(sys::ask_plain(call::PIPE, [room_at, 2, 0, 0, 0, 0]) == wrong),
        holds(sys::ask_plain(call::PIPE, [room_at, 0, 1, 0, 0, 0]) == wrong),
    ]);
    // Nothing of that has taken a number, or a byte.
    good &= holds(reader.read(&mut room)? == 5 && &room[..5] == b"whole");
    let copy = ask(call::HANDLE_COPY, reads, [ANY, 0, 0])?;
    good &= holds(copy == 5);

    // A pipe needs two numbers. If only one is left, that one stays free.
    let mut last = copy;
    while let Ok(next) = ask(call::HANDLE_COPY, reads, [ANY, 0, 0]) {
        last = next;
    }
    good &= holds(last == u64::from(MAX_HANDLES) - 1);
    ask(call::HANDLE_CLOSE, 20, [0; 3])?;
    good &= holds(stream::pipe() == Err(Error::TooManyOpen));
    good &= holds(ask(call::HANDLE_COPY, reads, [ANY, 0, 0]) == Ok(20));
    for number in copy..=last {
        ask(call::HANDLE_CLOSE, number, [0; 3])?;
    }

    // Waiting for what is not there ends at once, and says so.
    let asked = |kind: u32, number: u32, wanted: u32| {
        let mut record = [PollRecord { kind, number, wanted, happened: u32::MAX }];
        let answer = sys::ask_plain(call::POLL, [record.as_mut_ptr() as u64, 1, FOREVER, 0, 0, 0]);
        answer.map(|count| (count, record[0].happened))
    };
    let failed = Ok((1, abi::FAILED));
    let (reads, writes) = (reads as u32, writes as u32);
    good &= all([
        holds(asked(abi::HANDLE, 5, abi::READ) == failed && asked(abi::HANDLE, u32::MAX, abi::READ) == failed),
        holds(asked(abi::HANDLE, reads, abi::WRITE) == failed && asked(abi::HANDLE, writes, abi::READ) == failed),
        holds(asked(abi::HANDLE, reads, abi::ASKED) == failed),
        holds(asked(abi::SOCKET, 99, abi::READ) == failed),
        holds(asked(abi::PROGRAM, env::program(), abi::READ) == failed && asked(abi::PROGRAM, 1, 0) == failed),
        holds(asked(abi::WINDOW, 99, abi::READ) == failed && asked(abi::WINDOW, abi::ANY_WINDOW, abi::READ) == failed),
        holds(asked(abi::SOUND, 99, abi::WRITE) == failed),
        holds(asked(0, reads, abi::READ).is_err() && asked(6, reads, abi::READ).is_err()),
        holds(asked(abi::HANDLE, reads, abi::ENDED).is_err() && asked(abi::HANDLE, reads, 1 << 31).is_err()),
        holds(sys::ask_plain(call::POLL, [kernel, 1, 0, 0, 0, 0]) == Err(Error::BadAddress)),
        holds(sys::ask_plain(call::POLL, [room_at, u64::MAX / 16, 0, 0, 0, 0]).is_err()),
    ]);
    let mut most = vec![Wait::to_read(&reader); abi::MOST + 1];
    good &= holds(poll::wait(&mut most, 0) == Err(Error::BadArgument));
    most.pop();
    good &= holds(poll::wait(&mut most, 0) == Ok(0));
    writer.write_all(b"!")?;
    good &= holds(poll::wait(&mut most, FOREVER) == Ok(abi::MOST) && most.iter().all(Wait::can_read));
    Ok(good)
}

/// Waits for something that another thread brings about after a while. Whether the wait has ended then:
/// not before, and not much later.
#[track_caller]
fn ends_when(thing: Wait<'_>, happens: impl FnOnce() + Send + 'static) -> bool {
    let at = Arc::new(AtomicU64::new(0));
    let told = at.clone();
    let thread = thread::spawn("happens", move || {
        let _ = time::sleep_ms(NOTHING_MS);
        told.store(time::uptime_ms(), Ordering::Release);
        happens();
    });
    let count = poll::wait(&mut [thing], LONG_MS);
    let (now, at) = (time::uptime_ms(), at.load(Ordering::Acquire));
    let is_so = at != 0 && now - at <= SOON_MS;
    if !is_so {
        println!("faults: it happened at {at} ms, and the wait was over at {now} ms");
    }
    holds(thread.map(thread::JoinHandle::join).is_ok()) & holds(count == Ok(1)) & holds(is_so)
}

/// Waits for everything there is to wait for.
fn waits() -> Result<bool, Error> {
    let (reader, writer) = stream::pipe()?;
    let (reader, writer) = (Arc::new(reader), Arc::new(writer));
    let mut good = true;

    // The clock: something that never happens, and nothing at all.
    for things in [&mut [][..], &mut [Wait::to_read(&*reader)]] {
        let before = time::uptime_ms();
        good &= holds(poll::wait(things, NOTHING_MS) == Ok(0));
        let passed = time::uptime_ms() - before;
        good &= holds((NOTHING_MS..NOTHING_MS + SOON_MS).contains(&passed));
    }

    let at = writer.clone();
    good &= ends_when(Wait::to_read(&*reader), move || _ = at.write_all(b"x"));
    writer.write_all(&vec![0; PIPE_BYTES - 1])?;
    let at = reader.clone();
    good &= ends_when(Wait::to_write(&*writer), move || _ = at.read(&mut vec![0; PIPE_BYTES]));
    // One call need not give everything. Nobody is to ask for something that is not there yet.
    while reader.waiting()? != 0 {
        reader.read(&mut vec![0; PIPE_BYTES])?;
    }
    let at = reader.clone();
    good &= ends_when(Wait::to_be_asked(&*writer), move || _ = at.read_timeout(&mut [0], 0));
    good &= ends_when(Wait::to_read(&*reader), move || drop(writer));
    let (other, writer) = stream::pipe()?;
    good &= ends_when(Wait::for_the_end(&writer), move || drop(other));

    // A program: that it writes something, that it ends by itself, and that it is ended.
    let (input, writer) = stream::pipe()?;
    let writer = Arc::new(writer);
    let child = copy(&["passes-on"]).stdin(&input).capture().start()?;
    let at = writer.clone();
    good &= ends_when(Wait::to_read(&child), move || _ = at.write_all(b"x"));
    good &= holds(child.read_output(&mut [0], 0) == Ok(Some(1)));
    good &= ends_when(Wait::for_the_end(&child), move || drop(writer));
    good &= holds(child.wait()? == Exit::Exited(0));
    let (input, _writer) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&input).start()?;
    let number = child.id();
    good &= ends_when(Wait::for_the_end(&child), move || _ = process::kill(number));
    good &= holds(child.wait()? == Exit::Killed);

    // A window, by itself and as one of all that there are.
    let window = Window::open_new(&Spec::new("Pipes", (200, 100)))?;
    while window.next_event_timeout(NOTHING_MS).is_some() {}
    for thing in [Wait::to_read(&*window), Wait::to_read(&Windows)] {
        let at = window.poster();
        good &= ends_when(thing, move || _ = at.post(5));
        while window.poll_event().is_some() {}
        good &= holds(poll::wait(&mut [thing], 0) == Ok(0));
    }
    drop(window);

    // A sound that is stopped, and has no room for more. Some of it has to be played first.
    let mut output = Output::open(sound::RATE, 2)?;
    output.pause()?;
    output.write_frames(&vec![[0; 2]; sound::QUEUE_FRAMES])?;
    good &= holds(poll::wait(&mut [Wait::to_write(&output)], 0) == Ok(0));
    let output = Arc::new(output);
    let at = output.clone();
    good &= ends_when(Wait::to_write(&*output), move || _ = at.go_on());
    Ok(good)
}

/// Waits so often that one of them would last if a wake-up could get lost: here with a thread, there
/// with a program.
fn to_and_fro() -> Result<bool, Error> {
    const ROUNDS: usize = 3000;
    let (there, to) = stream::pipe()?;
    let (back, from) = stream::pipe()?;
    let answers = |to: &Writer, back: &Reader| -> bool {
        (0..ROUNDS).all(|round| {
            let mut answer = [0];
            let mut things = [Wait::to_read(back)];
            to.write(&[round as u8]) == Ok(1)
                && poll::wait(&mut things, LONG_MS) == Ok(1)
                && back.read_timeout(&mut answer, 0) == Ok(1)
                && answer[0] == round as u8
        })
    };
    let thread = thread::spawn("answers", move || {
        let mut piece = [0; 9];
        while let Ok(count @ 1..) = there.read(&mut piece) {
            if from.write_all(&piece[..count]).is_err() {
                break;
            }
        }
    })?;
    let mut good = holds(answers(&to, &back));
    drop(to);
    thread.join();

    let (there, to) = stream::pipe()?;
    let (back, from) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&there).stdout(&from).start()?;
    drop((there, from));
    good &= holds(answers(&to, &back));
    drop(to);
    good &= holds(ends_as(&child, Exit::Exited(0))? && back.read(&mut [0])? == 0);
    Ok(good)
}

/// What becomes of the one when the other goes.
fn ends() -> Result<bool, Error> {
    let mut piece = vec![0; PIPE_BYTES];
    // The one that reads goes, in the middle of what the other one writes.
    let (reader, writer) = stream::pipe()?;
    let child = copy(&["fills"]).stdout(&writer).start()?;
    drop(writer);
    let mut good = holds(reader.read_timeout(&mut piece, LONG_MS)? > 0);
    drop(reader);
    good &= holds(ends_as(&child, Exit::Exited(NOBODY_READS))?);

    // The one that writes is ended while it writes, and one that does nothing for ever.
    for word in ["fills", "stays"] {
        let (reader, writer) = stream::pipe()?;
        let child = copy(&[word]).stdout(&writer).start()?;
        drop(writer);
        // One of them has filled the pipe by then, and waits for room.
        let patience_ms = if word == "fills" { LONG_MS } else { NOTHING_MS };
        while poll::wait(&mut [Wait::to_read(&reader)], patience_ms)? == 1 && reader.waiting()? < PIPE_BYTES {
            time::sleep_ms(1)?;
        }
        child.kill()?;
        good &= holds(ends_as(&child, Exit::Killed)?);
        let whole = rest(&reader)?;
        good &= holds(whole.len() % PIPE_TOGETHER == 0 && whole.is_empty() == (word == "stays"));
        good &= holds(whole == bytes(0, 0..whole.len()));
    }

    // Both ends that are here go: the one between them comes to the end.
    let (there, to) = stream::pipe()?;
    let (back, from) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&there).stdout(&from).start()?;
    drop((there, to, back, from));
    good &= holds(ends_as(&child, Exit::Exited(0))?);

    // The one that has started the other goes, and that one goes on with what it was given.
    let (there, to) = stream::pipe()?;
    let (back, from) = stream::pipe()?;
    let child = copy(&["hands-over"]).stdin(&there).stdout(&from).start()?;
    drop((there, from));
    good &= holds(ends_as(&child, Exit::Exited(0))?);
    to.write_all(b"still there?")?;
    let count = back.read_timeout(&mut piece, LONG_MS)?;
    good &= holds(&piece[..count] == b"still there?");
    drop(to);
    good &= holds(rest(&back)?.is_empty());

    // The same with somebody who writes for whoever has started the one that goes. That one has said all it
    // had to say when it is over, whoever goes on in its name: its reader comes to the end...
    let (there, to) = stream::pipe()?;
    let child = copy(&["leaves-one-that-writes"]).stdin(&there).capture().start()?;
    drop(there);
    let (began, mut is_over) = (time::uptime_ms(), false);
    while !is_over && time::uptime_ms() - began < ENDLESS_MS {
        is_over = child.read_output(&mut piece, NOTHING_MS)?.is_none();
    }
    good &= holds(is_over);
    good &= holds(poll::wait(&mut [Wait::for_the_end(&to)], 0)? == 0);
    drop(to);
    good &= holds(ends_as(&child, Exit::Exited(0))?);
    // ... and whoever waits for room does not wait for somebody to read.
    let (there, to) = stream::pipe()?;
    let child = copy(&["leaves-one-that-waits"]).stdin(&there).capture().start()?;
    drop(there);
    good &= holds(poll::wait(&mut [Wait::for_the_end(&child)], LONG_MS)? == 1);
    good &= holds(poll::wait(&mut [Wait::for_the_end(&to)], ENDLESS_MS)? == 1);
    good &= holds(ends_as(&child, Exit::Exited(0))?);

    // One that is joined to itself waits for what only itself could write. Nobody else does.
    let (reader, writer) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&reader).stdout(&writer).start()?;
    writer.write_all(b"round and round")?;
    good &= holds(poll::wait(&mut [Wait::for_the_end(&child)], NOTHING_MS)? == 0);
    drop(writer);
    // As long as something is in the pipe it can be taken out. Somebody has it the next moment.
    let taken = reader.read_timeout(&mut piece, LONG_MS)?;
    good &= holds(taken > 0 && b"round and round".windows(taken).any(|part| part == &piece[..taken]));
    drop(reader);
    good &= holds(poll::wait(&mut [Wait::for_the_end(&child)], NOTHING_MS)? == 0);
    child.kill()?;
    good &= holds(ends_as(&child, Exit::Killed)?);

    // A program in the middle is ended, and with it the one that writes for whoever has started that one.
    let (reader, writer) = stream::pipe()?;
    let child = copy(&["with-another"]).stderr(&writer).capture().start()?;
    drop(writer);
    let count = child.read_output(&mut piece, LONG_MS)?.unwrap_or(0);
    good &= holds(&piece[..count] == b"from behind");
    good &= holds(reader.read_timeout(&mut piece, 0) == Err(Error::TimedOut));
    child.kill()?;
    good &= holds(ends_as(&child, Exit::Killed)?);
    good &= holds(reader.read_timeout(&mut piece, LONG_MS)? == 0);
    Ok(good)
}

/// Hundreds of pipes at once, each of which keeps what is its own; and whose memory they are.
fn hundreds() -> Result<bool, Error> {
    const PROGRAMS: usize = 8;
    let before = mem::info().used;
    let own = make_many();
    let mut good = holds(own.len() == (MAX_HANDLES as usize - 3) / 2);
    good &= holds(mem::info().used >= before + (own.len() * PIPE_BYTES) as u64);
    good &= holds(are_whole(&own));
    drop(own);

    let mut others = Vec::new();
    for _ in 0..PROGRAMS {
        let (there, to) = stream::pipe()?;
        others.push((copy(&["many"]).stdin(&there).capture().start()?, to));
    }
    let mut pipes = PROGRAMS;
    for (child, _) in &others {
        let mut said = [0; 16];
        let count = child.read_output(&mut said, LONG_MS)?.unwrap_or(0);
        pipes += core::str::from_utf8(&said[..count]).ok().and_then(|count| count.trim().parse().ok()).unwrap_or(0);
    }
    println!("faults: {pipes} pipes at once");
    good &= holds(pipes >= 200);
    // There were as many children as there can be. When one of them comes to its end, the others stay.
    for (child, to) in others {
        drop(to);
        good &= holds(ends_as(&child, Exit::Exited(0))?);
    }

    // Whoever gives a pipe away does not get rid of it: it counts for the one that has made it.
    let (there, to) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&there).start()?;
    let with_it = mem::info().used;
    drop(there);
    good &= holds(mem::info().used == with_it);
    drop(to);
    good &= holds(ends_as(&child, Exit::Exited(0))?);
    good &= holds(mem::info().used == with_it - PIPE_BYTES as u64);
    Ok(good)
}

/// As many pipes as there are numbers for, each with something of its own in it.
fn make_many() -> Vec<(Reader, Writer)> {
    let mut pipes = Vec::new();
    while let Ok((reader, writer)) = stream::pipe() {
        let kind = pipes.len();
        if writer.write_all(&bytes(kind, 0..EACH)).is_ok() {
            pipes.push((reader, writer));
        }
    }
    pipes
}

fn are_whole(pipes: &[(Reader, Writer)]) -> bool {
    let mut piece = vec![0; 2 * EACH];
    pipes.iter().enumerate().all(|(kind, (reader, _))| {
        reader.read_timeout(&mut piece, 0) == Ok(EACH) && piece[..EACH] == bytes(kind, 0..EACH)
    })
}

/// Megabytes that go through two programs and come back here, twice at the same time.
fn megabytes() -> Result<bool, Error> {
    const BYTES: usize = 8 * 1024 * 1024;
    const LENGTHS: [usize; 6] = [1, 100, PIPE_TOGETHER, PIPE_TOGETHER + 1, 70_000, 200_000];
    let (mut children, mut threads) = (Vec::new(), Vec::new());
    for kind in 1..=2 {
        let (first, to) = stream::pipe()?;
        let (middle, middle_to) = stream::pipe()?;
        let (last, last_to) = stream::pipe()?;
        children.push(copy(&["passes-on"]).stdin(&first).stdout(&middle_to).start()?);
        children.push(copy(&["passes-on"]).stdin(&middle).stdout(&last_to).start()?);
        threads.push(thread::spawn("writes", move || {
            let (mut done, mut lengths) = (0, LENGTHS.iter().cycle());
            while let Some(length) = lengths.next().filter(|_| done < BYTES) {
                let end = (done + length).min(BYTES);
                if to.write_all(&bytes(kind, done..end)).is_err() {
                    return false;
                }
                done = end;
            }
            true
        })?);
        threads.push(thread::spawn("compares", move || {
            let (mut done, mut piece) = (0, vec![0; 50_000]);
            while let Ok(count @ 1..) = last.read(&mut piece) {
                if piece[..count] != bytes(kind, done..done + count) {
                    return false;
                }
                done += count;
            }
            done == BYTES
        })?);
    }
    let mut good = true;
    for thread in threads {
        good &= holds(thread.join());
    }
    for child in children {
        good &= holds(ends_as(&child, Exit::Exited(0))?);
    }
    Ok(good)
}

/// What a program says that was asked what it has been given.
fn said_by(command: Command<'_>) -> Result<String, Error> {
    let child = command.capture().start()?;
    let (mut said, mut piece) = (Vec::new(), [0; 256]);
    while let Some(count) = child.read_output(&mut piece, LONG_MS)? {
        said.extend_from_slice(&piece[..count]);
    }
    child.wait()?;
    Ok(String::from_utf8_lossy(&said).into_owned())
}

/// The folder and the environment of a program that is started, and what cannot be one.
fn what_it_gets() -> Result<bool, Error> {
    let says = || copy(&["says"]);
    let (reader, writer) = stream::terminal()?;
    let mut good = holds(said_by(says().env_clear())? == format!("{} 0 2 2\n", env::folder()));
    good &= holds(said_by(says().env_clear().folder("/samples").stdin(&reader))? == "/samples 4 2 2\n");
    good &= holds(said_by(says().env_clear().folder("..").stderr(&writer))? == "/ 0 2 4\n");
    let some = || says().env_clear().folder("/tmp").env("NAME", "Anna").env("EMPTY", "");
    good &= holds(said_by(some())? == "/tmp 0 2 2\nNAME=Anna\nEMPTY=\n");
    good &= holds(said_by(some().env("NAME", "Bruno=Eve"))? == "/tmp 0 2 2\nEMPTY=\nNAME=Bruno=Eve\n");
    // Whoever says nothing about the environment hands on his own.
    let handed_on = copy(&["says", "another"]).env_clear().folder("/tmp").env("NAME", "Eve");
    good &= holds(said_by(handed_on)? == "/tmp 0 2 2\nNAME=Eve\n");
    let long = "x".repeat(start::MAX_ENVIRONMENT_BYTES - "NAME=".len() - 1);
    good &= holds(said_by(says().env_clear().folder("/tmp").env("NAME", &long))?.len() == "/tmp 0 2 2\nNAME=\n".len() + long.len());

    let gives = |command: Command<'_>| command.start().map(drop);
    good &= all([
        holds(gives(says().env_clear().env("NAMES", &long)) == Err(Error::BadArgument)),
        holds(gives(says().env_clear().env("NA\0ME", "Anna")) == Err(Error::BadArgument)),
        holds(gives(says().env_clear().env("", "Anna")) == Err(Error::BadArgument)),
        holds(gives(says().folder("/not there")) == Err(Error::NotFound)),
        holds(gives(says().folder(env::path())) == Err(Error::NotAFolder)),
        holds(gives(says().stdin(&writer)) == Err(Error::BadHandle)),
        holds(gives(says().stdout(&reader)) == Err(Error::BadHandle)),
        holds(gives(says().stderr(&io::stdin())) == Err(Error::BadHandle)),
        holds(says().capture().start_detached() == Err(Error::BadArgument)),
        holds(gives(Command::new("/not there.app")) == Err(Error::NotFound)),
        // What is closed to this program neither starts for it nor is where another one can begin.
        holds(gives(Command::new("/System/random seed")) == Err(Error::NotAllowed)),
        holds(gives(says().folder("/System/random seed")) == Err(Error::NotAllowed)),
    ]);

    // The record as it is, and as no program would send it.
    let text = |text: &str| Text { address: text.as_ptr() as u64, length: text.len() as u64 };
    let with = |flags: u32, handles: [u32; 3]| StartRecord {
        path: text(env::path()),
        arguments: text("pipes\0says\0"),
        handles,
        flags,
        ..StartRecord::default()
    };
    let nothing = [start::NOTHING; 3];
    let size = size_of::<StartRecord>() as u64;
    let asked = |record: &[StartRecord], length: u64| {
        // SAFETY: the kernel only reads the record and what it leads to.
        unsafe { sys::ask(call::PROGRAM_START, [record.as_ptr() as u64, length, 0, 0, 0, 0]) }
    };
    let wrong = Err(Error::BadArgument);
    let good_one = with(0, nothing);
    let strange = Text { address: KERNEL_HIGH as u64, length: 4 };
    good &= all([
        holds(asked(&[good_one], size - 1) == wrong && asked(&[good_one], 0) == wrong),
        holds(asked(&[good_one, good_one], 2 * size) == wrong),
        holds(asked(&[with(8, nothing)], size) == wrong),
        holds(asked(&[with(0, [99, start::NOTHING, start::NOTHING])], size) == Err(Error::BadHandle)),
        holds(asked(&[StartRecord { path: strange, ..good_one }], size) == Err(Error::BadAddress)),
        holds(asked(&[StartRecord { arguments: strange, ..good_one }], size) == Err(Error::BadAddress)),
        holds(asked(&[StartRecord { folder: strange, ..good_one }], size) == Err(Error::BadAddress)),
        // An environment that nobody has said is there.
        holds(asked(&[StartRecord { environment: text("A=1\0"), ..good_one }], size) == wrong),
        holds(sys::ask_plain(call::PROGRAM_START, [KERNEL_HIGH as u64, size, 0, 0, 0, 0]) == Err(Error::BadAddress)),
    ]);
    // What the system does not know, and is zero, does no harm.
    good &= holds(asked(&[with(start::DETACHED, nothing), StartRecord::default()], 2 * size).is_ok());
    Ok(good)
}

/// Files that a program is given: it goes on where this one was, and has them open like anybody else.
fn files_handed_on() -> Result<bool, Error> {
    const PATH: &str = "/tmp/faults pipes.txt";
    let file = Options::new().read().write().create().empty().open(PATH)?;
    file.write_all(b"Anna, Bruno")?;
    file.seek(Seek::Start(6))?;
    let (reader, writer) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&file).stdout(&writer).start()?;
    drop(writer);
    let mut good = holds(rest(&reader)? == b"Bruno" && ends_as(&child, Exit::Exited(0))?);
    good &= holds(file.state()?.position == 11);

    let (reader, writer) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&reader).stdout(&file).start()?;
    // It is open there when nobody has it here any more, and stays where it is as long.
    drop((file, reader));
    good &= holds(fs::remove(PATH) == Err(Error::InUse));
    writer.write_all(b", Eve")?;
    drop(writer);
    good &= holds(ends_as(&child, Exit::Exited(0))?);
    good &= holds(fs::read(PATH)? == b"Anna, Bruno, Eve");

    // What was opened for reading cannot be written to there either.
    let file = File::open(PATH)?;
    good &= holds(copy(&["passes-on"]).stdout(&file).start().map(drop) == Err(Error::BadHandle));
    drop(file);
    good &= holds(fs::remove(PATH).is_ok());

    let passing = Options::new().read().write().create().remove_when_closed().open(PATH)?;
    let (reader, writer) = stream::pipe()?;
    let child = copy(&["passes-on"]).stdin(&reader).stdout(&passing).start()?;
    drop((passing, reader));
    good &= holds(fs::exists(PATH));
    drop(writer);
    good &= holds(ends_as(&child, Exit::Exited(0))? && !fs::exists(PATH));

    // The output of this program is one of the things it can give away.
    let child = copy(&["says"]).env_clear().folder("/tmp").stdout(&io::stdout()).start()?;
    good &= holds(ends_as(&child, Exit::Exited(0))?);
    // The same with what the copy says that is started with that.
    good &= holds(pass_on(copy(&["through"]).capture().start()?)?);
    Ok(good)
}

/// Passes on what it reads until nothing more comes.
fn passes_on() -> i32 {
    let mut piece = vec![0; 30_000];
    loop {
        match io::stdin().read(&mut piece) {
            Ok(0) => return 0,
            Ok(count) if io::stdout().write_all(&piece[..count]).is_ok() => {}
            _ => return NOBODY_READS,
        }
    }
}

/// Writes for as long as anybody reads.
fn fills() -> i32 {
    for piece in 0.. {
        if io::stdout().write_all(&bytes(0, piece * PIPE_TOGETHER..(piece + 1) * PIPE_TOGETHER)).is_err() {
            break;
        }
    }
    NOBODY_READS
}

/// Says in which folder it is, what is behind its first three handles, and what its environment is.
fn says() -> i32 {
    let kind = |stream: &dyn Fn() -> Result<HandleState, Error>| stream().map_or(u32::MAX, |state| state.kind);
    let [reads, writes, errors] =
        [kind(&|| state_of(&io::stdin())), kind(&|| state_of(&io::stdout())), kind(&|| state_of(&io::stderr()))];
    println!("{} {reads} {writes} {errors}", env::folder());
    let environment = env::environment();
    for (name, value) in duffos_sdk::abi::variables(&environment) {
        println!("{name}={value}");
    }
    0
}

/// Waits for a pipe into which nobody writes, with a window of its own in front. The user ends that:
/// what he presses there is found where it belongs, and no wait lasts any longer.
fn behind_a_window() -> Result<i32, Error> {
    let window = Window::open_new(&Spec::new("Pipes", (200, 100)))?;
    let (reader, _writer) = stream::pipe()?;
    println!("faults: I read what nobody writes");
    let mut good = holds(reader.read(&mut [0]) == Err(Error::Interrupted));
    // As long as nobody takes that out of the window, there is no use in waiting.
    good &= holds(poll::wait(&mut [Wait::to_read(&reader)], FOREVER) == Err(Error::Interrupted));
    good &= holds(window.take_interrupt() && !window.take_interrupt());
    good &= holds(reader.read_timeout(&mut [0], 0) == Err(Error::TimedOut));
    println!("faults: that was Ctrl+C, and I wait for the window as well now");
    // The keys are let go of as well, and each of that is an event.
    let is_ctrl_c = |event| matches!(event, WindowEvent::Key(key) if key.pressed && key.is_ctrl('c'));
    let mut is_pressed = false;
    while !is_pressed {
        let mut things = [Wait::to_read(&reader), Wait::to_read(&*window)];
        good &= holds(poll::wait(&mut things, FOREVER)? == 1 && things[1].can_read());
        while let Some(event) = window.next_event_timeout(0) {
            is_pressed |= is_ctrl_c(event);
        }
    }
    println!("faults: that was Ctrl+C again, and I wait without it");
    good &= holds(poll::wait(&mut [Wait::to_read(&reader)], FOREVER) == Err(Error::Interrupted));
    let mut events = core::iter::from_fn(|| window.next_event_timeout(0));
    good &= holds(events.any(|event| matches!(event, WindowEvent::CloseRequest)));
    println!("faults: {}", if good { "that was the end, as it should be" } else { "NOT AS IT SHOULD BE" });
    Ok(if good { 0 } else { 3 })
}

/// Writes as fast as there is room, until nobody has the other end of its input any more, or `most` bytes are
/// written.
fn writes_until(most: usize) -> Result<i32, Error> {
    let (input, output) = (io::stdin(), io::stdout());
    let mut written = 0;
    while written < most {
        let mut things = [Wait::to_read(&input), Wait::to_write(&output)];
        poll::wait(&mut things, FOREVER)?;
        if things[0].can_read() {
            break;
        }
        output.write_all(&[b'.'; 100])?;
        written += 100;
    }
    Ok(0)
}

/// Leaves a copy behind that writes where this one does, as soon as nothing more goes in there. If somebody
/// reads that is never, so not later than after a moment.
fn leaves(word: &str) -> Result<i32, Error> {
    copy(&[word]).stdin(&io::stdin()).stdout(&io::stdout()).start_detached()?;
    let began = time::uptime_ms();
    while time::uptime_ms() - began < NOTHING_MS || poll::wait(&mut [Wait::to_write(&io::stdout())], 0)? != 0 {
        if time::uptime_ms() - began > 4 * NOTHING_MS && word == "writes-on" {
            break;
        }
        time::sleep_ms(1)?;
    }
    Ok(0)
}

/// The copies that [`in_every_way`] starts, and what somebody has to be there for.
pub fn one_of_them(what: &str) -> i32 {
    let started = |command: Command<'_>| command.start_detached().map(|_| 0);
    let result = match what {
        "passes-on" => Ok(passes_on()),
        "fills" => Ok(fills()),
        "says" => Ok(says()),
        // It does not look whether that has arrived, like most programs.
        "goes-on" => loop {
            println!("y");
        },
        "stays" => poll::wait(&mut [], FOREVER).map(|_| 1),
        "window" => behind_a_window(),
        // Whoever is started here has all that this one has, and this one goes.
        "hands-over" => started(copy(&["passes-on"]).stdin(&io::stdin()).stdout(&io::stdout())),
        "with-another" => {
            let another = copy(&["writes-and-stays"]).stdout(&io::stdout()).stderr(&io::stderr()).start();
            another.and_then(Child::wait).map(|_| 1)
        }
        "writes-and-stays" => {
            print!("from behind");
            poll::wait(&mut [], FOREVER).map(|_| 1)
        }
        "leaves-one-that-writes" => leaves("writes-on"),
        "leaves-one-that-waits" => leaves("writes-much"),
        "writes-on" => writes_until(usize::MAX),
        "writes-much" => writes_until(MUCH),
        "through" => copy(&["says"]).stdout(&io::stdout()).start().and_then(Child::wait).map(|_| 0),
        "many" => {
            let pipes = make_many();
            println!("{}", pipes.len());
            // The one that has started this one says when.
            let end = io::stdin().read(&mut [0]);
            Ok(if end == Ok(0) && are_whole(&pipes) { 0 } else { 1 })
        }
        _ => Ok(2),
    };
    result.unwrap_or(1)
}

/// Started by a program with an environment, it starts another one without a word about that.
pub fn another_says() -> i32 {
    match process::spawn(env::path(), &["pipes", "says"], true).and_then(pass_on) {
        Ok(true) => 0,
        _ => 1,
    }
}

type Part = fn() -> Result<bool, Error>;

/// Does all of it.
pub fn in_every_way() -> i32 {
    let parts: [(&str, Part); 11] = [
        ("a pipe with both ends in one program", both_ends),
        ("a pipe that gives a line at a time", by_lines),
        ("threads at both ends", threads_together),
        ("what cannot be asked of a pipe", refusals),
        ("a wait ends when something happens", waits),
        ("thousands of waits", to_and_fro),
        ("one of two programs goes", ends),
        ("hundreds of pipes", hundreds),
        ("megabytes through two programs and back", megabytes),
        ("the folder and the environment of a program", what_it_gets),
        ("files that a program is given", files_handed_on),
    ];
    let mut good = true;
    for (what, part) in parts {
        let result = part();
        match result {
            Ok(true) => println!("faults: {what}: as it should be"),
            Ok(false) => println!("faults: {what}: NOT AS IT SHOULD BE"),
            Err(error) => println!("faults: {what}: NOT AS IT SHOULD BE ({})", error.message()),
        }
        good &= result == Ok(true);
    }
    println!("faults: {}", if good { "every pipe was as it should be, and I am still here." } else { "NOT EVERY PIPE WAS AS IT SHOULD BE." });
    if good { 0 } else { 3 }
}

/// The same, for so many seconds at the most, whatever is being typed then.
pub fn asks_for(seconds: &str) -> i32 {
    let Ok(seconds) = seconds.parse::<u64>() else {
        println!("faults: \"{seconds}\" is not a number of seconds");
        return 2;
    };
    let clock = thread::spawn("clock", move || {
        let _ = time::sleep_ms(seconds.saturating_mul(1000));
        println!("Too late.");
        process::exit(1);
    });
    if clock.is_err() { 1 } else { asks() }
}

/// Asks for names until there are no more, as programs do that somebody uses at the prompt.
pub fn asks() -> i32 {
    let input = io::stdin();
    println!("faults: {}", if input.is_terminal() { "somebody can type for me" } else { "nobody types for me" });
    let mut names = 0;
    loop {
        print!("Your name? ");
        match input.read_line() {
            Ok(Some(name)) => {
                names += 1;
                println!("Hello {name}, you are number {names}.");
            }
            Ok(None) => {
                println!("Those were {names}.");
                return 0;
            }
            Err(error) => {
                println!("faults: {}", error.message());
                return 1;
            }
        }
    }
}
