//! What a program has once: the number of the last error, the list of its open files.
//!
//! C hands out pointers to such things, or changes them in functions that take nothing they could be
//! reached through. In Rust that is a `static` which can be changed, and those need somebody who sees
//! to it that no two threads are at one. Here it is simple: a program in C has one thread, because there is
//! nothing in the headers that it could start another one with. (There is the one that has started that, for the sake of
//! its stack, and it does nothing but wait: `start.rs`.) Whoever adds that (`pthread.h`) has to go through
//! everything that is made with [`only!`].

use core::cell::UnsafeCell;

/// Something that there is once in the program.
pub struct Only<T>(UnsafeCell<T>);

// SAFETY: there is one thread, see above. In the tests, where there are several, each has one of its own.
unsafe impl<T> Sync for Only<T> {}

impl<T> Only<T> {
    pub const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    /// Where it is, for another `static` that says so.
    #[cfg(not(test))]
    pub const fn address(&self) -> *mut T {
        self.0.get()
    }
}

/// Where the thing is.
pub trait Place<T> {
    /// It is there for as long as the program runs. Whoever makes a reference of the pointer has to
    /// see to it that it is gone before anything else gets at the thing.
    fn place(&'static self) -> *mut T;
}

impl<T> Place<T> for Only<T> {
    fn place(&'static self) -> *mut T {
        self.0.get()
    }
}

/// The tests of a program run side by side, and each is a program of its own as far as this library is concerned.
#[cfg(test)]
impl<T> Place<T> for std::thread::LocalKey<Only<T>> {
    fn place(&'static self) -> *mut T {
        self.with(|only| only.0.get())
    }
}

/// `only! { static NAME: Type = value; }`: something that there is once.
macro_rules! only {
    ($($(#[$attribute:meta])* static $name:ident: $kind:ty = $value:expr;)*) => {$(
        #[cfg(not(test))]
        $(#[$attribute])*
        static $name: $crate::only::Only<$kind> = $crate::only::Only::new($value);
        #[cfg(test)]
        std::thread_local! {
            $(#[$attribute])*
            static $name: $crate::only::Only<$kind> = const { $crate::only::Only::new($value) };
        }
    )*};
}
pub(crate) use only;
