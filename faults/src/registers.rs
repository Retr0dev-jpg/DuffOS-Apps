//! The registers for floating-point numbers and vectors.
//!
//! This program is built without the instructions that use them, like all of
//! its kind. So whatever it puts there itself stays there while it does other
//! things, as long as the system sees to it: other programs run on the same
//! processor in between, and the kernel does.
//!
//! The registers are filled and read all at once, with the instructions that
//! the kernel uses to put them away. A program may run them as well; they work
//! on a block of memory, in which each register has its place.

use alloc::vec;
use alloc::vec::Vec;
use core::arch::asm;
use core::hint::black_box;
use core::iter;
use core::ops::Range;

use duffos_sdk::process::{self, Exit};
use duffos_sdk::{env, println, thread, time};

/// How long both copies keep their numbers.
const KEEP_MS: u64 = 600;
/// Turns of a loop that calls nothing, between two looks at the registers. The
/// processor is taken away from the program in the middle of it now and then.
const TURNS: u32 = 200_000;

/// The control register of the x87 unit in a new program, and the one of SSE:
/// every exception is masked, and results are rounded to the nearest number.
const USUAL_CONTROL: u16 = 0x037F;
const USUAL_MXCSR: u32 = 0x1F80;
/// The bits of MXCSR that say what to report. All are set as long as the
/// numbers mean nothing.
const MXCSR_MASKS: u32 = 0x1F80;

/// Where things stand in the block that the processor fills.
mod place {
    pub const CONTROL: usize = 0;
    /// One bit for each of the x87 registers that is in use.
    pub const TAGS: usize = 4;
    pub const MXCSR: usize = 24;
    /// Eight registers of ten bytes, sixteen bytes apart.
    pub const X87: usize = 32;
    /// Sixteen registers of sixteen bytes.
    pub const SSE: usize = 160;
    pub const SSE_END: usize = 416;
    /// What `fxsave` fills.
    pub const LEGACY_END: usize = 512;
    /// Which parts the block holds, for `xrstor`.
    pub const PARTS: usize = 512;
    pub const HEADER_END: usize = 576;
}

/// Sixty-four bytes that begin at a multiple of 64, as the instructions want it.
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct Line([u8; 64]);

/// Everything that is in the registers.
struct Registers {
    lines: Vec<Line>,
}

impl Registers {
    fn bytes(&self) -> &[u8] {
        // SAFETY: the lines lie one after the other, without a gap.
        unsafe { core::slice::from_raw_parts(self.lines.as_ptr().cast(), self.lines.len() * 64) }
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `self` is borrowed for writing.
        unsafe { core::slice::from_raw_parts_mut(self.lines.as_mut_ptr().cast(), self.lines.len() * 64) }
    }

    fn control(&self) -> u16 {
        let at = place::CONTROL;
        u16::from_le_bytes([self.bytes()[at], self.bytes()[at + 1]])
    }

    fn mxcsr(&self) -> u32 {
        let mut value = [0; 4];
        value.copy_from_slice(&self.bytes()[place::MXCSR..place::MXCSR + 4]);
        u32::from_le_bytes(value)
    }
}

/// Asks the processor. The second value is the second register, and so on.
fn cpuid(leaf: u32, part: u32) -> [u32; 4] {
    let (eax, ebx, ecx, edx): (u32, u32, u32, u32);
    // SAFETY: every 64-bit processor has the instruction. The compiler keeps
    // RBX for itself, so it is put back.
    unsafe {
        asm!(
            "mov {tmp:r}, rbx",
            "cpuid",
            "xchg {tmp:r}, rbx",
            tmp = out(reg) ebx,
            inout("eax") leaf => eax,
            inout("ecx") part => ecx,
            out("edx") edx,
            options(nomem, nostack, preserves_flags)
        );
    }
    [eax, ebx, ecx, edx]
}

/// What the system lets programs use.
struct Usable {
    /// The parts by their bits in XCR0; zero if the system does not use
    /// `xsave`. Then there are x87 and SSE.
    parts: u64,
    /// Where each part beyond those is in the block.
    places: Vec<Range<usize>>,
    /// Bytes of the whole block.
    bytes: usize,
}

impl Usable {
    fn ask() -> Self {
        // The system has switched `xsave` on.
        let has_xsave = cpuid(1, 0)[2] & 1 << 27 != 0;
        if !has_xsave {
            return Self { parts: 0, places: Vec::new(), bytes: place::LEGACY_END };
        }
        let (low, high): (u32, u32);
        // SAFETY: the instruction is there, and reads a register that tells
        // which parts are in use.
        unsafe { asm!("xgetbv", in("ecx") 0, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags)) };
        let parts = u64::from(high) << 32 | u64::from(low);
        let places: Vec<Range<usize>> = (2..63)
            .filter(|part| parts & 1 << part != 0)
            .map(|part| cpuid(0xD, part))
            .map(|[length, start, ..]| start as usize..(start + length) as usize)
            .collect();
        let bytes = places.iter().map(|place| place.end).max().unwrap_or(place::HEADER_END);
        Self { parts, places, bytes }
    }

    /// The names of the parts.
    fn names(&self) -> &'static str {
        match self.parts & 0b1110_0100 {
            0 => "x87 and SSE",
            0b100 => "x87, SSE and AVX",
            _ => "x87, SSE, AVX and AVX-512",
        }
    }

    /// An empty block.
    fn empty(&self) -> Registers {
        Registers { lines: vec![Line([0; 64]); self.bytes.div_ceil(64)] }
    }

    /// Copies what is in the registers.
    fn read(&self) -> Registers {
        let mut found = self.empty();
        let block = found.lines.as_mut_ptr();
        // SAFETY: the block begins at a multiple of 64 and has the length that
        // the processor says it fills.
        unsafe {
            if self.parts == 0 {
                asm!("fxsave64 [{}]", in(reg) block, options(nostack, preserves_flags));
            } else {
                asm!("xsave64 [{}]", in(reg) block, in("eax") u32::MAX, in("edx") u32::MAX, options(nostack, preserves_flags));
            }
        }
        found
    }

    /// Fills the registers.
    fn write(&self, wanted: &Registers) {
        let block = wanted.lines.as_ptr();
        // SAFETY: the block is as above. Nothing else in this program uses the
        // registers. What is in the block are numbers, and control registers
        // with values that the processor takes.
        unsafe {
            if self.parts == 0 {
                asm!("fxrstor64 [{}]", in(reg) block, options(nostack, preserves_flags));
            } else {
                asm!("xrstor64 [{}]", in(reg) block, in("eax") u32::MAX, in("edx") u32::MAX, options(nostack, preserves_flags));
            }
        }
    }

    /// The bytes of the block that are registers with numbers in them.
    fn numbers(&self) -> impl Iterator<Item = Range<usize>> {
        (0..8)
            .map(|register| place::X87 + register * 16)
            .map(|start| start..start + 10)
            .chain(iter::once(place::SSE..place::SSE_END))
            .chain(self.places.iter().cloned())
    }

    /// A number for every register, and other ones for each `seed`.
    fn filled(&self, seed: u64) -> Registers {
        let mut wanted = self.empty();
        let mut state = seed;
        for place in self.numbers() {
            for byte in &mut wanted.bytes_mut()[place] {
                // A step of a generator with 64 bits, of which the highest are
                // the best ones.
                state = state.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
                *byte = (state >> 56) as u8;
            }
        }
        let round = (seed % 4) as u32;
        let bytes = wanted.bytes_mut();
        // How results are rounded is up to the program, too.
        let control = USUAL_CONTROL | (round as u16) << 10;
        bytes[place::CONTROL..place::CONTROL + 2].copy_from_slice(&control.to_le_bytes());
        bytes[place::TAGS] = 0xFF;
        let mxcsr = MXCSR_MASKS | round << 13;
        bytes[place::MXCSR..place::MXCSR + 4].copy_from_slice(&mxcsr.to_le_bytes());
        if self.parts != 0 {
            bytes[place::PARTS..place::PARTS + 8].copy_from_slice(&self.parts.to_le_bytes());
        }
        wanted
    }

    /// Whether two blocks hold the same numbers, and the same rules for
    /// calculating. The rest of the block is of no use to a program: where the
    /// last x87 instruction was, for instance.
    fn same(&self, one: &Registers, other: &Registers) -> bool {
        one.control() == other.control()
            && one.mxcsr() == other.mxcsr()
            && one.bytes()[place::TAGS] == other.bytes()[place::TAGS]
            && self.numbers().all(|place| one.bytes()[place.clone()] == other.bytes()[place])
    }

    /// Bytes of numbers there are.
    fn number_bytes(&self) -> usize {
        self.numbers().map(|place| place.len()).sum()
    }

    /// Whether the registers are as a new program is to find them.
    fn are_clean(&self, found: &Registers) -> bool {
        found.control() == USUAL_CONTROL
            && found.mxcsr() == USUAL_MXCSR
            && found.bytes()[place::TAGS] == 0
            && self.numbers().all(|place| found.bytes()[place].iter().all(|&byte| byte == 0))
    }

    /// Fills the registers and looks at them after a while, again and again and
    /// with new numbers each time: older ones of this program would be as wrong
    /// as those of another one. Returns how often they were as they had to be,
    /// or `None` once they were not.
    fn keep(&self, copy: u64) -> Option<u32> {
        let end = time::uptime_ms() + KEEP_MS;
        let mut looks = 0;
        while time::uptime_ms() < end {
            let wanted = self.filled(u64::from(looks) * 2 + copy);
            self.write(&wanted);
            for turn in 0..TURNS {
                black_box(turn);
            }
            // Another task runs after each of these for certain.
            match looks % 8 {
                3 => time::yield_now(),
                7 => time::sleep_ms(10).ok()?,
                _ => {}
            }
            if !self.same(&self.read(), &wanted) {
                return None;
            }
            looks += 1;
        }
        Some(looks)
    }
}

/// Looks whether the registers are clean, starts another copy of this program,
/// and keeps numbers in them while that one keeps others.
pub fn keep() -> i32 {
    let usable = Usable::ask();
    if !usable.are_clean(&usable.read()) {
        println!("faults: SOMEBODY LEFT NUMBERS IN MY REGISTERS.");
        return 3;
    }
    println!("faults: nobody has left anything in the registers for vectors.");
    let other = match process::spawn(env::path(), &["vector", "other"], true) {
        Ok(other) => other,
        Err(error) => {
            println!("faults: the other program did not start: {}", error.message());
            return 1;
        }
    };
    println!(
        "faults: I put {} bytes of numbers into them ({}), and another program puts others there.",
        usable.number_bytes(),
        usable.names()
    );
    let mine = usable.keep(0);
    let end = other.wait();
    let Some(looks) = mine else {
        println!("faults: SOMEBODY CHANGED MY REGISTERS.");
        return 3;
    };
    println!("faults: I looked {looks} times, and mine were all there.");
    match end {
        Ok(Exit::Exited(0)) => {
            println!("faults: so were those of the other one.");
            0
        }
        Ok(Exit::Exited(3)) => {
            println!("faults: THE OTHER ONE DID NOT FIND ITS OWN.");
            3
        }
        end => {
            println!("faults: the other program did not come to its end ({end:?}).");
            1
        }
    }
}

/// The same with four threads of this program, each of which finds clean registers and has
/// numbers of its own in them.
pub fn keep_in_threads() -> i32 {
    const THREADS: u64 = 4;
    let started: Result<Vec<_>, _> = (0..THREADS)
        .map(|own| {
            thread::spawn("registers", move || {
                let usable = Usable::ask();
                let are_clean = usable.are_clean(&usable.read());
                (are_clean, usable.keep(own))
            })
        })
        .collect();
    let threads = match started {
        Ok(threads) => threads,
        Err(error) => {
            println!("faults: a thread did not start: {}", error.message());
            return 1;
        }
    };
    println!("faults: {THREADS} threads put {} bytes of numbers into the registers, each other ones.", Usable::ask().number_bytes());
    let (mut all_clean, mut all_kept, mut looks) = (true, true, 0);
    for thread in threads {
        let (are_clean, kept) = thread.join();
        all_clean &= are_clean;
        all_kept &= kept.is_some();
        looks += kept.unwrap_or(0);
    }
    if !all_clean {
        println!("faults: SOMEBODY LEFT NUMBERS IN THE REGISTERS OF A NEW THREAD.");
        return 3;
    }
    if !all_kept {
        println!("faults: SOMEBODY CHANGED THE REGISTERS OF A THREAD.");
        return 3;
    }
    println!("faults: they looked {looks} times, and each found its own.");
    0
}

/// The other copy. Its end says how it went.
pub fn keep_others() -> i32 {
    let usable = Usable::ask();
    if usable.are_clean(&usable.read()) && usable.keep(1).is_some() { 0 } else { 3 }
}

/// Divides by zero with an SSE instruction, after asking to be stopped for that.
/// Without asking the result is infinity, and nothing happens.
pub fn sse_division() -> i32 {
    let mxcsr = USUAL_MXCSR & !(1 << 9);
    // SAFETY: nothing else in this program uses the registers. The division is
    // expected to end the program.
    unsafe {
        asm!(
            "ldmxcsr [{mxcsr}]",
            "cvtsi2sd xmm0, {one}",
            "xorpd xmm1, xmm1",
            "divsd xmm0, xmm1",
            mxcsr = in(reg) &raw const mxcsr,
            one = in(reg) 1u64,
            options(nostack)
        );
    }
    println!("faults: I DIVIDED BY ZERO, ALTHOUGH I HAD ASKED TO BE STOPPED.");
    3
}

/// The same with the x87 unit. It reports a mistake when the next instruction
/// asks for the result.
pub fn x87_division() -> i32 {
    let control = USUAL_CONTROL & !(1 << 2);
    // SAFETY: as above.
    unsafe {
        asm!(
            "fldcw [{control}]",
            "fld1",
            "fldz",
            "fdivp",
            "fwait",
            control = in(reg) &raw const control,
            options(nostack)
        );
    }
    println!("faults: I DIVIDED BY ZERO, ALTHOUGH I HAD ASKED TO BE STOPPED.");
    3
}
