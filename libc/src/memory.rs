//! `malloc` and what belongs to it.
//!
//! The memory comes from the allocator of the SDK, which wants to be told how large a piece was when it gets it
//! back. C does not say that, so it stands in front of each piece, in 16 bytes, because what is behind them has
//! to begin at a multiple of 16.
//!
//! Small pieces do not go back there when the program gives them back, but wait here for the next one of the same size.
//! The allocator of the SDK keeps what is free as a list in the order of the addresses, and goes through it from
//! the front each time: good for a program that asks for little at a time, and very slow for one that
//! has tens of thousands of small things and gives them back in any order, as an interpreter does.
//! Only if there is no memory left everything that waits goes back, so that something larger can be
//! made of it.

use alloc::alloc::dealloc;
use core::alloc::Layout;
use core::ffi::c_void;
use core::ptr::null_mut;

use crate::error::{self, EINVAL, ENOMEM};
use crate::only::{Place, only};
use crate::print::say;
use crate::{signal, system};

/// What stands in front of a piece.
#[repr(C, align(16))]
struct Front {
    /// The size of the whole, with this and what is in front of it.
    whole: usize,
    /// It begins at a multiple of this. More than 16 means that there is as much in front of the piece.
    alignment: u32,
    /// Shows that the piece is one of these and that the program has it.
    mark: u32,
}

const FRONT_BYTES: usize = size_of::<Front>();
/// What a piece begins at a multiple of if nobody asks for more.
const USUAL_ALIGNMENT: usize = 16;

/// The largest whole piece that waits here for the next one of its size.
const SMALL_BYTES: usize = 1024;
const SIZES: usize = SMALL_BYTES / USUAL_ALIGNMENT + 1;

/// A piece that nobody has, in a list of those of the same size.
struct Free {
    next: *mut Free,
}

only! {
    /// The first free piece of each size.
    static WAITING: [*mut Free; SIZES] = [null_mut(); SIZES];
}

impl Front {
    /// The mark of a piece at this address. A pointer that never came from here has something else in front of it but for
    /// one in four thousand million times.
    fn mark_of(piece: *const u8) -> u32 {
        (piece as usize >> 4) as u32 ^ 0xD0FF_05C1
    }
}

/// How large a piece with everything has to be that the program has `bytes` of, or nothing if that is more than there
/// can be.
fn whole_bytes(bytes: usize, alignment: usize) -> Option<usize> {
    let front = alignment.max(FRONT_BYTES);
    // At least one step, where a piece that waits has the address of the next one.
    bytes.max(1).checked_next_multiple_of(USUAL_ALIGNMENT)?.checked_add(front).filter(|whole| *whole <= isize::MAX as usize / 2)
}

/// Takes a piece from the SDK. If there is no memory, what waits here is given back first, and it is asked again.
fn fetch(whole: usize, alignment: usize) -> Option<*mut u8> {
    let layout = Layout::from_size_align(whole, alignment).ok()?;
    // SAFETY: the layout has a size: that of the front, and more.
    let ask = || Some(unsafe { system::memory(layout) }).filter(|start| !start.is_null());
    ask().or_else(|| {
        give_all_back();
        ask()
    })
}

/// Gives everything back that waits here.
fn give_all_back() {
    for size in 0..SIZES {
        while let Some(start) = take_waiting(size * USUAL_ALIGNMENT) {
            // SAFETY: the piece came from `fetch` with this size and alignment, and nobody has it.
            unsafe { dealloc(start, Layout::from_size_align_unchecked(size * USUAL_ALIGNMENT, USUAL_ALIGNMENT)) };
        }
    }
}

/// Takes a piece of this size out of those that wait: where its front is.
fn take_waiting(whole: usize) -> Option<*mut u8> {
    // SAFETY: no reference to the lists outlives a line here. Each piece in one was put there by `free`, and
    // holds the address of the next.
    unsafe {
        let list = (&raw mut (*WAITING.place())[whole / USUAL_ALIGNMENT]).cast::<*mut Free>();
        let first = list.read();
        if first.is_null() {
            return None;
        }
        list.write((*first).next);
        Some(first.cast())
    }
}

/// Memory for the program, with anything in it. Zero, and `errno`, if there is none.
fn give(bytes: usize, alignment: usize) -> *mut u8 {
    let whole = whole_bytes(bytes, alignment);
    let start = whole.and_then(|whole| {
        let waits = if alignment == USUAL_ALIGNMENT && whole <= SMALL_BYTES { take_waiting(whole) } else { None };
        waits.or_else(|| fetch(whole, alignment))
    });
    let (Some(whole), Some(start)) = (whole, start) else {
        error::set(ENOMEM);
        return null_mut();
    };
    // SAFETY: the whole piece is ours, and it is larger than the front, which stands right in front
    // of what the program gets.
    unsafe {
        let piece = start.add(alignment.max(FRONT_BYTES));
        let front = Front { whole, alignment: alignment as u32, mark: Front::mark_of(piece) };
        piece.sub(FRONT_BYTES).cast::<Front>().write(front);
        piece
    }
}

/// What stands in front of a piece that the program hands back. If that is nothing of ours, the program has given
/// back something twice, or something else than it was given, or has written in front of it. What it would do from there
/// on nobody knows, so it ends.
///
/// # Safety
///
/// There are 16 bytes in front of the piece that can be read.
unsafe fn front_of(piece: *mut u8, caller: &str) -> *mut Front {
    let front = piece.wrapping_sub(FRONT_BYTES).cast::<Front>();
    // SAFETY: the caller's promise. An address that is no multiple of 16 never came from here.
    if !front.is_aligned() || unsafe { (*front).mark } != Front::mark_of(piece) {
        say(format_args!("{caller}: this memory did not come from malloc, or was given back before\n"));
        signal::end_by(signal::SIGABRT);
    }
    front
}

/// Takes back what `give` has given.
///
/// # Safety
///
/// Nobody uses it any more.
unsafe fn take_back(piece: *mut u8, caller: &str) {
    // SAFETY: the caller's promise. From here on the piece belongs to the lists or to the SDK.
    unsafe {
        let front = front_of(piece, caller);
        let Front { whole, alignment, .. } = front.read();
        (*front).mark = 0;
        let alignment = alignment as usize;
        let start = piece.sub(alignment.max(FRONT_BYTES));
        if alignment == USUAL_ALIGNMENT && whole <= SMALL_BYTES {
            let list = (&raw mut (*WAITING.place())[whole / USUAL_ALIGNMENT]).cast::<*mut Free>();
            // That takes the place of the size. The mark behind it stays, for a program that gives the piece back again.
            start.cast::<Free>().write(Free { next: list.read() });
            list.write(start.cast());
        } else {
            dealloc(start, Layout::from_size_align_unchecked(whole, alignment));
        }
    }
}

exported! {
    fn malloc(bytes: usize) -> *mut c_void {
        give(bytes, USUAL_ALIGNMENT).cast()
    }

    /// Memory for so many things, full of zeros.
    fn calloc(count: usize, bytes: usize) -> *mut c_void {
        let piece = give(count.saturating_mul(bytes), USUAL_ALIGNMENT);
        if !piece.is_null() {
            // SAFETY: the piece is so large.
            unsafe { piece.write_bytes(0, count * bytes) };
        }
        piece.cast()
    }

    /// The same memory with another size. It stays where it is if it has the size, and does not waste more than half. Less
    /// memory is always to be had: programs count on that (Lua does), so if there is no room for a smaller piece beside
    /// this one it stays as well.
    fn realloc(memory: *mut c_void, bytes: usize) -> *mut c_void {
        if memory.is_null() {
            return give(bytes, USUAL_ALIGNMENT).cast();
        }
        let piece = memory.cast::<u8>();
        // SAFETY: the caller's promise: the memory came from here, and is no longer used if it moves.
        unsafe {
            let Front { whole, alignment, .. } = front_of(piece, "realloc").read();
            let has = whole - (alignment as usize).max(FRONT_BYTES);
            if bytes <= has && has - bytes <= has / 2 {
                return memory;
            }
            let new = give(bytes, USUAL_ALIGNMENT);
            if new.is_null() {
                return if bytes <= has { memory } else { null_mut() };
            }
            new.copy_from_nonoverlapping(piece, has.min(bytes));
            take_back(piece, "realloc");
            new.cast()
        }
    }

    /// Memory that begins at a multiple of `alignment`, a power of two.
    fn aligned_alloc(alignment: usize, bytes: usize) -> *mut c_void {
        /// Nobody here has any use for more than this.
        const MOST: usize = 1 << 20;
        if !alignment.is_power_of_two() || alignment > MOST {
            error::set(EINVAL);
            return null_mut();
        }
        give(bytes, alignment.max(USUAL_ALIGNMENT)).cast()
    }

    fn free(memory: *mut c_void) {
        if !memory.is_null() {
            // SAFETY: the caller's promise.
            unsafe { take_back(memory.cast(), "free") };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{ends, with};
    use crate::tests::Chance;

    /// Asks for memory and gives it back in any order. No two pieces have a byte in common, and nothing that is in one
    /// changes before it is given back.
    #[test]
    fn pieces_of_any_size_come_and_go_in_any_order() {
        struct Piece {
            place: *mut u8,
            bytes: usize,
            filled: u8,
        }
        let is_whole = |piece: &Piece| {
            // SAFETY: the piece is so large, and all of it was written.
            unsafe { core::slice::from_raw_parts(piece.place, piece.bytes) }.iter().all(|byte| *byte == piece.filled)
        };
        let mut chance = Chance(10);
        let mut pieces: Vec<Piece> = Vec::new();
        for turn in 0..200_000 {
            let bytes = match chance.below(20) {
                0 => chance.below(100_000) as usize,
                1 => 980 + chance.below(60) as usize,
                _ => chance.below(300) as usize,
            };
            let filled = turn as u8;
            let index = chance.below(400) as usize;
            // SAFETY: what is given back was given out, and is not used any more.
            unsafe {
                if index >= pieces.len() {
                    let (place, alignment) = match chance.below(8) {
                        0 => (calloc(bytes, 1), 16),
                        1 => {
                            let alignment = 1 << chance.below(13);
                            (aligned_alloc(alignment, bytes), alignment)
                        }
                        _ => (malloc(bytes), 16),
                    };
                    assert!(!place.is_null() && (place as usize).is_multiple_of(alignment));
                    place.write_bytes(filled, bytes);
                    pieces.push(Piece { place: place.cast(), bytes, filled });
                } else if chance.below(3) == 0 {
                    let piece = &mut pieces[index];
                    let kept = piece.bytes.min(bytes);
                    piece.place = realloc(piece.place.cast(), bytes).cast();
                    piece.bytes = kept;
                    assert!(is_whole(piece));
                    piece.place.write_bytes(filled, bytes);
                    (piece.bytes, piece.filled) = (bytes, filled);
                } else {
                    let piece = pieces.swap_remove(index);
                    assert!(is_whole(&piece));
                    free(piece.place.cast());
                }
            }
        }
        assert!(pieces.iter().all(is_whole));
        // SAFETY: as above.
        pieces.into_iter().for_each(|piece| unsafe { free(piece.place.cast()) });
        give_all_back();
    }

    #[test]
    fn a_piece_is_used_again_and_zeros_are_zeros() {
        // SAFETY: here and below, what is given back was given out.
        unsafe {
            let first = malloc(100);
            first.write_bytes(7, 100);
            free(first);
            // Another size of the same step, and full of zeros although something else was there.
            let again = calloc(10, 11);
            assert_eq!(again, first);
            assert!(core::slice::from_raw_parts(again.cast::<u8>(), 110).iter().all(|byte| *byte == 0));
            // A little more has room where it is, and a little less as well. Much less moves.
            assert_eq!((realloc(again, 112), realloc(again, 60)), (again, again));
            let small = realloc(again, 20);
            assert_ne!(small, again);
            free(small);
            free(null_mut());
            let nothing = malloc(0);
            assert!(!nothing.is_null());
            free(nothing);
            free(realloc(null_mut(), 5));
        }
        give_all_back();
    }

    #[test]
    fn more_than_there_can_be_is_refused() {
        // SAFETY: as above.
        unsafe {
            for bytes in [usize::MAX, usize::MAX - 15, usize::MAX / 2, usize::MAX / 2 - 20] {
                error::set(0);
                assert_eq!((malloc(bytes), error::get()), (null_mut(), ENOMEM));
            }
            assert_eq!((calloc(usize::MAX / 2, 3), calloc(1 << 32, 1 << 32)), (null_mut(), null_mut()));
            let piece = malloc(10);
            // What was there stays if there is no room for more.
            assert!(realloc(piece, usize::MAX).is_null());
            free(piece);
            error::set(0);
            assert_eq!((aligned_alloc(3, 9), error::get()), (null_mut(), EINVAL));
            assert!(aligned_alloc(0, 9).is_null());
        }
        give_all_back();
    }

    #[test]
    fn without_any_memory_what_waits_is_used_and_less_is_still_to_be_had() {
        let has_none = |has_none| with(|system| system.has_no_memory = has_none);
        // SAFETY: as above.
        unsafe {
            let (large, small) = (malloc(5000), malloc(100));
            large.write_bytes(3, 5000);
            free(small);
            has_none(true);
            // The one of 100 bytes was given back and waits. After that there is nothing.
            assert_eq!(malloc(100), small);
            error::set(0);
            assert_eq!((malloc(100), error::get()), (null_mut(), ENOMEM));
            assert_eq!((realloc(large, 6000), realloc(large, 10)), (null_mut(), large));
            assert!(core::slice::from_raw_parts(large.cast::<u8>(), 5000).iter().all(|byte| *byte == 3));
            has_none(false);
            assert_ne!(realloc(large, 10), large);
        }
    }

    #[test]
    fn what_was_given_back_already_ends_the_program() {
        with(|system| (0..3).for_each(|_| system.begin(duffos_sdk::abi::handle::FILE, duffos_sdk::abi::handle::WRITE, b"")));
        let mut own = [0u64; 8];
        // SAFETY: nothing here is used again, and there is memory in front of all of it.
        unsafe {
            let piece = malloc(24);
            free(piece);
            assert_eq!(ends(|| take_back(piece.cast(), "free")), 134);
            assert_eq!(ends(|| take_back(own.as_mut_ptr().add(3).cast(), "free")), 134);
        }
        let words = "free: this memory did not come from malloc, or was given back before\n";
        assert_eq!(with(|system| system.written(2)), words.repeat(2));
        give_all_back();
    }
}
