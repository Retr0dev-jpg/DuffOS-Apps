//! A sample DuffOS program that plays tones.
//!
//! ```text
//! beep.app [<Hz> [<ms> [<level>]]]   plays a tone: 440 Hz for 500 ms, half as
//!                                    loud as can be, if nothing else is said
//! beep.app long <Hz>                 plays until Ctrl+C, or until somebody
//!                                    ends the program
//! beep.app rate <Hz> <rate>          plays a tone that has so many numbers a
//!                                    second, and not the 48,000 of the system
//! beep.app stop <Hz>                 plays, stops for half a second, goes on,
//!                                    and throws the rest away
//! beep.app late <Hz>                 brings only half of what is played
//! beep.app hang <Hz>                 plays a moment and then does nothing at
//!                                    all, until somebody ends the program
//! beep.app leave <Hz>                plays and ends without waiting
//! beep.app crash <Hz>                plays, and then does what a program may
//!                                    not do
//! beep.app streams                   plays as many sounds at once as the
//!                                    system takes
//! beep.app list                      says what plays, and who
//! ```

#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::hint::black_box;

use duffos_sdk::lang::{tf, tr};
use duffos_sdk::sound::tone::{self, Note, Shape, Side};
use duffos_sdk::sound::{self, Frame, Gain, Kind, Output, RATE};
use duffos_sdk::{Error, env, println, time};

duffos_sdk::program! {
    main: main,
    id: "beep",
    name: "Beep",
    version: env!("CARGO_PKG_VERSION"),
}

/// The middle A of a piano.
const HERTZ: u32 = 440;
const MS: u32 = 500;
const LEVEL: u8 = 50;
/// How much of a tone is made at once, in milliseconds. It is a whole number of swings
/// for every whole number of hertz.
const PIECE_MS: u16 = 1_000;

/// A tone that is as loud from its beginning to its end.
fn tone(hertz: u32, ms: u16) -> Vec<Frame> {
    tone_of(hertz * 100, ms)
}

/// The same with the pitch in hundredths of a hertz.
fn tone_of(pitch: u32, ms: u16) -> Vec<Frame> {
    let note = Note { pitch, ms, loudness: Gain::FULL, shape: Shape::Held, side: Side::Both };
    let mut frames = Vec::new();
    tone::play(&[note], &mut frames);
    frames
}

/// So many milliseconds in frames of the system.
fn frames_of(ms: u64) -> u64 {
    ms * u64::from(RATE) / 1_000
}

/// Says how it went, once a sound was heard to its end.
fn report(output: &Output) -> Result<(), Error> {
    let state = output.state()?;
    let ms = state.heard * 1_000 / u64::from(RATE);
    match state.missed {
        0 => println!("{}", tf!("Played {ms} ms.", ms = ms)),
        missed => println!("Played {ms} ms; {missed} frames were missing in the middle."),
    }
    if !state.is_heard {
        println!("{}", tr("Nobody hears it: this computer has no device that plays, or none that DuffOS knows."));
    }
    Ok(())
}

fn play(hertz: u32, ms: u32, level: u8) -> Result<(), Error> {
    println!("{}", tf!("Playing {hertz} Hz", hertz = hertz));
    let mut output = Output::open(RATE, 2)?;
    output.set_level(level)?;
    let mut left = ms;
    while left > 0 {
        let piece = left.min(u16::MAX.into()) as u16;
        output.write_frames(&tone(hertz, piece))?;
        left -= u32::from(piece);
    }
    output.finish()?;
    report(&output)
}

fn long(hertz: u32) -> Result<(), Error> {
    println!("{}", tf!("Playing {hertz} Hz", hertz = hertz));
    let mut output = Output::open(RATE, 2)?;
    output.set_level(LEVEL)?;
    // The middle of a longer tone, so that the pieces join without a gap.
    let whole = tone(hertz, 3 * PIECE_MS);
    let piece = &whole[frames_of(PIECE_MS.into()) as usize..][..frames_of(PIECE_MS.into()) as usize];
    loop {
        output.write_frames(piece)?;
    }
}

/// The same tone, made for another rate: played by the frames of the system it would be
/// a tone of `48,000 / rate` times as many hertz. It lasts two seconds.
fn at_rate(hertz: u32, rate: u32) -> Result<(), Error> {
    println!("Playing {hertz} Hz, made of {rate} numbers a second.");
    let mut output = Output::open(rate, 1)?;
    output.set_level(LEVEL)?;
    let pitch = u64::from(hertz) * 100 * u64::from(RATE) / u64::from(rate);
    let count = 2 * rate as usize;
    let ms = (count as u64 * 1_000).div_ceil(RATE.into());
    let samples: Vec<i16> = tone_of(pitch as u32, ms as u16).iter().take(count).map(|frame| frame[0]).collect();
    output.write(&samples)?;
    output.finish()?;
    report(&output)
}

fn stop(hertz: u32) -> Result<(), Error> {
    let mut output = Output::open(RATE, 2)?;
    output.set_level(LEVEL)?;
    // All of it is in the queue before it stops.
    output.write_frames(&tone(hertz, 300))?;
    let _ = time::sleep_ms(100);
    output.pause()?;
    let _ = time::sleep_ms(200);
    let stopped = output.state()?;
    let _ = time::sleep_ms(300);
    let later = output.state()?;
    println!("Stopped: {} frames wait, and later {}.", stopped.waiting, later.waiting);
    output.go_on()?;
    let _ = time::sleep_ms(50);
    output.throw_away()?;
    output.finish()?;
    let end = output.state()?;
    let all = frames_of(300);
    println!("Thrown away: {} frames were heard of {all}, {} wait.", end.heard, end.waiting);
    let is_right = stopped.is_paused
        && stopped.waiting == later.waiting
        && later.waiting > 0
        && end.waiting == 0
        && end.heard < all
        && end.missed == 0;
    println!("{}", if is_right { "Stopping, going on and throwing away work." } else { "beep: THAT WAS WRONG." });
    Ok(())
}

fn late(hertz: u32) -> Result<(), Error> {
    println!("Playing {hertz} Hz, half of what is needed.");
    let mut output = Output::open(RATE, 2)?;
    output.set_level(LEVEL)?;
    let started = time::uptime_ms();
    let whole = tone(hertz, 4 * PIECE_MS);
    // 20 ms of it every 40 ms, for four seconds.
    for piece in whole.chunks(frames_of(20) as usize).skip(50).take(100) {
        output.write_frames(piece)?;
        let _ = time::sleep_ms(40);
    }
    println!("That took {} ms.", time::uptime_ms() - started);
    output.finish()?;
    report(&output)
}

fn hang(hertz: u32) -> Result<(), Error> {
    let mut output = Output::open(RATE, 2)?;
    output.set_level(LEVEL)?;
    output.write_frames(&tone(hertz, 300))?;
    println!("Playing {hertz} Hz for 300 ms, and then nothing, for ever.");
    loop {
        let _ = time::sleep_ms(60_000);
    }
}

fn leave(hertz: u32) -> Result<(), Error> {
    let mut output = Output::open(RATE, 2)?;
    output.set_level(LEVEL)?;
    output.write_frames(&tone(hertz, 300))?;
    println!("Leaving with 300 ms of {hertz} Hz on the way.");
    Ok(())
}

fn crash(hertz: u32) -> Result<(), Error> {
    let mut output = Output::open(RATE, 2)?;
    output.set_level(LEVEL)?;
    output.write_frames(&tone(hertz, 300))?;
    println!("Writing where nothing is, with 300 ms of {hertz} Hz on the way.");
    // SAFETY: there is none: nothing is mapped at this address, and the system ends the
    // program for it. That is what this is for.
    unsafe { black_box(8 as *mut u8).write_volatile(1) };
    Ok(())
}

fn streams() -> Result<(), Error> {
    let mut outputs = Vec::new();
    loop {
        match Output::open(RATE, 2) {
            Ok(output) => outputs.push(output),
            Err(Error::TooManyOpen) => break,
            Err(error) => return Err(error),
        }
    }
    println!("{} sounds at once, and no more.", outputs.len());
    // The notes of a chord, one from each.
    for (number, output) in outputs.iter_mut().enumerate() {
        output.set_level(20)?;
        output.write_frames(&tone(400 + 100 * number as u32, 300))?;
    }
    let own = sound::list()?.iter().filter(|source| source.kind == Kind::Program(env::program())).count();
    println!("Of all sounds, {own} belong to me.");
    for output in &mut outputs {
        output.finish()?;
    }
    let heard: u64 = outputs.iter().filter_map(|output| output.state().ok()).map(|state| state.heard).sum();
    println!("They were heard for {} ms together.", heard * 1_000 / u64::from(RATE));
    Ok(())
}

fn list() -> Result<(), Error> {
    let entries = sound::list()?;
    if entries.is_empty() {
        println!("Nothing plays, and there is nothing to play on.");
    }
    for entry in entries {
        match entry.kind {
            Kind::Plays => println!("Plays: {}{}", entry.name, if entry.is_in_use { " (in use)" } else { "" }),
            Kind::Records => println!("Records: {}{}", entry.name, if entry.is_in_use { " (in use)" } else { "" }),
            Kind::Program(program) => println!("Program {program} plays: {}, level {}", entry.name, entry.level),
        }
    }
    Ok(())
}

/// A number from the arguments, up to `most`.
fn number(text: &str, most: u32) -> Option<u32> {
    text.parse().ok().filter(|number| (1..=most).contains(number))
}

/// What the arguments ask for; `None` if that cannot be understood.
fn run(arguments: &[&str]) -> Option<Result<(), Error>> {
    // Higher tones cannot be played with the frames there are.
    let hertz = |text: &str| number(text, RATE / 2);
    Some(match *arguments {
        ["list"] => list(),
        ["streams"] => streams(),
        ["long", tone] => long(hertz(tone)?),
        ["rate", tone, rate] => at_rate(hertz(tone)?, number(rate, 192_000)?),
        ["stop", tone] => stop(hertz(tone)?),
        ["late", tone] => late(hertz(tone)?),
        ["hang", tone] => hang(hertz(tone)?),
        ["leave", tone] => leave(hertz(tone)?),
        ["crash", tone] => crash(hertz(tone)?),
        [] => play(HERTZ, MS, LEVEL),
        [tone] => play(hertz(tone)?, MS, LEVEL),
        [tone, ms] => play(hertz(tone)?, number(ms, 600_000)?, LEVEL),
        [tone, ms, level] => play(hertz(tone)?, number(ms, 600_000)?, level.parse().ok().filter(|&level| level <= 100)?),
        _ => return None,
    })
}

fn main() -> i32 {
    // The test build of the Command Prompt has a way to start a program that hands over all
    // words as one argument.
    let arguments: Vec<&str> = env::arguments().flat_map(str::split_whitespace).collect();
    match run(&arguments) {
        Some(Ok(())) => 0,
        // Ctrl+C, for one that would play for ever.
        Some(Err(Error::Interrupted)) => 1,
        Some(Err(error)) => {
            println!("beep: {}", error.message());
            1
        }
        None => {
            println!("{}", tr("After my name: how high in Hz, how long in ms, how loud from 0 to 100. Such as: beep 440 500 50"));
            2
        }
    }
}
