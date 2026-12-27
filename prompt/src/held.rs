//! Test builds of the system only: the commands `crash files ...`, with which the prompt keeps a
//! file open.
//!
//! * `crash files hold <file>`: opens it, for reading and writing, in the place of the one before,
//! * `crash files read`: reads it once more from the start, and says what is there now,
//! * `crash files free`: closes it. The end of this program does so as well.

use alloc::format;
use alloc::string::String;

use duffos_sdk::fs::{self, File, Options};
use duffos_sdk::sync::Mutex;
use duffos_shell::Env;

use crate::Session;

/// The one that is open.
static HELD: Mutex<Option<File>> = Mutex::new(None);

/// Carries out what comes behind `crash files`.
pub fn command(words: &str, session: &mut Session) {
    let mut held = HELD.lock();
    let said = match words.split_once(' ').unwrap_or((words, "")) {
        ("hold", path) if !path.is_empty() => {
            // The one before is closed first: it may be the same.
            *held = None;
            Options::new().read().write().open(path).map(|file| {
                *held = Some(file);
                format!("{path} is open.\n")
            })
        }
        ("free", "") => Ok(if held.take().is_some() { "It is closed." } else { "There is none." }).map(|said| format!("{said}\n")),
        ("read", "") => match &*held {
            Some(file) => {
                let mut start = [0; 64];
                file.read_at(0, &mut start).map(|count| format!("It says \"{}\".\n", String::from_utf8_lossy(&start[..count])))
            }
            None => Ok("There is none.\n".into()),
        },
        _ => Ok("crash files: there is no such test\n".into()),
    };
    session.print(&said.unwrap_or_else(|error| format!("crash files: {}\n", fs::describe(error))));
}
