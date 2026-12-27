//! `malloc` and what belongs to it.
//!
//! The memory comes from the allocator of the SDK, which wants to be told how large a piece was when it gets it
//! back. C does not say that, so it stands in front of each piece, in 16 bytes, because what is behind them has
//! to begin at a multiple of 16.
//!
//! Most pieces do not go back there when the program gives them back, but wait here for the next one of the same size.
//! The allocator of the SDK keeps what is free as a list in the order of the addresses, and goes through it from
//! the front each time: good for a program that asks for little at a time, and very slow for one that
//! has tens of thousands of things and gives them back in any order, as an interpreter does. Small pieces have
//! any size; of the larger ones there are four sizes from each power of two to the next, for what
//! waits to fit again.
//!
//! Only if there is no memory left what waits goes back, so that something larger can be made of it. It goes in
//! the order of the addresses, from the last one on: each piece is then in front of all the others in the list of the SDK,
//! which does not have to look for its place. In any other order half a million small things would take hours.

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

/// Up to this a whole piece has any size, in steps of 16 bytes.
const SMALL_BYTES: usize = 1024;
/// The largest whole piece that waits here for the next one of its size.
const MOST_WAITING_BYTES: usize = 128 * 1024;
const SMALL_SIZES: usize = SMALL_BYTES / USUAL_ALIGNMENT + 1;
/// So many sizes of larger pieces there are until one is twice as large.
const STEPS: usize = 4;
const SIZES: usize = SMALL_SIZES + STEPS * (MOST_WAITING_BYTES / SMALL_BYTES).ilog2() as usize;

/// A piece that nobody has, in a list of those of the same size, or of all of them. The smallest one has room for this.
#[repr(C)]
struct Free {
    next: *mut Free,
    /// What stands there in the front as well. The mark in it says that nobody has the piece.
    _front: u64,
    whole: usize,
}

const _: () = assert!(core::mem::offset_of!(Free, _front) == core::mem::offset_of!(Front, alignment));
const _: () = assert!(size_of::<Free>() <= FRONT_BYTES + USUAL_ALIGNMENT);

only! {
    /// The first free piece of each size.
    static WAITING: [*mut Free; SIZES] = [null_mut(); SIZES];
}

/// How far the sizes are from each other where a larger piece is, and the power of two that they begin at.
fn step_at(whole: usize) -> (usize, usize) {
    let from = 1 << (whole - 1).ilog2();
    (from / STEPS, from)
}

/// The next size that there is, for a piece that has the usual alignment.
fn size_for(whole: usize) -> usize {
    if whole > SMALL_BYTES && whole <= MOST_WAITING_BYTES { whole.next_multiple_of(step_at(whole).0) } else { whole }
}

/// Which list a piece of one of these sizes waits in, if it waits.
fn list_of(whole: usize, alignment: usize) -> Option<usize> {
    if alignment != USUAL_ALIGNMENT || whole > MOST_WAITING_BYTES {
        return None;
    }
    if whole <= SMALL_BYTES {
        return Some(whole / USUAL_ALIGNMENT);
    }
    let (step, from) = step_at(whole);
    Some(SMALL_SIZES + STEPS * (from / SMALL_BYTES).ilog2() as usize + (whole - from) / step - 1)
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
    // At least one step, where a piece that waits has its size.
    let whole = bytes.max(1).checked_next_multiple_of(USUAL_ALIGNMENT)?.checked_add(front)?;
    let whole = if alignment == USUAL_ALIGNMENT { size_for(whole) } else { whole };
    (whole <= isize::MAX as usize / 2).then_some(whole)
}

/// Takes a piece from the SDK. If there is no memory, what waits here is given back first, and it is asked again.
fn fetch(whole: usize, alignment: usize) -> Option<*mut u8> {
    let layout = Layout::from_size_align(whole, alignment).ok()?;
    // SAFETY: the layout has a size: that of the front, and more.
    let ask = || Some(unsafe { system::memory(layout) }).filter(|start| !start.is_null());
    let give_back_and_ask = |least| {
        give_back(least);
        ask()
    };
    // Something small has room in what is left of others. Nothing larger has, and the SDK
    // would go through all these scraps from then on whenever it is asked for something.
    ask()
        .or_else(|| give_back_and_ask(SMALL_BYTES + 1))
        .or_else(|| if whole <= SMALL_BYTES { give_back_and_ask(0) } else { None })
}

/// Gives back to the SDK what waits here. Pieces that have less than `least` bytes together with those right beside
/// them go on waiting.
fn give_back(least: usize) {
    let mut rest = take_all_waiting();
    while !rest.is_null() {
        // SAFETY: these are pieces that nobody has, each with its size and the address of the next one. Each came from
        // `fetch` with this size and the usual alignment, and is not looked at any more when it is given away.
        unsafe {
            let (mut bytes, mut first, mut next) = ((*rest).whole, rest, (*rest).next);
            while !next.is_null() && next.byte_add((*next).whole) == first {
                bytes += (*next).whole;
                (first, next) = (next, (*next).next);
            }
            while rest != next {
                let Free { next: following, whole, .. } = rest.read();
                match list_of(whole, USUAL_ALIGNMENT) {
                    Some(list) if bytes < least => wait(rest.cast(), whole, list),
                    _ => system::give_back(rest.cast(), Layout::from_size_align_unchecked(whole, USUAL_ALIGNMENT)),
                }
                rest = following;
            }
        }
    }
}

/// Takes everything out of the lists, and makes one of it in the order of the addresses. The last one is the first.
fn take_all_waiting() -> *mut Free {
    // How it goes: the list with the number n is empty or has two to the power of n pieces, and two of the same length
    // become one of the next. No memory is needed for this, and there is none.
    let mut sorted: [*mut Free; usize::BITS as usize] = [null_mut(); usize::BITS as usize];
    for list in 0..SIZES {
        while let Some(piece) = take_waiting(list) {
            let mut run = piece.cast::<Free>();
            // SAFETY: nobody has the piece, and the lists here have nothing else in them.
            unsafe {
                (*run).next = null_mut();
                for place in &mut sorted {
                    if place.is_null() {
                        *place = run;
                        break;
                    }
                    run = one_of(core::mem::replace(place, null_mut()), run);
                }
            }
        }
    }
    // SAFETY: as above.
    sorted.into_iter().fold(null_mut(), |all, run| unsafe { one_of(run, all) })
}

/// Makes one list of two that are in the order of the addresses, the last one first.
///
/// # Safety
///
/// Nobody has the pieces in them.
unsafe fn one_of(mut one: *mut Free, mut other: *mut Free) -> *mut Free {
    let mut first: *mut Free = null_mut();
    let mut end = &raw mut first;
    // SAFETY: the caller's promise. `end` is where the address of the next piece belongs: here, or in the last one.
    unsafe {
        while !one.is_null() && !other.is_null() {
            let from = if one > other { &mut one } else { &mut other };
            let piece = *from;
            *from = (*piece).next;
            end.write(piece);
            end = &raw mut (*piece).next;
        }
        end.write(if one.is_null() { other } else { one });
    }
    first
}

/// Takes a piece out of this list: where its front is.
fn take_waiting(list: usize) -> Option<*mut u8> {
    // SAFETY: no reference to the lists outlives a line here. Each piece in one was put there by `wait`, and
    // holds the address of the next.
    unsafe {
        let list = (&raw mut (*WAITING.place())[list]).cast::<*mut Free>();
        let first = list.read();
        if first.is_null() {
            return None;
        }
        list.write((*first).next);
        Some(first.cast())
    }
}

/// Puts a piece into the list of its size.
///
/// # Safety
///
/// It came from `fetch` with this size and the usual alignment, and nobody uses it any more.
unsafe fn wait(start: *mut u8, whole: usize, list: usize) {
    // SAFETY: the caller's promise, and as in `take_waiting`.
    unsafe {
        let list = (&raw mut (*WAITING.place())[list]).cast::<*mut Free>();
        let piece = start.cast::<Free>();
        // The mark between the two stays, for a program that gives the piece back again.
        (*piece).next = list.read();
        (*piece).whole = whole;
        list.write(piece);
    }
}

/// Memory for the program, with anything in it. Zero, and `errno`, if there is none.
fn give(bytes: usize, alignment: usize) -> *mut u8 {
    let whole = whole_bytes(bytes, alignment);
    let start = whole.and_then(|whole| {
        list_of(whole, alignment).and_then(take_waiting).or_else(|| fetch(whole, alignment))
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
        match list_of(whole, alignment) {
            Some(list) => wait(start, whole, list),
            None => system::give_back(start, Layout::from_size_align_unchecked(whole, alignment)),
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
        give_back(0);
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
        give_back(0);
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
        give_back(0);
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
    fn every_size_has_its_list() {
        let mut lists = Vec::new();
        let mut whole = 2 * USUAL_ALIGNMENT;
        while whole <= MOST_WAITING_BYTES {
            let size = size_for(whole);
            assert!(size >= whole && (size - whole) * STEPS < whole, "{whole} is {size}");
            assert_eq!(size_for(size), size);
            lists.push((list_of(size, USUAL_ALIGNMENT).unwrap(), size));
            whole += USUAL_ALIGNMENT;
        }
        lists.dedup();
        // One size for each, and none is left out but the two that are too small for anything.
        assert!(lists.iter().map(|(list, _)| *list).eq(2..SIZES));
        assert_eq!((size_for(whole), list_of(whole, USUAL_ALIGNMENT), list_of(64, 64)), (whole, None, None));
    }

    #[test]
    fn what_waits_goes_back_from_the_last_address_on_and_what_is_too_small_stays() {
        let mut chance = Chance(33);
        // SAFETY: as above. The pieces of the arena are not used by anything else, and are taken out of the lists again.
        unsafe {
            let mut pieces: Vec<*mut c_void> = (0..3000).map(|_| malloc(chance.below(4000) as usize)).collect();
            while !pieces.is_empty() {
                free(pieces.swap_remove(chance.below(pieces.len() as u64) as usize));
            }
            with(|system| system.given_back.clear());
            give_back(0);
            let given = with(|system| std::mem::take(&mut system.given_back));
            assert_eq!(given.len(), 3000);
            assert!(given.is_sorted_by(|(one, _), (next, _)| one > next));
            assert_eq!(take_all_waiting(), null_mut());

            // Four pieces, of which the last three lie side by side.
            let mut arena = vec![0u128; 256];
            let start = arena.as_mut_ptr().cast::<u8>();
            for (place, whole) in [(1024, 512), (0, 640), (1536, 448), (1984, 64)] {
                wait(start.add(place), whole, list_of(whole, USUAL_ALIGNMENT).unwrap());
            }
            give_back(1025);
            assert_eq!(with(|system| std::mem::take(&mut system.given_back)).len(), 0);
            let together: Vec<usize> = core::iter::successors(take_all_waiting().as_ref(), |piece| piece.next.as_ref())
                .map(|piece| core::ptr::from_ref(piece).addr() - start.addr())
                .collect();
            assert_eq!(together, [1984, 1536, 1024, 0]);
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
        give_back(0);
    }
}
