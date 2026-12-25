//! Programs and Updates: takes a new version of DuffOS from the file it comes in, and goes
//! back to the one before. The version that runs goes on as it is; the next start tries
//! the new one.
//!
//! ```text
//! update.app                 the window, which says which versions there are
//! update.app <file>          the same with this file, a new version of DuffOS
//! update.app [-f] <file>     in the Command Prompt: lines of text instead ([`console`])
//! ```
//!
//! The window has one page so far, *Updates* ([`updates`]). It never waits: whatever takes
//! its time a second thread does ([`work`]), so that it can be moved, asked and stopped
//! meanwhile.
//!
//! It is a program of its own and not a command of the prompt because it checks
//! signatures, and because the kernel carries a copy of the prompt with it, which is to
//! stay small.
//!
//! What an update is, who may have made one and how it is written is in
//! `duffos_pack::system`, what the next start is told in `duffos_boot::update`.

#![no_std]
#![no_main]

extern crate alloc;

mod console;
mod paint;
mod updates;
mod work;

use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use duffos_sdk::files::path;
use duffos_sdk::gui::window::Window;
use duffos_sdk::lang::tr;
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::update::{NotTaken, Stage};
use duffos_sdk::{env, println, process, users};

duffos_sdk::program! {
    main: main,
    id: "update",
    name: "Programs and Updates",
    version: env!("CARGO_PKG_VERSION"),
    window: "560x400",
    window_min: "500x380",
    window_when_read: "no",
    icon: "#2E8B57 block 4 4 56 56 12; #FFFFFF line 32 14 32 38 6, line 21 28 32 39 6, line 43 28 32 39 6, line 18 50 46 50 6",
    single: "yes",
    opens: "dsu",
    about: "Takes new versions of DuffOS, and goes back to the one before.",
}

/// The codes the program ends with, beside 0.
const NOT_TAKEN: i32 = 1;
const NOT_UNDERSTOOD: i32 = 2;

fn main() -> i32 {
    let words: Vec<&str> = env::arguments().filter(|word| !word.is_empty()).collect();
    let files: Vec<&str> = words.iter().copied().filter(|word| *word != console::FORCE).collect();
    if let Some(window) = Window::open() {
        // Whoever starts it with a window is asked there about everything.
        updates::run(window, files.first().map(|file| path::normalize(&env::folder(), file)));
        return 0;
    }
    match files.as_slice() {
        [file] => console::take(file, files.len() < words.len()),
        // There is nothing to be read then. It shows itself in a window, or the one that is
        // there comes to the front.
        [] => match process::spawn_detached(env::path(), &[]) {
            Ok(_) => 0,
            Err(error) => {
                println!("{}", process::describe(error));
                NOT_TAKEN
            }
        },
        _ => {
            println!("{}", tr("usage: update.app [-f] <file>"));
            NOT_UNDERSTOOD
        }
    }
}

/// Writes down why the update in a file was not taken. Everybody can read that, and on a computer
/// with accounts what the files of a user are called is his own affair.
fn log_refusal(file: &str, why: &NotTaken) {
    let level = if *why == NotTaken::Stopped { LogLevel::Info } else { LogLevel::Warn };
    let mut why = why.to_string();
    let mut called = file;
    if users::has_accounts() {
        called = "a file of a user";
        // "/Home/next.dsu cannot be read: ..."
        if let Some(rest) = why.strip_prefix(file) {
            why = format!("it{rest}");
        }
    }
    let _ = system::write_log(level, &format!("Update — {called} was not taken: {why}"));
}

/// What is being done with a file, for the test scenarios.
fn what_it_does(stage: Stage) -> &'static str {
    match stage {
        Stage::Writing => "writes",
        Stage::Checking => "reads",
        Stage::Entering => "enters",
    }
}

/// Writes down that a version was brought, of so many files and bytes.
fn log_prepared(version: &str, files: usize, bytes: u64) {
    let size = duffos_sdk::lang::ENGLISH.size(bytes);
    let _ = system::write_log(
        LogLevel::Ok,
        &format!("Prepared DuffOS {version} ({files} files, {size}); it is tried at the next start"),
    );
}
