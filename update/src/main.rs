//! `update`: takes a new version of DuffOS from the file it comes in. The version that
//! runs goes on as it is, and the next start tries the new one.
//!
//! ```text
//! update.app [-f] <file>
//! ```
//!
//! It is a program of its own and not a command of the prompt because it checks
//! signatures, and because the kernel carries a copy of the prompt with it, which is to
//! stay small. It has no window: it writes lines to whoever has started it. Nobody can be
//! asked there, so what cannot be undone it does only with `-f`.
//!
//! What an update is, who may have made one and how it is written is in
//! `duffos_pack::system`, what the next start is told in `duffos_boot::update`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};

use duffos_sdk::lang::{Locale, Plain, locale, said, shown, t, tf, tr};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::update::{self, NotEntered, NotTaken, Refusal, Stage, Update};
use duffos_sdk::{Error, env, println, rights, test_line, users};

duffos_sdk::program! {
    main: main,
    id: "update",
    name: "Update",
    version: env!("CARGO_PKG_VERSION"),
}

/// The codes the program ends with, beside 0.
const NOT_TAKEN: i32 = 1;
const NOT_UNDERSTOOD: i32 = 2;

fn main() -> i32 {
    let mut force = false;
    let mut files = env::arguments().filter(|word| {
        let is_option = *word == "-f";
        force |= is_option;
        !is_option
    });
    let (file, more) = (files.next(), files.next());
    drop(files);
    let (Some(file), None) = (file, more) else {
        println!("{}", tr("usage: update.app [-f] <file>"));
        return NOT_UNDERSTOOD;
    };
    match take(file, force) {
        Ok(code) => code,
        // Whoever has left the question knows why nothing happens.
        Err(NotTaken::NotEntered(NotEntered::System(Error::Cancelled))) => {
            println!("{}", tr("No administrator has allowed it."));
            NOT_TAKEN
        }
        Err(why) => {
            log_refusal(file, &why);
            println!(
                "{}",
                match why {
                    NotTaken::Refused(Refusal::NoMaker) => tr("This DuffOS knows no maker of updates yet.").into(),
                    why => tf!("{file} cannot be taken: {why}.", file = file, why = shown(&why)),
                }
            );
            NOT_TAKEN
        }
    }
}

/// Writes into the log why an update was not taken. Everybody can read that, and on a computer
/// with accounts what the files of a user are called is his own affair.
fn log_refusal(file: &str, why: &NotTaken) {
    let mut why = why.to_string();
    let mut called = file;
    if users::has_accounts() {
        called = "a file of a user";
        // "/Home/next.dsu cannot be read: ..."
        if let Some(rest) = why.strip_prefix(file) {
            why = format!("it{rest}");
        }
    }
    let _ = system::write_log(LogLevel::Warn, &format!("Update — {called} was not taken: {why}"));
}

/// Checks the update. The partition the computer starts from is everybody's, as the system
/// is: on a computer with accounts an administrator has to allow what comes behind the first
/// look at the file. He allows it until the program ends, so also what is written then.
fn check(file: &str) -> Result<Update, NotTaken> {
    match update::check_file(file, |_, _| {}) {
        Err(NotTaken::NotEntered(NotEntered::System(error))) if rights::needs_administrator(error) => {
            let update = update::known(file)?;
            let wish = said!("Update to DuffOS {version}", version = Plain(&update.head.description.version));
            rights::as_administrator(&wish).map_err(NotEntered::System)?;
            update::check_file(file, |_, _| {})
        }
        checked => checked,
    }
}

/// Checks the update and takes it. Returns the code to end with.
fn take(file: &str, force: bool) -> Result<i32, NotTaken> {
    let checked = check(file)?;
    let Update { update, gives_up, .. } = &checked;
    let (head, description) = (&update.head, &update.head.description);
    let version = &description.version;
    let size = |locale: &Locale| locale.size(head.bytes);
    println!(
        "{}",
        tf!(
            "DuffOS {version} of {date}, signed by {maker}: {count} files, {size}.",
            version = version,
            date = description.date,
            maker = shown(&update.maker),
            count = head.files.len(),
            size = size(locale())
        )
    );
    if !description.about.is_empty() {
        println!("{}", description.about);
    }
    if let Some(before) = gives_up {
        println!("{}", tf!("DuffOS {before} has to make room for it, and one cannot go back to it any more.", before = before));
        if !force {
            println!("{}", tr("Nothing was changed. With -f it is taken all the same."));
            return Ok(NOT_TAKEN);
        }
    }

    let mut before: Option<(Stage, String)> = None;
    update::take_file(file, &checked, |stage, name, _| {
        if before.as_ref().is_none_or(|(old, _)| *old != stage) {
            println!(
                "{}",
                tr(match stage {
                    Stage::Writing => t!("Writing it..."),
                    Stage::Checking => t!("Reading it again..."),
                })
            );
        }
        // For the scenario that switches the machine off in the middle.
        if before.as_ref().is_none_or(|(old, last)| *old != stage || last != name) {
            test_line!("update", "{} {name}", if stage == Stage::Writing { "writes" } else { "reads" });
            before = Some((stage, name.into()));
        }
    })?;
    let _ = system::write_log(
        LogLevel::Ok,
        &format!(
            "Prepared DuffOS {version} ({} files, {}); it is tried at the next start",
            head.files.len(),
            size(&duffos_sdk::lang::ENGLISH)
        ),
    );
    println!("{}", tf!("DuffOS {version} is ready. It is used from the next start.", version = version));
    Ok(0)
}
