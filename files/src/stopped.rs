//! What work with files leaves that was stopped on its way, in words. All of it stops between
//! two things, and takes away what it has begun; the words say how far it has come, and where
//! the rest is.

use alloc::string::String;

use duffos_explorer::several::Words;
use duffos_sdk::lang::{tf, tr};

/// Copying or moving was stopped at the thing that is called `name`. `done` of all `count` things
/// had arrived by then.
pub fn putting(name: &str, done: usize, count: usize, moved: bool) -> Words {
    let title = match (done, moved) {
        (0, true) => tr("Nothing was moved"),
        (0, false) => tr("Nothing was copied"),
        (_, true) => tr("Not everything was moved"),
        (_, false) => tr("Not everything was copied"),
    };
    let text = match (done, count, moved) {
        (0, 1, true) => tf!("Stopped: {name} is still where it was.", name = name),
        (0, 1, false) => tf!("Stopped: {name} was not copied.", name = name),
        (0, _, true) => String::from(tr("Stopped: everything is still where it was.")),
        (0, _, false) => String::from(tr("Stopped: nothing was copied.")),
        (_, _, true) => tf!("Stopped: {done} of {count} things were moved, the others are still where they were.", done = done, count = count),
        (_, _, false) => tf!("Stopped: {done} of {count} things were copied.", done = done, count = count),
    };
    Words::new(title, text)
}

/// Deleting for good was stopped after `done` of all `count` things. `begun` is the folder it was
/// at, if something of that may be gone as well.
pub fn deleting(begun: Option<&str>, done: usize, count: usize) -> Words {
    let text = match (begun, count) {
        (Some(name), 1) => tf!("Stopped: a part of {name} may be gone already.", name = name),
        (Some(name), _) => {
            tf!("Stopped: {done} of {count} things were deleted, and maybe a part of {name}.", done = done, count = count, name = name)
        }
        (None, _) => tf!("Stopped: {done} of {count} things were deleted, the others are still there.", done = done, count = count),
    };
    Words::new(tr("Not everything was deleted"), text)
}

/// Emptying the Recycle Bin was stopped after so many things.
pub fn emptying(gone: u32) -> Words {
    let text = match gone {
        1 => String::from(tr("Stopped: 1 thing is gone, the others are still in the Recycle Bin.")),
        more => tf!("Stopped: {count} things are gone, the others are still in the Recycle Bin.", count = more),
    };
    Words::new(tr("Not everything was deleted"), text)
}

/// Putting things into the Recycle Bin was stopped after `done` of all `count`.
pub fn binning(done: usize, count: usize) -> Words {
    let text = tf!("Stopped: {done} of {count} things are in the Recycle Bin, the others are still where they were.", done = done, count = count);
    Words::new(tr("Not everything was deleted"), text)
}
