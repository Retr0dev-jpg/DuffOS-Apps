//! The memory a page is drawn in.
//!
//! A program ends when it asks for memory in the ordinary way and there is none.
//! What is as large as a page is asked for in the other way, which can be
//! answered with no, and there is a limit to all of it together: a page can ask
//! for layers upon layers.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;
use core::hint::black_box;
use core::ops::{Deref, DerefMut};

use crate::PageError;

/// When a block of at least so many bytes is given away, so many are to be left. The
/// many small things around it are asked for in the ordinary way, and the last block
/// must not be what they are missing.
const LARGE: usize = 1 << 16;
const RESERVE: u64 = 2 << 20;

/// What a page may use.
#[derive(Clone)]
pub struct Space(Rc<Limits>);

struct Limits {
    /// So many bytes more may be in use.
    bytes: Cell<usize>,
    left_out: Cell<u32>,
}

impl Space {
    pub fn new(bytes: usize) -> Self {
        Self(Rc::new(Limits { bytes: Cell::new(bytes), left_out: Cell::new(0) }))
    }

    /// Something on the page would need too much, memory or time. The page is better
    /// without it than not there, but whoever looks at it is to know.
    pub fn leave_out(&self) {
        self.0.left_out.set(self.0.left_out.get().saturating_add(1));
    }

    /// How many things that were.
    pub fn left_out(&self) -> u32 {
        self.0.left_out.get()
    }

    /// `count` items that are all `value`.
    pub fn block<T: Copy>(&self, count: usize, value: T) -> Result<Block<T>, PageError> {
        let bytes = count.checked_mul(size_of::<T>()).ok_or(PageError::NoMemory)?;
        let left = self.0.bytes.get().checked_sub(bytes).ok_or(PageError::NoMemory)?;
        let mut items = Vec::new();
        items.try_reserve_exact(count).map_err(|_| PageError::NoMemory)?;
        if bytes >= LARGE {
            room(RESERVE)?;
        }
        items.resize(count, value);
        self.0.bytes.set(left);
        Ok(Block { items, bytes, space: self.clone() })
    }
}

/// Memory of a space. It goes back to it by itself.
pub struct Block<T> {
    items: Vec<T>,
    bytes: usize,
    space: Space,
}

impl<T> Block<T> {
    /// Takes the memory out of its space, for good.
    pub fn take(mut self) -> Vec<T> {
        core::mem::take(&mut self.items)
    }
}

impl<T> Deref for Block<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items
    }
}

impl<T> DerefMut for Block<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.items
    }
}

impl<T> Drop for Block<T> {
    fn drop(&mut self) {
        let left = &self.space.0.bytes;
        left.set(left.get() + self.bytes);
    }
}

/// Whether so many bytes are to be had. The crates from outside ask in the
/// ordinary way, so what they will need is asked for in front of them, and given
/// back at once.
pub fn room(bytes: u64) -> Result<(), PageError> {
    let count = usize::try_from(bytes).map_err(|_| PageError::NoMemory)?;
    let mut room = Vec::<u8>::new();
    room.try_reserve_exact(count).map_err(|_| PageError::NoMemory)?;
    // Memory that nobody touches need not be asked for at all, as far as the compiler
    // is concerned, and then there would always be enough of it.
    black_box(room.as_ptr());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_space_gets_back_what_it_gave() {
        let space = Space::new(100);
        let first = space.block(10, 0_u32).unwrap();
        assert!(matches!(space.block(16, 0_u32), Err(PageError::NoMemory)));
        let second = space.block(60, 7_u8).unwrap();
        assert_eq!(second[59], 7);
        drop(first);
        assert_eq!(space.block(10, 1_u32).unwrap().take(), [1; 10]);
        assert_eq!(space.0.bytes.get(), 40);
        assert!(matches!(space.block(usize::MAX, 0_u32), Err(PageError::NoMemory)));
    }

    #[test]
    fn memory_no_computer_has() {
        assert_eq!(room(u64::MAX), Err(PageError::NoMemory));
        assert_eq!(room(1000), Ok(()));
    }
}
