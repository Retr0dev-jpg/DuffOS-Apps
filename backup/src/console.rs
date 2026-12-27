//! Backup at the prompt: options, and lines of text. Nobody is asked anything here, so a file
//! that is there already is never written over: it is left as it is and named.
//!
//! What is backed up and where to is chosen in the window.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_backup::{Answer, Name};
use duffos_fs::path;
use duffos_sdk::lang::{shown, t, tf, tr};
use duffos_sdk::{env, println};

use crate::place::{Found, Here, Opening, State, is_in};
use crate::words::{self, Told};
use crate::work::{self, Job, Outcome, Wish};
use crate::{NOT_ALL, NOT_UNDERSTOOD};

/// What was asked for.
pub enum Asked<'a> {
    /// The window, which is what somebody means who says nothing else.
    Window,
    Due,
    Now,
    List,
    Check,
    Restore { backup: &'a str, path: &'a str, folder: Option<&'a str> },
}

/// How the program is used.
const USAGE: &str = t!(
    "backup                         opens the window\n\
     backup --now                   makes a backup\n\
     backup --list                  lists the backups\n\
     backup --check                 reads all of them, and says what is damaged\n\
     backup --restore BACKUP PATH   puts a file or a folder back where it was\n\
     BACKUP is a name from the list, or \"last\". What is to go into another\n\
     folder has the path of that one behind it."
);

/// Reads the words behind the name of the program; `None` if they are none of these.
pub fn read<'a>(arguments: &[&'a str]) -> Option<Asked<'a>> {
    Some(match *arguments {
        [] => Asked::Window,
        ["--due"] => Asked::Due,
        ["--now"] => Asked::Now,
        ["--list"] => Asked::List,
        ["--check"] => Asked::Check,
        ["--restore", backup, path] => Asked::Restore { backup, path, folder: None },
        ["--restore", backup, path, folder] => Asked::Restore { backup, path, folder: Some(folder) },
        _ => return None,
    })
}

pub fn explain() -> i32 {
    println!("{}", tr(USAGE));
    NOT_UNDERSTOOD
}

fn complain(why: &str) -> i32 {
    println!("backup: {why}");
    NOT_ALL
}

fn tell(told: &Told) -> i32 {
    println!("{}", told.title);
    println!("{}", told.text());
    if told.is_trouble { NOT_ALL } else { 0 }
}

/// Why the backups cannot be used, or not to write another one.
fn trouble(here: &Here, found: &Found) -> Option<String> {
    let disk = here.disk();
    Some(match &found.state {
        State::Ready => return None,
        State::NotChosen => tr("No disk for the backups was chosen yet. That is done in the window of Backup.").into(),
        State::Missing => tf!("The disk {disk} is not here.", disk = disk),
        State::Unusable(_) if found.is_locked() => tf!("The disk {disk} is locked.", disk = disk),
        State::Unusable(why) => tf!("Nothing can be written to {disk}: {why}.", disk = disk, why = shown(why)),
        State::Empty | State::Strange => tf!("There are no backups of this computer on {disk}.", disk = disk),
        State::Failed(error) => shown(error).to_string(),
    })
}

fn named(backups: &[Name], name: &str) -> Option<Name> {
    if name == "last" { backups.last().copied() } else { backups.iter().find(|backup| backup.to_string() == name).copied() }
}

/// Does what was asked for. Returns the code to end with.
pub fn run(asked: &Asked<'_>) -> i32 {
    let mut here = Here::read(false);
    let found = here.look(Opening::Asking);
    let trouble = trouble(&here, &found);
    // What is there can be read from a disk that nothing can be written to.
    let only_reads = !matches!(asked, Asked::Now) && matches!(found.state, State::Unusable(_)) && !found.is_closed();
    if let Some(trouble) = trouble.filter(|_| !only_reads) {
        return complain(&trouble);
    }
    let mut left = Vec::new();
    let mut work = |job: Job| {
        let mut skip = |taken: &duffos_backup::Taken<'_>| {
            left.push(String::from(taken.path));
            Answer::Skip
        };
        work::run(&job, &mut here, &found.store, &mut skip, &mut |_| true)
    };
    let outcome = match asked {
        Asked::Window | Asked::Due => return NOT_UNDERSTOOD,
        Asked::List => {
            for backup in &found.backups {
                println!("{backup}");
            }
            return 0;
        }
        Asked::Now => work(Job::BackUp),
        Asked::Check => work(Job::Check),
        Asked::Restore { backup, path: wanted, folder } => {
            let Some(name) = named(&found.backups, backup) else {
                return complain(&tf!("There is no backup {name}.", name = backup));
            };
            let snapshot = match work(Job::Read(name)) {
                Outcome::Read(Ok(snapshot)) => snapshot,
                Outcome::Read(Err(error)) => return complain(&words::error(&error)),
                _ => return NOT_ALL,
            };
            let from = env::folder();
            let wanted = path::normalize(&from, wanted);
            // A folder can be missing in a list that is damaged, with its files still there.
            if wanted != path::ROOT && !snapshot.things.iter().any(|thing| is_in(&thing.path, &wanted)) {
                return complain(&tf!("{path} is not in this backup.", path = wanted));
            }
            work(Job::Restore {
                snapshot: snapshot.into(),
                wish: Wish::Thing(wanted),
                folder: folder.map(|folder| path::normalize(&from, folder)),
            })
        }
    };
    let code = match outcome {
        Outcome::NotBegun => complain(words::not_begun()),
        Outcome::BackedUp(Ok(backed_up)) => tell(&words::backed_up(&backed_up)),
        Outcome::Checked(Ok(checked)) => tell(&words::checked(&checked)),
        Outcome::Restored { restored, end, settings } => tell(&words::restored(&restored, &end, settings.as_ref())),
        Outcome::BackedUp(Err(error)) => complain(&words::not_backed_up(&error)),
        Outcome::Checked(Err(error)) => complain(&words::error(&error)),
        Outcome::Read(_) | Outcome::Programs(_) | Outcome::Deleted(_) => NOT_ALL,
    };
    for path in &left {
        println!("{}", tf!("{path} is there already and was left as it is.", path = path));
    }
    if left.is_empty() { code } else { code.max(NOT_ALL) }
}
