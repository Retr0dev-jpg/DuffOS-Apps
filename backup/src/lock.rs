//! One at a time: while a backup is made, put back or checked, nobody else begins with one.
//!
//! The library for backups wants to be alone in its folder. The window and the program that the
//! desktop starts when a backup is due are two programs, so a folder tells the one of the other.
//! In it there is always one more, and what that one is called says who is at work: nobody
//! ([`FREE`]), or the program with this number. Giving it another name is one step for the file
//! system, so of two that try at the same moment only one gets it.
//!
//! A program that was ended, or a computer that was switched off, leaves its name behind. It
//! counts as long as there is a Backup that has this number.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_fs::path;
use duffos_sdk::files::{self, FsError};
use duffos_sdk::lang::tr;
use duffos_sdk::{env, system, time};

/// Whoever is signed in is the only one who works at the computer, so it can be among his files.
pub const FOLDER: &str = "/Home/AppData/backup/at work";
/// What the folder inside is called while nobody works.
const FREE: &str = "nobody";
/// How long the one who makes the folder can take until there is something in it.
const MAKING_MS: u64 = 1000;

/// The work belongs to this program until this is let go of.
pub struct AtWork {
    name: String,
}

/// Why it does not.
pub enum NotNow {
    /// Another Backup works.
    Busy,
    Failed(FsError),
}

impl Drop for AtWork {
    fn drop(&mut self) {
        // If that cannot be done, the number says that nobody works once the program has ended.
        let _ = files::rename(&self.name, &path::join(FOLDER, FREE));
    }
}

/// What the folder inside is called now; `None` if there is none.
fn holder() -> Result<Option<String>, FsError> {
    match files::list(FOLDER) {
        Ok(inside) => Ok(inside.into_iter().map(|thing| thing.name).next()),
        Err(FsError::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether the program with the number in this name is a Backup that runs. This one is known
/// not to have it: whoever has it does not ask.
fn is_at_work(name: &str) -> bool {
    let Ok(number) = name.parse::<u32>() else { return false };
    let is_it = |task: &system::Task| task.program == Some(number) && [tr("Backup"), "Backup", "backup"].contains(&task.name.as_str());
    number != env::program() && system::tasks().is_ok_and(|tasks| tasks.tasks.iter().any(is_it))
}

/// Whether another Backup works.
pub fn is_taken() -> bool {
    holder().ok().flatten().is_some_and(|name| is_at_work(&name))
}

/// Takes the work for this program, if nobody else has it.
pub fn take() -> Result<AtWork, NotNow> {
    let own = path::join(FOLDER, &env::program().to_string());
    let free = path::join(FOLDER, FREE);
    if holder().map_err(NotNow::Failed)?.is_none() {
        files::create_dirs(path::parent(FOLDER)).map_err(NotNow::Failed)?;
        match files::create_dir(FOLDER) {
            Ok(()) => {}
            // Whoever has made it puts something in, unless he was cut off right there.
            Err(FsError::AlreadyExists) => {
                let _ = time::sleep_ms(MAKING_MS);
            }
            Err(error) => return Err(NotNow::Failed(error)),
        }
        if holder().map_err(NotNow::Failed)?.is_none() {
            match files::create_dir(&free) {
                Ok(()) | Err(FsError::AlreadyExists) => {}
                Err(error) => return Err(NotNow::Failed(error)),
            }
        }
    }
    let name = holder().map_err(NotNow::Failed)?.unwrap_or_else(|| FREE.into());
    if is_at_work(&name) {
        return Err(NotNow::Busy);
    }
    match files::rename(&format!("{FOLDER}/{name}"), &own) {
        Ok(()) => Ok(AtWork { name: own }),
        // Another one was quicker.
        Err(FsError::NotFound) => Err(NotNow::Busy),
        Err(error) => Err(NotNow::Failed(error)),
    }
}
