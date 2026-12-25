//! What the programs that work on disks have in common: Install DuffOS and Disks.
//!
//! What is known about disks is in `duffos_setup`, which runs on the build machine and is
//! tested there. Here is what needs the system: the disks there are ([`disks`]), how one is
//! drawn ([`picture`]), and the thread that writes to one while the window goes on answering
//! ([`work`]).

#![no_std]

extern crate alloc;

pub mod disks;
pub mod picture;
pub mod work;
