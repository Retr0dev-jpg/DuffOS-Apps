//! Archive: shows what is in a ZIP, tar or gzip archive, unpacks it, makes one
//! and adds to one.
//!
//! Started with an archive, it shows what is in it ([`browse`]). Started with
//! something to do, it does that in a small window with a bar and "Cancel"
//! ([`job`]), which closes by itself: this is how the File Explorer and the
//! window of an archive have work done, so that they stay usable meanwhile.
//! Whoever reads what the program writes, as the Command Prompt does, gets no
//! window but lines of text ([`console`]).
//!
//! The words it is started with are in `duffos_archive::words`, and everything
//! that is done with an archive is in `duffos_archive::volume`, with the tests.

#![no_std]
#![no_main]

extern crate alloc;

mod browse;
mod console;
mod job;
mod opened;
mod work;

use alloc::vec::Vec;

use duffos_archive::words::{self, Task};
use duffos_sdk::gui::window::Window;
use duffos_sdk::{env, process};

duffos_sdk::program! {
    main: main,
    id: "archive",
    name: "Archive",
    version: env!("CARGO_PKG_VERSION"),
    window: "640x420",
    window_min: "360x170",
    window_when_read: "no",
    icon: "archive",
    opens: "zip, tar, gz, tgz",
    about: "Looks into ZIP, tar and gzip archives, unpacks them and makes them.",
}

/// The code of a program that has not done all it was asked for.
const NOT_ALL: i32 = 1;
/// The code of a program that has not understood what it was asked for.
const NOT_UNDERSTOOD: i32 = 2;

fn main() -> i32 {
    let arguments: Vec<&str> = env::arguments().filter(|word| !word.is_empty()).collect();
    let task = words::read(&arguments, &env::folder());
    match (task, Window::open()) {
        (Ok(Task::Show(archive)), Some(window)) => browse::run(window, archive),
        // There is nothing to be read then. It shows itself in a window.
        (Ok(Task::Show(_)), None) => match process::spawn_detached(env::path(), &arguments) {
            Ok(_) => return 0,
            Err(error) => return console::complain(&process::describe(error)),
        },
        (Ok(Task::List(archive)), Some(window)) => browse::run(window, Some(archive)),
        (Ok(Task::List(archive)), None) => return console::list(&archive),
        (Ok(Task::Do(job)), Some(window)) => return job::run(window, &job),
        (Ok(Task::Do(job)), None) => return console::run(&job),
        (Err(wrong), window) => return console::explain(window, &wrong),
    }
    0
}
