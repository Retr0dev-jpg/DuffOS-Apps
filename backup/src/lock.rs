//! One at a time: while a backup is made, put back or checked, nobody else begins with one.
//!
//! The library for backups wants to be alone in its folder. The window and the program that the
//! desktop starts when a backup is due are two programs, so a folder tells the one of the other.
//! In it there is always one more, and what that one is called says who is at work: nobody
//! ([`FREE`]), or the program with this number. Giving it another name is one step for the file
//! system, so of two that try at the same moment only one gets it. The two folders are made
//! elsewhere and put in their place together, which is one step as well.
//!
//! A program that was ended, or a computer that was switched off, leaves its name behind. It
//! counts as long as there is a Backup that has this number.
//!
//! Where nothing can be written, because the volume of the system is full or damaged, there is no
//! such folder. That is no reason to refuse: it may be the very moment at which somebody wants
//! his files on another disk. Then a Backup works if it is the only one that runs.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_fs::path;
use duffos_sdk::files::{self, FsError};
use duffos_sdk::lang::tr;
use duffos_sdk::{env, system};

/// Whoever is signed in is the only one who works at the computer, so it can be among his files.
const FOLDER: &str = "/Home/AppData/backup/at work";
/// What the folder inside is called while nobody works.
const FREE: &str = "nobody";

/// The work belongs to this program until this is let go of.
pub struct AtWork {
    /// The folder that has the number of this program, if there is one.
    name: Option<String>,
}

impl Drop for AtWork {
    fn drop(&mut self) {
        if let Some(name) = &self.name {
            // If that cannot be done, the number says that nobody works once the program has ended.
            let _ = files::rename(name, &path::join(FOLDER, FREE));
        }
    }
}

/// What is in the folder; `None` if there is no such folder.
fn inside() -> Result<Option<Vec<String>>, FsError> {
    match files::list(FOLDER) {
        Ok(inside) => Ok(Some(inside.into_iter().map(|thing| thing.name).collect())),
        Err(FsError::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether another Backup runs for which `is_it` holds. This program is known not to be at work:
/// whoever is does not ask.
fn runs(is_it: impl Fn(u32) -> bool) -> bool {
    let is_backup = |task: &system::Task| [tr("Backup"), "Backup", "backup"].contains(&task.name.as_str());
    let is_another = |task: &system::Task| task.program.is_some_and(|number| number != env::program() && is_it(number));
    system::tasks().is_ok_and(|tasks| tasks.tasks.iter().any(|task| is_backup(task) && is_another(task)))
}

/// Whether the program that has given a folder this name is still at work.
fn is_at_work(name: &str) -> bool {
    name.parse().is_ok_and(|number| runs(|other| other == number))
}

/// Lets go of what a program with the number of this one has left behind. The numbers begin anew
/// with each start of the computer, and a window that is only open would seem to be at work.
pub fn let_go_of_old() {
    let _ = files::rename(&path::join(FOLDER, &env::program().to_string()), &path::join(FOLDER, FREE));
}

/// Whether another Backup works.
pub fn is_taken() -> bool {
    inside().ok().flatten().is_some_and(|names| names.iter().any(|name| is_at_work(name)))
}

/// Makes the two folders, unless somebody else has just done so.
fn make() -> Result<(), FsError> {
    let own = format!("{FOLDER} {}", env::program());
    files::create_dirs(&path::join(&own, FREE))?;
    match files::rename(&own, FOLDER) {
        Err(FsError::AlreadyExists) => files::remove(&path::join(&own, FREE)).and_then(|()| files::remove(&own)),
        done => done,
    }
}

/// Gives the folder inside the number of this program. `None` if somebody else has it.
fn take_folder() -> Result<Option<String>, FsError> {
    if inside()?.is_none() {
        make()?;
    }
    let names = inside()?.unwrap_or_default();
    if names.iter().any(|name| is_at_work(name)) {
        return Ok(None);
    }
    let own = path::join(FOLDER, &env::program().to_string());
    let done = match names.first() {
        Some(name) => files::rename(&path::join(FOLDER, name), &own),
        // Somebody has tidied up here.
        None => files::create_dir(&own),
    };
    match done {
        Ok(()) => Ok(Some(own)),
        // Another one was quicker.
        Err(FsError::NotFound | FsError::AlreadyExists) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Takes the work for this program. `None` if somebody else has it.
pub fn take() -> Option<AtWork> {
    match take_folder() {
        Ok(name) => name.map(|name| AtWork { name: Some(name) }),
        Err(_) => (!runs(|_| true)).then_some(AtWork { name: None }),
    }
}
