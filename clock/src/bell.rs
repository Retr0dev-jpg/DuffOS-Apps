//! What is heard when something rings.
//!
//! The sounds are notes that are made here, not files. They are played by a thread of their
//! own, because the window has other things to do, and what comes too late is not heard; and
//! together with whatever else is played.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use clock_alarms::loudness;
use duffos_sdk::sound::tone::{self, Note, Shape, Side};
use duffos_sdk::sound::{self, Frame, Gain, Kind, Output, RATE};
use duffos_sdk::{Error, test_line, thread, time};

/// How much is handed to the system at once: so late it can stop at the latest.
const PIECE: usize = RATE as usize / 20;
/// If there is no room for one more sound, or the device is lost, it is tried again.
const AGAIN_MS: u64 = 1000;

/// One stroke of a bell, or a pause without a pitch.
const fn stroke(hertz: u32, ms: u16) -> Note {
    Note { pitch: hertz * 100, ms, loudness: Gain::FULL, shape: Shape::Struck, side: Side::Both }
}

/// What is played over and over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tune {
    Alarm,
    Timer,
}

impl Tune {
    fn notes(self) -> &'static [Note] {
        match self {
            // Three steps upwards, and up once more.
            Tune::Alarm => {
                const {
                    &[
                        stroke(880, 350),
                        stroke(1109, 350),
                        stroke(1319, 700),
                        stroke(0, 200),
                        stroke(1109, 350),
                        stroke(1319, 900),
                        stroke(0, 650),
                    ]
                }
            }
            // Three short strokes of one pitch.
            Tune::Timer => const { &[stroke(1568, 250), stroke(1568, 250), stroke(1568, 450), stroke(0, 550)] },
        }
    }

    /// How loud it is after so many milliseconds. An alarm may have to wake somebody, and need not
    /// frighten him; whoever has set a timer waits for it.
    fn loudness(self, ms: u64) -> u8 {
        match self {
            Tune::Alarm => loudness(ms),
            Tune::Timer => 100,
        }
    }
}

/// Plays a tune until it is told to stop.
#[derive(Default)]
pub struct Bell {
    /// What plays, and the word for its thread to stop.
    playing: Option<(Tune, Arc<AtomicBool>)>,
}

impl Bell {
    /// Has this tune played from now on, or none. It goes on if it is the one that plays.
    pub fn play(&mut self, tune: Option<Tune>) {
        if self.playing.as_ref().map(|(playing, _)| *playing) == tune {
            return;
        }
        if let Some((_, stop)) = self.playing.take() {
            stop.store(true, Ordering::Relaxed);
            test_line!("clock", "the sound ends");
        }
        let Some(tune) = tune else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let word = stop.clone();
        match thread::spawn("bell", move || ring(tune, &word)) {
            // Nobody waits for the thread: it is told to stop, and does.
            Ok(_) => test_line!("clock", "the sound of {tune:?} begins"),
            Err(error) => test_line!("clock", "no sound: {}", error.message()),
        }
        self.playing = Some((tune, stop));
    }
}

fn ring(tune: Tune, stop: &AtomicBool) {
    let began = time::uptime_ms();
    let mut frames = Vec::new();
    tone::play(tune.notes(), &mut frames);
    while !stop.load(Ordering::Relaxed) {
        if play(tune, &frames, began, stop).is_err() {
            let _ = time::sleep_ms(AGAIN_MS);
        }
    }
}

/// Plays the frames over and over. Comes back without an error once it is to stop.
fn play(tune: Tune, frames: &[Frame], began: u64, stop: &AtomicBool) -> Result<(), Error> {
    let mut output = Output::open(RATE, 2)?;
    loop {
        output.set_level(tune.loudness(time::uptime_ms().saturating_sub(began)))?;
        for piece in frames.chunks(PIECE) {
            if stop.load(Ordering::Relaxed) {
                return output.throw_away();
            }
            output.write_frames(piece)?;
        }
    }
}

/// Why nobody hears what rings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silence {
    /// There is no device, or none that DuffOS knows.
    NoDevice,
    /// The user has turned the sound off, or down to nothing.
    TurnedOff,
}

/// Whether what rings now is not heard, as far as the system knows, and why.
pub fn silence() -> Option<Silence> {
    let sources = sound::list().ok()?;
    match sources.iter().find(|source| source.kind == Kind::Plays && source.is_in_use) {
        None => Some(Silence::NoDevice),
        Some(device) => device.is_silent.then_some(Silence::TurnedOff),
    }
}
