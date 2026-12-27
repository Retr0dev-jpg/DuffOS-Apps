//! Taking a program off the system that was installed from a package, for Settings and
//! for the Command Prompt: what goes with it is the same in both.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_desk::{shortcut, standard};
use duffos_sdk::packages::{self, Failure, Installed, Kept, UninstallError};
use duffos_sdk::system::{self, LogLevel};

use crate::Disk;

/// What went with a program.
pub struct TakenOff {
    /// Its shortcuts on the desktop, by the names of their files.
    pub shortcuts: Vec<String>,
    /// Why some of its files are still there, if they are. The next start removes them.
    pub left: Option<Failure>,
    /// Why the files it has kept for the user could not be deleted, if they were to be.
    pub kept: Option<Failure>,
}

/// Takes the program off, and its shortcuts off the desktop, where they would lead
/// nowhere. The log hears of it, also if it does not work. `kept` says what becomes of the
/// files that it has kept for the user, and `whose` is the program that does it, for the log.
pub fn take_off(program: &Installed, kept: Kept, whose: &str) -> Result<TakenOff, UninstallError> {
    let Installed { name, version, folder, .. } = program;
    let removed = packages::uninstall(&program.id, kept).inspect_err(|error| {
        let _ = system::write_log(LogLevel::Warn, &format!("{whose} — {name} was not uninstalled: {error}"));
    })?;
    let _ = system::write_log(LogLevel::Ok, &format!("Uninstalled {name} {version} ({folder})"));
    let shortcuts = shortcut::remove_those_to(&mut Disk, standard::FOLDER, &program.id);
    if !shortcuts.is_empty() {
        // What the user has called them is his own affair, and everybody can read the log.
        let count = if shortcuts.len() == 1 { String::from("1 shortcut") } else { format!("{} shortcuts", shortcuts.len()) };
        let _ = system::write_log(LogLevel::Ok, &format!("Took {name} off the desktop ({count})"));
    }
    if let Some(left) = &removed.left {
        let _ = system::write_log(
            LogLevel::Warn,
            &format!("{whose} — files of {name} could not be removed yet ({left}); the next start removes them"),
        );
    }
    if let Some(why) = &removed.kept {
        let _ = system::write_log(LogLevel::Warn, &format!("{whose} — what {name} has kept in AppData was not all deleted ({why})"));
    } else if kept == Kept::Delete {
        let _ = system::write_log(LogLevel::Ok, &format!("Deleted what {name} has kept in AppData"));
    }
    Ok(TakenOff { shortcuts, left: removed.left, kept: removed.kept })
}
