//! `qsort` and `bsearch`: rows of things whose size and order only the program knows.

use core::ffi::{c_int, c_void};

/// Which of two things comes first: less than zero is the first one, more is the second one.
type Compare = unsafe extern "C" fn(*const c_void, *const c_void) -> c_int;

/// A row of things of `bytes` bytes each.
struct Row {
    start: *mut u8,
    bytes: usize,
    compare: Compare,
}

impl Row {
    fn at(&self, index: usize) -> *mut u8 {
        self.start.wrapping_add(index * self.bytes)
    }

    /// # Safety
    ///
    /// Both are in the row.
    unsafe fn is_less(&self, one: usize, other: usize) -> bool {
        // SAFETY: the function is one of the program, and gets what it was made for.
        unsafe { (self.compare)(self.at(one).cast(), self.at(other).cast()) < 0 }
    }

    /// # Safety
    ///
    /// Both are in the row, and they are not the same one.
    unsafe fn swap(&self, one: usize, other: usize) {
        // SAFETY: the caller's promise, so they do not overlap.
        unsafe { core::ptr::swap_nonoverlapping(self.at(one), self.at(other), self.bytes) };
    }

    /// Lets the thing at `index` sink until none of the two below it is larger, in the first `count` ones.
    ///
    /// # Safety
    ///
    /// The row has that many.
    unsafe fn sink(&self, mut index: usize, count: usize) {
        loop {
            let mut below = 2 * index + 1;
            if below >= count {
                return;
            }
            // SAFETY: here and below, all of them are smaller than `count`, and `below` is larger than `index`.
            unsafe {
                if below + 1 < count && self.is_less(below, below + 1) {
                    below += 1;
                }
                if !self.is_less(index, below) {
                    return;
                }
                self.swap(index, below);
            }
            index = below;
        }
    }
}

exported! {
    /// Puts the things in order: as a heap, whose largest one goes to the end again and again. That
    /// takes no memory and no more time for a row that somebody has made for it, and whatever the program answers to a
    /// question, also if it answers the same one differently the next time, nothing outside of the row is touched.
    /// Nothing here has to be dropped, so the function of the program can leave with `longjmp`.
    fn qsort(start: *mut c_void, count: usize, bytes: usize, compare: Compare) {
        let row = Row { start: start.cast(), bytes, compare };
        if bytes == 0 {
            return;
        }
        // SAFETY: the caller says that the row has `count` things, and no index is as large.
        unsafe {
            for index in (0..count / 2).rev() {
                row.sink(index, count);
            }
            for last in (1..count).rev() {
                row.swap(0, last);
                row.sink(0, last);
            }
        }
    }

    /// Looks for a thing in a row that is in order.
    fn bsearch(wanted: *const c_void, start: *const c_void, count: usize, bytes: usize, compare: Compare) -> *mut c_void {
        let (mut from, mut to) = (0, count);
        while from < to {
            let middle = from + (to - from) / 2;
            let place = start.wrapping_byte_add(middle * bytes);
            // SAFETY: the place is in the row, as the caller has described it.
            match unsafe { compare(wanted, place) } {
                0 => return place.cast_mut(),
                1.. => from = middle + 1,
                _ => to = middle,
            }
        }
        core::ptr::null_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Chance;

    /// Things of this many bytes, whose first four are a number.
    fn row(chance: &mut Chance, count: usize, bytes: usize, most: u64) -> Vec<Vec<u8>> {
        let mut thing = || {
            let number = chance.below(most) as u32;
            let mut thing = number.to_le_bytes().to_vec();
            // The rest belongs to it and goes where it goes.
            thing.extend((4..bytes).map(|at| (number as usize * 31 + at) as u8));
            thing
        };
        (0..count).map(|_| thing()).collect()
    }

    unsafe extern "C" fn by_number(one: *const c_void, other: *const c_void) -> c_int {
        // SAFETY: both are things as `row` makes them, wherever they are.
        let (one, other) = unsafe { (one.cast::<u32>().read_unaligned(), other.cast::<u32>().read_unaligned()) };
        one.cmp(&other) as c_int
    }

    /// One that answers anything.
    unsafe extern "C" fn by_chance(one: *const c_void, _: *const c_void) -> c_int {
        std::thread_local! {
            static CHANCE: core::cell::RefCell<Chance> = const { core::cell::RefCell::new(Chance(9)) };
        }
        assert!(!one.is_null());
        CHANCE.with_borrow_mut(|chance| chance.below(3) as c_int - 1)
    }

    #[test]
    fn rows_of_any_size_are_put_in_order() {
        let mut chance = Chance(6);
        for turn in 0..2000 {
            let (count, bytes) = (chance.below(70) as usize, 4 + chance.below(30) as usize);
            let most = chance.one_of(&[3, 50, 1 << 32]);
            let mut things = row(&mut chance, count, bytes, most);
            if turn % 5 == 0 {
                things.sort();
            }
            let mut memory = things.concat();
            // SAFETY: the row is so long.
            unsafe { qsort(memory.as_mut_ptr().cast(), count, bytes, by_number) };
            things.sort_by_key(|thing| u32::from_le_bytes(thing[..4].try_into().unwrap()));
            assert_eq!(memory, things.concat());

            // Each of them is found, and nothing else.
            for wanted in things.iter().take(5) {
                // SAFETY: the same.
                let found = unsafe { bsearch(wanted.as_ptr().cast(), memory.as_ptr().cast(), count, bytes, by_number) };
                let at = found as usize - memory.as_ptr() as usize;
                assert_eq!((at % bytes, &memory[at..at + bytes]), (0, wanted.as_slice()));
            }
            let missing = (0..u32::MAX).find(|number| !things.iter().any(|thing| thing[..4] == number.to_le_bytes())).unwrap();
            // SAFETY: the same.
            let found = unsafe { bsearch((&raw const missing).cast(), memory.as_ptr().cast(), count, bytes, by_number) };
            assert!(found.is_null());
        }
    }

    #[test]
    fn a_function_without_any_order_keeps_every_thing() {
        let mut chance = Chance(7);
        let things = row(&mut chance, 500, 9, 1 << 32);
        let mut memory = things.concat();
        // SAFETY: the row is so long.
        unsafe { qsort(memory.as_mut_ptr().cast(), 500, 9, by_chance) };
        let mut after: Vec<_> = memory.chunks(9).map(<[u8]>::to_vec).collect();
        let mut before = things;
        after.sort();
        before.sort();
        assert_eq!(after, before);
    }

    /// Rows that make a quicksort take the square of their length.
    #[test]
    fn no_row_takes_much_longer_than_others() {
        std::thread_local! {
            static ASKED: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
        }
        unsafe extern "C" fn counts(one: *const c_void, other: *const c_void) -> c_int {
            ASKED.set(ASKED.get() + 1);
            // SAFETY: the caller's promise.
            unsafe { by_number(one, other) }
        }
        let count = 20_000u32;
        let rows: [fn(u32) -> u32; 5] =
            [|number| number, |number| u32::MAX - number, |_| 5, |number| number.min(20_000 - number), |number| number % 2];
        for make in rows {
            let mut row: Vec<u32> = (0..count).map(make).collect();
            // SAFETY: the row is so long.
            unsafe { qsort(row.as_mut_ptr().cast(), row.len(), 4, counts) };
            assert!(row.is_sorted());
            assert!(ASKED.take() < 2 * 15 * count as usize);
        }
    }
}
