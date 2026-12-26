//! The copies of files that were opened out of an archive.
//!
//! A program can open a file and nothing inside of an archive, so it gets a copy, and that lies on
//! the disk of the computer, wherever the archive is. That of an encrypted stick may be one that
//! nobody else is to read, so no copy stays longer than it is needed: the window has a folder of
//! its own for them, which goes with it. What was left by a window that was ended from outside,
//! or by a power cut, goes when the next one opens.
//!
//! Somebody may have changed such a copy. It does not go without a question then.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::ops;
use duffos_sdk::files::{self as fs, Timestamp, path};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::{env, system, test_line};
use files::Disk;

/// The folder with the folders of all windows, in the one for what is only needed for a while.
const FOLDER: &str = "opened";

/// How long a file is, and when it was changed.
type State = (u64, Option<Timestamp>);

fn state_of(file: &str) -> Option<State> {
    fs::metadata(file).ok().map(|found| (found.size, found.modified))
}

/// What this window has opened.
pub struct Opened {
    /// The folder of this window. It is there as soon as something is in it.
    folder: String,
    /// The copies, each as it was made.
    copies: Vec<(String, Option<State>)>,
}

impl Opened {
    /// Deletes what windows have left that are not there any more.
    pub fn new() -> Self {
        let all = path::join(files::archive::temporary(), FOLDER);
        let own = env::program();
        // The numbers of programs begin anew with each start of the system, so what has the number
        // of this one is of another. Without the list nobody knows which of the others are there.
        let running = system::tasks().map(|found| found.tasks);
        let is_there = |name: &str| match (name.parse(), &running) {
            (Ok(number), _) if number == own => false,
            (Ok(number), Ok(tasks)) => {
                let is_archive = |icon: u8| icon == Icon::Archive.number();
                tasks.iter().any(|task| task.program == Some(number) && is_archive(task.icon))
            }
            (Ok(_), Err(_)) => true,
            (Err(_), _) => false,
        };
        for left in fs::list(&all).unwrap_or_default() {
            if !is_there(&left.name) {
                delete(&path::join(&all, &left.name));
            }
        }
        Self { folder: path::join(&all, &alloc::format!("{own}")), copies: Vec::new() }
    }

    /// Where a copy goes of something in an archive with this name.
    pub fn folder_for(&self, stem: &str) -> String {
        path::join(&self.folder, stem)
    }

    /// Notes a copy that was just made.
    pub fn note(&mut self, copy: &str) {
        self.copies.retain(|(known, _)| known != copy);
        self.copies.push((copy.into(), state_of(copy)));
    }

    /// The names of those that somebody has changed since.
    pub fn changed(&self) -> Vec<&str> {
        let is_changed = |copy: &str, before: &Option<State>| {
            let now = state_of(copy);
            now.is_some() && now != *before
        };
        let changed = self.copies.iter().filter(|(copy, before)| is_changed(copy, before));
        changed.filter_map(|(copy, _)| path::file_name(copy)).collect()
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if !self.copies.is_empty() {
            delete(&self.folder);
        }
    }
}

/// Deletes the folder of a window, and that of all of them with the last one. If something in it
/// is in use it stays, until the next window opens.
fn delete(folder: &str) {
    match ops::remove(&mut Disk, folder, &mut || true) {
        Ok(()) => test_line!("archive", "deleted {folder}"),
        Err(_) => test_line!("archive", "could not delete all of {folder}"),
    }
    // It has others in it, or it is gone.
    let _ = fs::remove(path::parent(folder));
}
