//! What the programs of DuffOS that show files have in common.
//!
//! The File Explorer shows the files of a folder in a list, the Desktop
//! shows those of one folder as icons. What a file is called, which picture
//! stands for it, what opening it means and what is said when it cannot be
//! opened is the same in both, because it is this code in both:
//!
//! * [`disk`]: the volume, the way every program reaches it, and with an administrator who is
//!   asked where only he may;
//! * [`kinds`]: the kinds of files and their pictures;
//! * [`open`]: what opening a file or a folder does, shortcuts included;
//! * [`act`]: what is done with the files that are chosen, and [`stopped`]: what that leaves
//!   when it was stopped on its way;
//! * [`work`]: doing it on a thread of its own, with a window that says how far it is;
//! * [`owners`]: whose a file is and who may do what with it;
//! * [`with`]: letting the user choose the program a file is opened with;
//! * [`archive`]: having an archive unpacked, or made;
//! * [`installed`]: taking a program off the system;
//! * [`ask`]: a question in a window of its own, for a program that has no
//!   window to ask in.

#![no_std]

extern crate alloc;

pub mod act;
pub mod archive;
pub mod ask;
pub mod disk;
pub mod installed;
pub mod kinds;
pub mod open;
pub mod owners;
pub mod stopped;
pub mod with;
pub mod work;

pub use disk::{Asking, Disk};
pub use kinds::{Kinds, SAMPLE_BYTES, Shown, holds};
pub use open::{Opening, Refusal, folder_of, launch, opening_of, program_of};
pub use with::{Asker, ask_program};
