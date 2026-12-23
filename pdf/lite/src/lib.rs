//! What the crates taken over from hayro use of the standard library, without
//! the standard library.
//!
//! A program of DuffOS has `core` and `alloc` and nothing below them. `hayro-font`
//! and `hayro-interpret` were written for the standard library, but ask it only
//! for what does not need a system underneath. They get that from here, under the
//! names they know: this crate stands in for `std` in them (`extern crate pdf_lite
//! as std`), so their files stay as they were written.
//!
//! **One thread.** A document of `hayro-syntax` cannot leave the thread it was
//! opened in, since it counts who holds it without a lock, and all that is kept
//! about its pages belongs to it. So there is no lock here; the one there was is
//! gone (`TAKEN-OVER.md`).

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub use alloc::{borrow, rc};
pub use core::{any, array, cell, f32, fmt, hash, iter, mem, ops, slice, str};

/// Tables that are looked up by a key.
///
/// The names are those of tables that scatter their keys. These keep them in
/// order, as `hayro-syntax` does where there is no standard library: nobody
/// depends on which it is, and it saves two more crates from outside.
pub mod collections {
    pub use alloc::collections::{BTreeMap, BTreeMap as FxHashMap, BTreeSet as HashSet};

    pub mod hash_map {
        pub use alloc::collections::btree_map::Entry;
    }
}

pub mod sync {
    use alloc::boxed::Box;
    use core::fmt::{Debug, Formatter};
    use core::ops::Deref;

    pub use alloc::sync::Arc;
    use once_cell::race::OnceBox;

    /// Something that is worked out when it is asked for the first time.
    pub struct OnceLock<T>(OnceBox<T>);

    impl<T> OnceLock<T> {
        pub const fn new() -> Self {
            Self(OnceBox::new())
        }

        pub fn get_or_init(&self, make: impl FnOnce() -> T) -> &T {
            self.0.get_or_init(|| Box::new(make()))
        }
    }

    impl<T> Default for OnceLock<T> {
        fn default() -> Self {
            Self::new()
        }
    }

    impl<T: Debug> Debug for OnceLock<T> {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            f.debug_tuple("OnceLock").field(&self.0.get()).finish()
        }
    }

    /// The same for something that knows how it is worked out.
    pub struct LazyLock<T>(OnceLock<T>, fn() -> T);

    impl<T> LazyLock<T> {
        pub const fn new(make: fn() -> T) -> Self {
            Self(OnceLock::new(), make)
        }
    }

    impl<T> Deref for LazyLock<T> {
        type Target = T;

        fn deref(&self) -> &T {
            self.0.get_or_init(self.1)
        }
    }
}

/// What every file has without asking, where there is a standard library.
pub mod prelude {
    pub use alloc::borrow::ToOwned;
    pub use alloc::boxed::Box;
    pub use alloc::string::{String, ToString};
    pub use alloc::vec::Vec;
    pub use alloc::{format, vec};
}

pub mod float {
    /// What `core` does not know how to do with a number.
    pub trait Float: Sized {
        fn sqrt(self) -> Self;
        fn powi(self, exponent: i32) -> Self;
        fn powf(self, exponent: Self) -> Self;
        fn ln(self) -> Self;
        fn log2(self) -> Self;
        fn log10(self) -> Self;
        fn sin(self) -> Self;
        fn cos(self) -> Self;
        fn atan2(self, other: Self) -> Self;
        fn floor(self) -> Self;
        fn ceil(self) -> Self;
        fn round(self) -> Self;
        fn trunc(self) -> Self;
    }

    macro_rules! float {
        ($number:ty, $sqrt:ident $powf:ident $ln:ident $log2:ident $log10:ident
            $sin:ident $cos:ident $atan2:ident $floor:ident $ceil:ident $round:ident $trunc:ident) => {
            impl Float for $number {
                fn sqrt(self) -> Self { libm::$sqrt(self) }
                fn powi(self, exponent: i32) -> Self {
                    let whole = (0..exponent.unsigned_abs()).fold(1.0, |product, _| product * self);
                    if exponent < 0 { 1.0 / whole } else { whole }
                }
                fn powf(self, exponent: Self) -> Self { libm::$powf(self, exponent) }
                fn ln(self) -> Self { libm::$ln(self) }
                fn log2(self) -> Self { libm::$log2(self) }
                fn log10(self) -> Self { libm::$log10(self) }
                fn sin(self) -> Self { libm::$sin(self) }
                fn cos(self) -> Self { libm::$cos(self) }
                fn atan2(self, other: Self) -> Self { libm::$atan2(self, other) }
                fn floor(self) -> Self { libm::$floor(self) }
                fn ceil(self) -> Self { libm::$ceil(self) }
                fn round(self) -> Self { libm::$round(self) }
                fn trunc(self) -> Self { libm::$trunc(self) }
            }
        };
    }

    float!(f32, sqrtf powf logf log2f log10f sinf cosf atan2f floorf ceilf roundf truncf);
    float!(f64, sqrt pow log log2 log10 sin cos atan2 floor ceil round trunc);
}
