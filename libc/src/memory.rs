//! `malloc` and what belongs to it.
//!
//! This is an allocator of its own. The one of the SDK keeps what is free in one list, in the order of the addresses, and goes
//! through it from the front for each request. That is good for a program that has a few thousand things. An interpreter
//! has hundreds of thousands, of many sizes, and gives them back in any order: as soon as its memory is full there are as
//! many holes in that list, and it stands still.
//!
//! The memory comes from the system in regions of 256 KiB. A region is full of pieces, one right behind the other, and
//! in front of each stand 8 bytes that say how large it is, and how large the one before it is. So whoever gives a piece back finds
//! both neighbours at once, and what of them is free becomes one piece with it: no two free pieces lie side by side. What is
//! free waits in lists by its size, and one bit for each list says whether it has something in it. So nothing here
//! takes longer the more pieces there are.
//!
//! A region that nobody has anything in goes back to the system, where something large can be made of it. One such region is
//! kept, for a program that asks for something and gives it back again and again. A piece that is larger than a quarter of a
//! region has pages of its own.

use core::ffi::c_void;
use core::ptr::{NonNull, null_mut};

use crate::error::{self, EINVAL, ENOMEM};
use crate::only::{Place, only};
use crate::print::say;
use crate::{signal, system};

/// Every size is a multiple of this, and what the program gets begins at one.
const STEP: usize = 16;
/// What the system is asked for at a time. The first 8 bytes stay free, so that what is behind the front of a piece
/// begins at a multiple of 16, and the last 8 are the [`END`].
const REGION_BYTES: usize = 256 * 1024;
/// The one piece that an empty region is.
const REGION_STEPS: usize = REGION_BYTES / STEP - 1;
/// The largest piece in a region. Whatever is larger has pages of its own: too few of them would fit in a region, and what is
/// left beside them would be lost for a program that has nothing small.
const MOST_STEPS: usize = REGION_BYTES / STEP / 4;
/// The smallest one: a free piece has room for the addresses of two others.
const LEAST_STEPS: usize = 2;

/// Up to this there is a list for each size.
const SMALL_STEPS: usize = 64;
/// From there on there are so many until a piece is twice as large.
const PARTS: usize = 16;
const LISTS: usize = SMALL_STEPS + 1 + PARTS * (REGION_STEPS.ilog2() - SMALL_STEPS.ilog2() + 1) as usize;

/// What stands in front of a piece, whoever has it.
#[repr(C, align(8))]
struct Front {
    /// The size of the piece in steps of 16 bytes, with this. (A region has fewer steps than fit in here.)
    steps: u16,
    /// The size of the piece right before this one. Zero if this is the first of its region.
    before: u16,
    /// One of the four below, together with the address: what somebody hands over by mistake does not have it but for one in four
    /// thousand million times.
    mark: u32,
}

const FRONT_BYTES: usize = size_of::<Front>();

/// The program has the piece.
const HELD: u32 = 0xD0FF_05C1;
/// Nobody has it: it is a [`Free`], and in one of the lists.
const FREE: u32 = 0x3A96_E07B;
/// There is no piece here, but the end of the region.
const END: u32 = 0x5B1D_7C24;
/// The program has it, and it has pages of its own: this is a [`Large`].
const LARGE: u32 = 0xA64C_9BF2;

/// A piece that nobody has.
#[repr(C)]
struct Free {
    front: Front,
    /// Those behind it and before it in the list of its size.
    next: *mut Free,
    previous: *mut Free,
}

const _: () = assert!(size_of::<Free>() <= LEAST_STEPS * STEP && REGION_STEPS <= u16::MAX as usize);

/// What stands in front of a piece that has pages of its own.
#[repr(C, align(16))]
struct Large {
    /// The size of the pages.
    bytes: usize,
    /// So much is between their beginning and what the program has.
    begins_at: u32,
    /// Where it is in a [`Front`].
    mark: u32,
}

const _: () = assert!(size_of::<Large>() == STEP && FRONT_BYTES == STEP / 2);

fn mark_of(kind: u32, front: *const Front) -> u32 {
    (front.addr() >> 4) as u32 ^ kind
}

/// How large a piece has to be that the program has `bytes` of. Nothing if that is more than there can be in a region.
/// Pieces of more than 1 KiB are a little larger than they were asked for, so that there are not too many sizes.
fn steps_for(bytes: usize) -> Option<usize> {
    let steps = bytes.checked_add(FRONT_BYTES)?.div_ceil(STEP).max(LEAST_STEPS);
    Some(rounded(steps)).filter(|steps| *steps <= MOST_STEPS)
}

/// How far the sizes are from each other that begin a list, where there is a piece of so many steps.
fn part_at(steps: usize) -> usize {
    if steps <= SMALL_STEPS { 1 } else { (1 << steps.ilog2()) / PARTS }
}

/// The next size that begins a list. All that waits in this list or behind it is large enough then.
fn rounded(steps: usize) -> usize {
    steps.next_multiple_of(part_at(steps))
}

/// The list that a piece waits in.
fn list_of(steps: usize) -> usize {
    if steps <= SMALL_STEPS {
        return steps;
    }
    let doubled = (steps.ilog2() - SMALL_STEPS.ilog2()) as usize;
    SMALL_STEPS + 1 + doubled * PARTS + (steps - (1 << steps.ilog2())) / part_at(steps)
}

/// All that is free.
struct Waiting {
    first: [*mut Free; LISTS],
    /// One bit for each list that has something in it.
    some: [u64; LISTS.div_ceil(64)],
    /// The region that is kept although nobody has anything in it. It waits in the last list, as one piece.
    empty: *mut Free,
}

only! {
    static WAITING: Waiting = Waiting { first: [null_mut(); LISTS], some: [0; LISTS.div_ceil(64)], empty: null_mut() };
}

// Every `unsafe` function here has the same promise to be kept by its caller: a piece that is handed over lies in a region and has its
// front, and so have those beside it. That is so from the moment on that a region is made, in `add_region`. Whatever goes on in
// one of these functions, it is so again at its end.

/// The piece so many steps behind this one, or the end of the region.
unsafe fn behind(piece: *mut Free, steps: usize) -> *mut Free {
    // SAFETY: the caller's promise.
    unsafe { piece.byte_add(steps * STEP) }
}

/// Whether the front of a piece says this of it.
unsafe fn is(kind: u32, piece: *const Free) -> bool {
    // SAFETY: the caller's promise.
    unsafe { (*piece).front.mark == mark_of(kind, piece.cast()) }
}

/// Gives a piece its size, and tells the one behind it.
unsafe fn set_size(piece: *mut Free, steps: usize) {
    // SAFETY: the caller's promise. What is behind the piece is another one or the end of the region.
    unsafe {
        (*piece).front.steps = steps as u16;
        (*behind(piece, steps)).front.before = steps as u16;
    }
}

impl Waiting {
    /// Puts a piece into the list of its size.
    unsafe fn add(&mut self, piece: *mut Free) {
        // SAFETY: the caller's promise. Nobody has the piece, so there is room in it for this.
        unsafe {
            let list = list_of((*piece).front.steps.into());
            let next = self.first[list];
            (*piece).front.mark = mark_of(FREE, piece.cast());
            (*piece).next = next;
            (*piece).previous = null_mut();
            if !next.is_null() {
                (*next).previous = piece;
            }
            self.first[list] = piece;
            self.some[list / 64] |= 1 << (list % 64);
        }
    }

    /// Takes a piece out of its list.
    unsafe fn remove(&mut self, piece: *mut Free) {
        // SAFETY: the caller's promise. The piece is in a list, so both of its addresses are zero or those of others in it.
        unsafe {
            let Free { next, previous, .. } = *piece;
            if !next.is_null() {
                (*next).previous = previous;
            }
            if !previous.is_null() {
                (*previous).next = next;
            } else {
                let list = list_of((*piece).front.steps.into());
                self.first[list] = next;
                if next.is_null() {
                    self.some[list / 64] &= !(1 << (list % 64));
                }
            }
        }
        if piece == self.empty {
            self.empty = null_mut();
        }
    }

    /// The smallest list that has something for this size, which is one of those that begin a list, and the first piece in it.
    fn find(&self, steps: usize) -> Option<*mut Free> {
        let list = list_of(steps);
        let mut bits = self.some[list / 64] & (!0 << (list % 64));
        let mut word = list / 64;
        while bits == 0 {
            word += 1;
            bits = *self.some.get(word)?;
        }
        Some(self.first[word * 64 + bits.trailing_zeros() as usize])
    }

    /// Asks the system for a region. Whether there is one.
    fn add_region(&mut self) -> bool {
        let Some(pages) = system::pages(REGION_BYTES) else {
            return false;
        };
        // SAFETY: the pages are ours and as large as that. The piece begins 8 bytes behind their beginning and ends 8
        // bytes before their end, where there is a front as well.
        unsafe {
            let piece = pages.as_ptr().add(STEP - FRONT_BYTES).cast::<Free>();
            let end = behind(piece, REGION_STEPS).cast::<Front>();
            end.write(Front { steps: 0, before: 0, mark: mark_of(END, end) });
            (*piece).front.before = 0;
            set_size(piece, REGION_STEPS);
            self.add(piece);
            self.empty = piece;
        }
        true
    }

    /// Pages of its own for something large. If the system has none it gets the region back that is kept, and is asked again.
    fn pages(&mut self, bytes: usize) -> Option<NonNull<u8>> {
        system::pages(bytes).or_else(|| {
            let empty = NonNull::new(self.empty)?;
            // SAFETY: nobody has anything in that region.
            unsafe {
                self.remove(empty.as_ptr());
                give_region_back(empty.as_ptr());
            }
            system::pages(bytes)
        })
    }

    /// Takes a piece of this size for the program. It is not in a list yet.
    fn take(&mut self, steps: usize) -> Option<*mut Free> {
        let piece = self.find(steps).or_else(|| if self.add_region() { self.find(steps) } else { None })?;
        // SAFETY: all that is in a list is a piece, and the program gets it from here.
        unsafe {
            self.remove(piece);
            (*piece).front.mark = mark_of(HELD, piece.cast());
        }
        Some(piece)
    }

    /// Makes a piece that the program has as small as this, and gives back what is behind it. If that is too little for a
    /// piece it stays as it is.
    unsafe fn cut(&mut self, piece: *mut Free, steps: usize) {
        // SAFETY: the caller's promise. The piece is as large as both together.
        unsafe {
            let rest = usize::from((*piece).front.steps) - steps;
            if rest >= LEAST_STEPS {
                let other = behind(piece, steps);
                set_size(piece, steps);
                set_size(other, rest);
                self.give_back(other);
            }
        }
    }

    /// Takes a piece back that nobody uses any more, and makes one of it and of what is free beside it.
    unsafe fn give_back(&mut self, piece: *mut Free) {
        // SAFETY: the caller's promise.
        unsafe {
            // Also if it becomes a part of the one before it: it cannot be given back a second time then.
            (*piece).front.mark = mark_of(FREE, piece.cast());
            let Front { steps, before, .. } = (*piece).front;
            let (mut piece, mut steps) = (piece, usize::from(steps));
            let next = behind(piece, steps);
            if is(FREE, next) {
                self.remove(next);
                steps += usize::from((*next).front.steps);
            }
            let previous = piece.byte_sub(usize::from(before) * STEP);
            if before != 0 && is(FREE, previous) {
                self.remove(previous);
                steps += usize::from(before);
                piece = previous;
            }
            set_size(piece, steps);
            if steps == REGION_STEPS {
                if !self.empty.is_null() {
                    return give_region_back(piece);
                }
                self.empty = piece;
            }
            self.add(piece);
        }
    }
}

/// Gives a region back to the system. The piece is all of it, and in no list.
unsafe fn give_region_back(piece: *mut Free) {
    // SAFETY: the caller's promise. The region begins right before its first piece, and nobody has anything in it.
    unsafe { system::give_pages_back(NonNull::new_unchecked(piece.cast::<u8>().sub(STEP - FRONT_BYTES)), REGION_BYTES) };
}

/// Memory for the program, with anything in it, that begins at a multiple of `alignment`, a power of two and no
/// less than 16. Zero, and `errno`, if there is none.
fn give(bytes: usize, alignment: usize) -> *mut u8 {
    // SAFETY: nobody else has a reference to the lists: they are used here and in the functions of C below, and none of
    // those is called from here.
    let waiting = unsafe { &mut *WAITING.place() };
    let steps = steps_for(bytes);
    // A piece for something that is to begin at another place has room for that place wherever the piece itself begins, and
    // for a piece in front of it.
    let with_room = match alignment {
        STEP => steps,
        _ => steps.map(|steps| rounded(steps + alignment / STEP + 1)).filter(|steps| *steps <= MOST_STEPS),
    };
    let given = match (steps, with_room) {
        (Some(steps), Some(with_room)) => waiting.take(with_room).map(|mut piece| {
            // SAFETY: the piece is as large as was asked for, and nobody else has it. Where it is parted, each part has its front.
            unsafe {
                let begins = piece.addr() + FRONT_BYTES;
                let mut in_front = begins.next_multiple_of(alignment) - begins;
                if in_front == STEP {
                    // Too little for a piece.
                    in_front += alignment;
                }
                if in_front > 0 {
                    let whole = usize::from((*piece).front.steps);
                    let first = piece;
                    piece = behind(first, in_front / STEP);
                    set_size(first, in_front / STEP);
                    set_size(piece, whole - in_front / STEP);
                    (*piece).front.mark = mark_of(HELD, piece.cast());
                    waiting.give_back(first);
                }
                waiting.cut(piece, steps);
                piece.cast::<u8>().add(FRONT_BYTES)
            }
        }),
        _ => give_pages(waiting, bytes, alignment),
    };
    given.unwrap_or_else(|| {
        error::set(ENOMEM);
        null_mut()
    })
}

/// The same with pages of its own.
fn give_pages(waiting: &mut Waiting, bytes: usize, alignment: usize) -> Option<*mut u8> {
    // Pages begin at a multiple of 4096. That is one of `alignment` as well, or the other way round.
    let bytes = bytes.checked_add(alignment)?.checked_next_multiple_of(system::PAGE_BYTES)?;
    if bytes > isize::MAX as usize {
        return None;
    }
    let pages = waiting.pages(bytes)?.as_ptr();
    let begins_at = (pages.addr() + size_of::<Large>()).next_multiple_of(alignment) - pages.addr();
    // SAFETY: the pages are ours. What the program gets begins no further behind their beginning than `alignment`, and there is
    // room for what stands in front of it.
    unsafe {
        let piece = pages.add(begins_at);
        let front = piece.sub(size_of::<Large>()).cast::<Large>();
        let mark = mark_of(LARGE, piece.sub(FRONT_BYTES).cast());
        front.write(Large { bytes, begins_at: begins_at as u32, mark });
        Some(piece)
    }
}

/// A piece that the program hands back.
enum Held {
    InRegion(*mut Free),
    /// It has pages of its own: where they begin, how large they are, and how much of that the program has.
    Large(NonNull<u8>, usize, usize),
}

/// What the program hands back. If that is nothing of ours, the program has given
/// back something twice, or something else than it was given, or has written in front of it. What it would do from there
/// on nobody knows, so it ends.
///
/// # Safety
///
/// There are 16 bytes in front of the piece that can be read.
unsafe fn held(piece: *mut u8, caller: &str) -> Held {
    let front = piece.wrapping_sub(FRONT_BYTES);
    // An address that is no multiple of 16 never came from here.
    if piece.addr().is_multiple_of(STEP) {
        // SAFETY: the caller's promise. With one of the two marks it is what it says.
        unsafe {
            if is(HELD, front.cast()) {
                return Held::InRegion(front.cast());
            }
            if is(LARGE, front.cast()) {
                let Large { bytes, begins_at, .. } = piece.sub(size_of::<Large>()).cast::<Large>().read();
                let pages = NonNull::new_unchecked(piece.sub(begins_at as usize));
                return Held::Large(pages, bytes, bytes - begins_at as usize);
            }
        }
    }
    say(format_args!("{caller}: this memory did not come from malloc, or was given back before\n"));
    signal::end_by(signal::SIGABRT);
}

/// Takes back what `give` has given.
///
/// # Safety
///
/// Nobody uses it any more.
unsafe fn take_back(piece: *mut u8, caller: &str) {
    // SAFETY: the caller's promise. No other reference to the lists is there, as in `give`.
    unsafe {
        match held(piece, caller) {
            Held::InRegion(piece) => (*WAITING.place()).give_back(piece),
            Held::Large(pages, bytes, _) => {
                // For a program that gives it back again, if something else is there by then.
                piece.sub(FRONT_BYTES).cast::<Front>().write(Front { steps: 0, before: 0, mark: 0 });
                system::give_pages_back(pages, bytes);
            }
        }
    }
}

/// Gives a piece that the program has another size without moving it, if there is room behind it. Less always has.
///
/// # Safety
///
/// It is a piece in a region that the program has.
unsafe fn resize(piece: *mut Free, bytes: usize) -> bool {
    let Some(steps) = steps_for(bytes) else { return false };
    // SAFETY: the caller's promise. No other reference to the lists is there, as in `give`.
    unsafe {
        let waiting = &mut *WAITING.place();
        let has = usize::from((*piece).front.steps);
        if steps > has {
            let next = behind(piece, has);
            let more = if is(FREE, next) { usize::from((*next).front.steps) } else { 0 };
            if steps > has + more {
                return false;
            }
            waiting.remove(next);
            set_size(piece, has + more);
        }
        waiting.cut(piece, steps);
    }
    true
}

exported! {
    fn malloc(bytes: usize) -> *mut c_void {
        give(bytes, STEP).cast()
    }

    /// Memory for so many things, full of zeros.
    fn calloc(count: usize, bytes: usize) -> *mut c_void {
        let piece = give(count.saturating_mul(bytes), STEP);
        if !piece.is_null() {
            // SAFETY: the piece is so large.
            unsafe { piece.write_bytes(0, count * bytes) };
        }
        piece.cast()
    }

    /// The same memory with another size. It stays where it is if there is room for that. Less
    /// memory is always to be had: programs count on that (Lua does), so if there is no room for a smaller piece than one that has
    /// pages of its own, that stays as well.
    fn realloc(memory: *mut c_void, bytes: usize) -> *mut c_void {
        if memory.is_null() {
            return give(bytes, STEP).cast();
        }
        let piece = memory.cast::<u8>();
        // SAFETY: the caller's promise: the memory came from here, and is no longer used if it moves.
        unsafe {
            let has = match held(piece, "realloc") {
                Held::InRegion(piece) if resize(piece, bytes) => return memory,
                Held::InRegion(piece) => usize::from((*piece).front.steps) * STEP - FRONT_BYTES,
                Held::Large(.., has) if bytes <= has && has - bytes <= has / 2 => return memory,
                Held::Large(.., has) => has,
            };
            let new = give(bytes, STEP);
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
        give(bytes, alignment.max(STEP)).cast()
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

    /// Looks through all regions and lists for something that is not as it has to be, and says how many bytes the program has in
    /// regions.
    fn look_through() -> usize {
        let regions: Vec<usize> = with(|system| {
            let pages = system.pages.iter().filter(|(_, bytes)| **bytes == REGION_BYTES).map(|(start, _)| *start);
            pages.collect()
        });
        let (mut held, mut free) = (0, 0);
        // SAFETY: these pages are there. Each region is full of pieces, and what is in a list is one of them.
        unsafe {
            for start in regions {
                let end = core::ptr::with_exposed_provenance_mut::<Free>(start + REGION_BYTES - FRONT_BYTES);
                if !is(END, end) {
                    // Something that has pages of its own.
                    continue;
                }
                let mut piece = core::ptr::with_exposed_provenance_mut::<Free>(start + STEP - FRONT_BYTES);
                let (mut before, mut was_free) = (0, false);
                while piece != end {
                    let steps = (*piece).front.steps;
                    assert!(usize::from(steps) >= LEAST_STEPS);
                    assert_eq!((*piece).front.before, before);
                    let is_free = is(FREE, piece);
                    assert!(is_free || is(HELD, piece));
                    assert!(!(is_free && was_free), "two pieces side by side that nobody has");
                    if is_free { free += 1 } else { held += usize::from(steps) * STEP };
                    (before, was_free) = (steps, is_free);
                    piece = behind(piece, steps.into());
                }
                assert_eq!((*end).front.before, before);
            }
            let waiting = &*WAITING.place();
            for list in 0..LISTS {
                assert_eq!(waiting.some[list / 64] >> (list % 64) & 1 == 1, !waiting.first[list].is_null());
                let (mut previous, mut piece) = (null_mut(), waiting.first[list]);
                while !piece.is_null() {
                    assert!(is(FREE, piece) && list_of((*piece).front.steps.into()) == list && (*piece).previous == previous);
                    free -= 1;
                    (previous, piece) = (piece, (*piece).next);
                }
            }
        }
        assert_eq!(free, 0, "pieces that are in no list");
        held
    }

    /// Lets the program have no more than this.
    fn set_limit(bytes: usize) {
        with(|system| system.most_bytes = Some(bytes));
    }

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
            let bytes = match chance.below(200) {
                0 => chance.below(600_000) as usize,
                // Where pieces begin to have pages of their own.
                1 => 65_480 + chance.below(100) as usize,
                2..10 => chance.below(30_000) as usize,
                10..20 => 980 + chance.below(60) as usize,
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
                            let alignment = 1 << chance.below(21);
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
            if turn % 1000 == 0 {
                look_through();
            }
        }
        assert!(pieces.iter().all(is_whole));
        // SAFETY: as above.
        pieces.into_iter().for_each(|piece| unsafe { free(piece.place.cast()) });
        // All of it has gone back but for the region that is kept.
        assert_eq!(look_through(), 0);
        assert!(with(|system| system.pages.values().copied().eq([REGION_BYTES])));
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
            // It grows where it is as long as there is room behind it, and less has room anyway.
            assert_eq!((realloc(again, 120), realloc(again, 5000), realloc(again, 20)), (again, again, again));
            let next = malloc(20);
            assert_eq!(next.addr() - again.addr(), 32);
            let moved = realloc(again, 40);
            assert_ne!(moved, again);
            free(moved);
            free(next);
            free(null_mut());
            let nothing = malloc(0);
            assert!(!nothing.is_null());
            free(nothing);
            free(realloc(null_mut(), 5));
        }
        assert_eq!(look_through(), 0);
    }

    #[test]
    fn something_large_has_pages_of_its_own_and_they_go_back() {
        let pages = || with(|system| system.pages.values().copied().collect::<Vec<_>>());
        // SAFETY: as above.
        unsafe {
            let large = malloc(300_000);
            large.write_bytes(5, 300_000);
            assert_eq!(pages(), [303_104]);
            // It does not move for a little less, nor for what its last page has room for.
            assert_eq!((realloc(large, 200_000), realloc(large, 303_088)), (large, large));
            let small = realloc(large, 1000);
            assert_ne!(small, large);
            assert!(core::slice::from_raw_parts(small.cast::<u8>(), 1000).iter().all(|byte| *byte == 5));
            assert_eq!(pages(), [REGION_BYTES]);
            free(small);
            let aligned = aligned_alloc(1 << 20, 10);
            assert!(aligned.addr().is_multiple_of(1 << 20));
            free(aligned);
        }
        assert_eq!((look_through(), pages()), (0, vec![REGION_BYTES]));
    }

    #[test]
    fn more_than_there_can_be_is_refused() {
        // SAFETY: as above.
        unsafe {
            for bytes in [usize::MAX, usize::MAX - 15, usize::MAX - 5000, usize::MAX / 2, usize::MAX / 2 - 20] {
                error::set(0);
                assert_eq!((malloc(bytes), error::get()), (null_mut(), ENOMEM));
                assert!(aligned_alloc(4096, bytes).is_null());
            }
            assert_eq!((calloc(usize::MAX / 2, 3), calloc(1 << 32, 1 << 32)), (null_mut(), null_mut()));
            let piece = malloc(10);
            // What was there stays if there is no room for more.
            assert!(realloc(piece, usize::MAX).is_null());
            free(piece);
            error::set(0);
            assert_eq!((aligned_alloc(3, 9), error::get()), (null_mut(), EINVAL));
            free(aligned_alloc(1, 9));
            assert!(aligned_alloc(0, 9).is_null());
        }
        assert_eq!(look_through(), 0);
    }

    #[test]
    fn less_is_to_be_had_without_any_memory() {
        let has_none = |has_none| with(|system| system.has_no_memory = has_none);
        // SAFETY: as above.
        unsafe {
            let large = malloc(300_000);
            large.write_bytes(3, 300_000);
            has_none(true);
            error::set(0);
            assert_eq!((malloc(100), error::get()), (null_mut(), ENOMEM));
            assert_eq!((realloc(large, 400_000), realloc(large, 10)), (null_mut(), large));
            assert!(core::slice::from_raw_parts(large.cast::<u8>(), 300_000).iter().all(|byte| *byte == 3));
            has_none(false);
            assert_ne!(realloc(large, 10), large);
        }
    }

    #[test]
    fn every_size_has_its_list() {
        let mut last = 1;
        for steps in LEAST_STEPS..=REGION_STEPS {
            let (list, size) = (list_of(steps), rounded(steps));
            assert!(list == last || list == last + 1, "{steps}");
            last = list;
            // It is a little more, and begins the list that it is in.
            assert!(size >= steps && (size - steps) * PARTS <= steps, "{steps} is {size}");
            assert!(rounded(size) == size && list_of(size - 1) < list_of(size), "{steps} is {size}");
        }
        assert_eq!(last, LISTS - 1);
        assert_eq!([0, 24, 25, 1016, 1017, 65_528, 65_529].map(steps_for), [Some(2), Some(2), Some(3), Some(64), Some(68), Some(4096), None]);
    }

    /// Whoever gives everything back can have something else of all of it.
    #[test]
    fn what_was_given_back_in_any_order_is_one_again() {
        const LIMIT: usize = 4 << 20;
        set_limit(LIMIT);
        let mut chance = Chance(33);
        // Something small between two larger things each time.
        for sizes in [[60_000, 40], [30_000, 1], [2000, 300], [40, 24]] {
            // SAFETY: as above.
            unsafe {
                let mut pieces: Vec<_> = sizes.into_iter().cycle().map(|bytes| malloc(bytes)).take_while(|piece| !piece.is_null()).collect();
                let held = look_through();
                assert!(held > LIMIT * 8 / 10, "{sizes:?}: {held}");
                while !pieces.is_empty() {
                    free(pieces.swap_remove(chance.below(pieces.len() as u64) as usize));
                }
                assert_eq!(look_through(), 0);
                // The region that is kept goes back for this.
                let all = malloc(LIMIT - STEP);
                assert!(!all.is_null(), "{sizes:?}");
                free(all);
            }
        }
    }

    /// A program that has all the memory it may have goes on with things of other sizes, again and again. Where something has to be looked for
    /// among all that is free this does not come to an end.
    #[test]
    fn a_program_at_its_limit_does_not_stand_still() {
        const LIMIT: usize = 16 << 20;
        set_limit(LIMIT);
        let mut chance = Chance(7);
        let mut pieces: Vec<*mut c_void> = Vec::new();
        for most in [48, 80, 200, 500, 3000, 30, 1100, 60].repeat(2) {
            // SAFETY: as above.
            unsafe {
                pieces.extend(core::iter::from_fn(|| Some(malloc(chance.below(most) as usize)).filter(|piece| !piece.is_null())));
                error::set(0);
                assert_eq!((malloc(1 << 20), error::get()), (null_mut(), ENOMEM));
                // Every other piece goes, in any order.
                for index in (1..pieces.len()).rev() {
                    pieces.swap(index, chance.below(index as u64 + 1) as usize);
                }
                pieces.split_off(pieces.len() / 2).into_iter().for_each(|piece| free(piece));
            }
            // Something larger may find no place although much is free: what is left of the smaller ones lies everywhere.
            assert!(look_through() > LIMIT / 10, "up to {most}");
        }
        // SAFETY: as above.
        pieces.into_iter().for_each(|piece| unsafe { free(piece) });
        assert_eq!(look_through(), 0);
    }

    #[test]
    fn what_was_given_back_already_ends_the_program() {
        with(|system| (0..3).for_each(|_| system.begin(duffos_sdk::abi::handle::FILE, duffos_sdk::abi::handle::WRITE, b"")));
        let mut own = [0u64; 8];
        // SAFETY: nothing here is used again, and there is memory in front of all of it.
        unsafe {
            let [first, second, third] = [malloc(24), malloc(24), malloc(24)];
            // Each of them, whatever became one piece with it.
            free(second);
            assert_eq!(ends(|| take_back(second.cast(), "free")), 134);
            free(third);
            free(first);
            for piece in [first, second, third] {
                assert_eq!(ends(|| take_back(piece.cast(), "free")), 134);
            }
            for place in [2, 3] {
                assert_eq!(ends(|| take_back(own.as_mut_ptr().add(place).cast(), "free")), 134);
            }
        }
        let words = "free: this memory did not come from malloc, or was given back before\n";
        assert_eq!(with(|system| system.written(2)), words.repeat(6));
        assert_eq!(look_through(), 0);
    }
}
