//! What is calculated: the sine, the cosine and the wave, in `f64`.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, PI, TAU};

use duffos_sdk::cpu::{self, Feature};
use duffos_sdk::float::math;

/// How many turns of a circle the curves show from left to right.
pub const TURNS: f64 = 2.0;
/// The sines the wave is made of. More would make it squarer.
const SINES: usize = 8;
/// Places of the wave that the check adds up.
const CHECKED: usize = 256;

/// The three curves at as many places as the picture is wide.
pub struct Curves {
    pub sine: Vec<f64>,
    pub cosine: Vec<f64>,
    pub wave: Vec<f64>,
    parts: Parts,
    /// Whether the processor adds the wave up four numbers at a time.
    wide: bool,
}

impl Curves {
    pub fn new() -> Self {
        Self {
            sine: Vec::new(),
            cosine: Vec::new(),
            wave: Vec::new(),
            parts: Parts::at(0, TURNS),
            wide: cpu::has(Feature::Avx2),
        }
    }

    /// What the numbers are calculated with.
    pub fn instructions(&self) -> &'static str {
        if self.wide { "AVX2" } else { "SSE2" }
    }

    /// Makes room for this many places.
    pub fn set_places(&mut self, places: usize) {
        if self.sine.len() != places {
            for curve in [&mut self.sine, &mut self.cosine, &mut self.wave] {
                *curve = vec![0.0; places];
            }
            self.parts = Parts::at(places, TURNS);
        }
    }

    /// Calculates all three after `turned` turns: the sine and the cosine have
    /// gone to the right by as much, and the wave half as far to the left.
    pub fn calculate(&mut self, turned: f64) {
        let places = self.sine.len() as f64;
        for (place, (sine, cosine)) in self.sine.iter_mut().zip(&mut self.cosine).enumerate() {
            let angle = (place as f64 / places * TURNS - turned) * TAU;
            (*sine, *cosine) = math::sincos(angle);
        }
        self.parts.add_up(turned / 2.0 * TAU, self.wide, &mut self.wave);
    }
}

/// The wave, taken apart: a square wave is a sine and then ever smaller ones,
/// each going up and down an odd number of times as often. Eight of them give
/// one with the ripples at its edges that such a sum has however long it is.
struct Parts {
    /// For each of the sines its sine and its cosine at every place.
    rows: Vec<(Vec<f64>, Vec<f64>)>,
}

/// The number that one of the sines goes up and down by.
fn frequency(part: usize) -> f64 {
    (2 * part + 1) as f64
}

impl Parts {
    fn at(places: usize, turns: f64) -> Self {
        let row = |part: usize| {
            (0..places).map(|place| math::sincos(place as f64 / places as f64 * turns * TAU * frequency(part))).unzip()
        };
        Self { rows: (0..SINES).map(row).collect() }
    }

    /// Adds the sines up, all of them moved by `angle`. That takes no further
    /// sine at any place: sin(x + a) is sin(x) cos(a) + cos(x) sin(a), and the
    /// first of each pair is in the rows.
    fn add_up(&self, angle: f64, wide: bool, into: &mut [f64]) {
        into.fill(0.0);
        for (part, (sines, cosines)) in self.rows.iter().enumerate() {
            let height = 4.0 / (PI * frequency(part));
            let (sine, cosine) = math::sincos(angle * frequency(part));
            let factors = (height * cosine, height * sine);
            if wide {
                // SAFETY: `wide` is what the processor and the system have said
                // about these instructions.
                unsafe { add_wide(sines, cosines, factors, into) };
            } else {
                add(sines, cosines, factors, into);
            }
        }
    }
}

/// Adds two rows to a third, each with a factor.
#[inline(always)]
fn add(one: &[f64], other: &[f64], factors: (f64, f64), into: &mut [f64]) {
    for ((sum, one), other) in into.iter_mut().zip(one).zip(other) {
        *sum += one * factors.0 + other * factors.1;
    }
}

/// The same, built for vectors of 256 bits: four numbers at a time in place of
/// two. The numbers come out the same to the last bit.
#[target_feature(enable = "avx2")]
fn add_wide(one: &[f64], other: &[f64], factors: (f64, f64), into: &mut [f64]) {
    add(one, other, factors, into);
}

/// A calculation whose result is known, because it is always the same one.
///
/// Its numbers go through the registers that every program uses, in turns that
/// the system decides. If another program could change them, or the system lost
/// one, the result would be another one.
pub struct Check {
    parts: Parts,
    /// Where the wave stands, which another copy of this program chooses
    /// otherwise.
    angle: f64,
    wide: bool,
    wave: Vec<f64>,
    /// The result of the first time.
    pub first: f64,
    /// How often it was the same.
    pub times: u32,
}

impl Check {
    pub fn new(angle: f64) -> Self {
        let mut check = Self {
            parts: Parts::at(CHECKED, 1.0),
            angle,
            wide: false,
            wave: vec![0.0; CHECKED],
            first: 0.0,
            times: 0,
        };
        check.first = check.result();
        check.wide = cpu::has(Feature::Avx2);
        check
    }

    /// The wave added up from its lowest place to half a turn behind it, and
    /// what sine and cosine say about each other at each place.
    fn result(&mut self) -> f64 {
        self.parts.add_up(self.angle, self.wide, &mut self.wave);
        self.wave.iter().enumerate().fold(0.0, |sum, (place, &height)| {
            let (sine, cosine) = math::sincos(self.angle + place as f64 / CHECKED as f64 * FRAC_PI_2);
            sum + height * sine + math::sqrt(sine * sine + cosine * cosine)
        })
    }

    /// Calculates it once more. Returns whether the result is the first one, to
    /// the last bit.
    pub fn again(&mut self) -> bool {
        let same = self.result().to_bits() == self.first.to_bits();
        self.times += u32::from(same);
        same
    }
}
