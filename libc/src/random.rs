//! `rand`: numbers that look like chance and are the same each time, as C wants it. Whoever needs some
//! that nobody can guess does not take these.

use core::ffi::{c_int, c_uint};

use crate::only::{Place, only};

only! {
    /// Where the row of numbers is. A program that says nothing begins as if with `srand(1)`.
    static STATE: u64 = 1;
}

exported! {
    fn srand(seed: c_uint) {
        // SAFETY: nobody has a reference to it.
        unsafe { STATE.place().write(seed.into()) };
    }

    /// From 0 to `RAND_MAX`, which is 2^31 - 1.
    fn rand() -> c_int {
        // SAFETY: as in `srand`.
        let state = unsafe {
            let place = STATE.place();
            place.write(place.read().wrapping_add(0x9E37_79B9_7F4A_7C15));
            place.read()
        };
        // Splitmix64: equal steps, whose bits are mixed well.
        let mixed = (state ^ state >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ mixed >> 31) >> 33) as c_int
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_start_makes_the_same_numbers() {
        // SAFETY: these take nothing that could be wrong.
        let ten = || (0..10).map(|_| unsafe { rand() }).collect::<Vec<_>>();
        let start = |seed| unsafe { srand(seed) };
        let first = ten();
        assert_ne!(ten(), first);
        start(1);
        assert_eq!(ten(), first);
        start(2);
        assert_ne!(ten(), first);
        assert!(first.iter().all(|number| *number >= 0));
        // A half of a thousand numbers is even, more or less.
        // SAFETY: as above.
        let even = (0..1000).filter(|_| unsafe { rand() } % 2 == 0).count();
        assert!((400..600).contains(&even), "{even}");
    }
}
