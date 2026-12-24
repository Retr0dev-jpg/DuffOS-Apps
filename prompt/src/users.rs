//! Test builds of the system only: the commands `crash users ...`, which do what the
//! Settings program does with the users of the computer.
//!
//! * `crash users`: the users there are,
//! * `crash users create <standard | administrator> <name>`: makes one,
//! * `crash users password <number>`: another password for one,
//! * `crash users rename <number> <name>`, `crash users picture <number> <picture>`,
//!   `crash users allow <number> <standard | administrator>`: changes one,
//! * `crash users remove <number> <keep | delete>`: removes one, and says what becomes of
//!   the files,
//! * `crash users cut <changes>`: the computer restarts as if the power had failed when the
//!   disk was changed so many times by one of these,
//! * `crash users hold <changes> <seconds>`: at that point nothing goes on for so long,
//! * `crash users lock`, `crash users sign out`: ends what the user does, for a while or for
//!   good.

use alloc::format;
use alloc::string::String;

use duffos_sdk::Error;
use duffos_sdk::system::test;
use duffos_sdk::users::{self, Files, Kind};
use duffos_shell::Env;

use crate::Session;

fn kind(word: &str) -> Option<Kind> {
    match word {
        "standard" => Some(Kind::Standard),
        "administrator" => Some(Kind::Administrator),
        _ => None,
    }
}

fn list() -> Result<String, Error> {
    let mut text = String::new();
    for user in users::list()? {
        text.push_str(&format!(
            "{} {}: {}, /Users/{}, picture {}{}{}\n",
            user.number,
            user.name,
            if user.kind == Kind::Administrator { "administrator" } else { "standard" },
            user.folder,
            user.picture,
            if user.has_password { ", has a password" } else { "" },
            if user.is_signed_in { ", is signed in" } else { "" },
        ));
    }
    Ok(if text.is_empty() { String::from("There are no accounts.\n") } else { text })
}

/// Carries out what comes behind `crash users`. `None` if that says nothing.
fn run(words: &str) -> Option<Result<String, Error>> {
    let (what, rest) = words.split_once(' ').unwrap_or((words, ""));
    let (first, second) = rest.split_once(' ').unwrap_or((rest, ""));
    let number = || first.parse::<u32>().ok();
    let done = |result: Result<(), Error>| result.map(|()| String::from("Done.\n"));
    Some(match (what, rest) {
        ("", _) => list(),
        ("create", _) => users::create(second, kind(first)?, 0).map(|number| format!("{second} is user {number}.\n")),
        ("password", _) => done(users::change_password(number()?)),
        ("rename", _) => done(users::rename(number()?, second)),
        ("picture", _) => done(users::set_picture(number()?, second.parse().ok()?)),
        ("allow", _) => done(users::set_kind(number()?, kind(second)?)),
        ("remove", _) => {
            let files = match second {
                "keep" => Files::Keep,
                "delete" => Files::Delete,
                _ => return None,
            };
            done(users::remove(number()?, files))
        }
        ("cut", _) => done(test::cut_the_power(first.parse().ok()?)),
        ("hold", _) => done(test::hold_users(first.parse().ok()?, second.parse::<u64>().ok()?.checked_mul(1000)?)),
        ("lock", "") => done(users::lock()),
        ("sign", "out") => done(users::sign_out()),
        _ => return None,
    })
}

/// Carries out what comes behind `crash users`.
pub fn command(words: &str, session: &mut Session) {
    session.print(&match run(words.trim()) {
        Some(Ok(answer)) => answer,
        Some(Err(error)) => format!("crash users: {}\n", users::describe(error)),
        None => String::from("crash users: create, password, rename, picture, allow, remove, cut, hold, lock or sign out\n"),
    });
}
