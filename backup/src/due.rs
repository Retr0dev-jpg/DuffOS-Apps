//! `--due`: what the desktop starts when a backup may be due. Nobody has asked for it, so it
//! works in what the others leave of the computer, and says in a notice what has come of it.

use duffos_backup::{Answer, Obstacle, Today};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::process::{self, Level};
use duffos_sdk::{files, test_line, time};

use crate::place::{Found, Here, Opening, State};
use crate::words;
use crate::work::{self, Job, Outcome};

/// How long to wait until a disk that is being checked is looked at again.
const CHECKED_MS: u64 = 5000;

/// Looks at the disk with the backups. While it is checked for damage nobody gets at its files:
/// that is over sooner or later, and nobody waits for this program.
fn look(here: &Here) -> Found {
    loop {
        let found = here.look(Opening::Quietly);
        if found.volume.as_ref().is_none_or(|volume| volume.progress.is_none()) {
            return found;
        }
        let _ = time::sleep_ms(CHECKED_MS);
    }
}

fn notice(title: &str, text: &str, kind: Kind) {
    test_line!("backup", "notice: {title} / {}", text.replace('\n', " "));
    // Whoever cannot be told now finds it in the window.
    let _ = notify::show(&Notification { title, text, kind, argument: None });
}

/// Makes a backup if one is due and its disk is there. Returns the code to end with.
pub fn run() -> i32 {
    let _ = process::set_level(Level::Background);
    let mut here = Here::read(false);
    let mut found = None;
    let obstacle = || match found.insert(look(&here)).state {
        State::Ready => None,
        State::Missing | State::NotChosen => Some(Obstacle::Missing),
        State::Unusable(_) | State::Empty | State::Strange | State::Failed(_) => Some(Obstacle::Unusable),
    };
    match here.choice.today(files::clock(), obstacle) {
        Today::Nothing => {
            test_line!("backup", "nothing is due");
            return 0;
        }
        Today::Say(obstacle) => {
            let disk = here.disk();
            let is_locked = found.as_ref().is_some_and(Found::is_locked);
            let (title, text) = match found.map(|found| found.state) {
                _ if is_locked => {
                    // The desktop begins it when the disk is there.
                    let text = tf!("A backup is due. It is made as soon as the disk {disk} is opened with its password.", disk = disk);
                    (tr("The disk for the backup is locked"), text)
                }
                _ if obstacle == Obstacle::Missing => {
                    let text = tf!("A backup is due. It is made as soon as the disk {disk} is plugged in.", disk = disk);
                    (tr("The disk for the backup is not here"), text)
                }
                Some(State::Unusable(why)) => {
                    let text = tf!("Nothing can be written to {disk}: {why}.", disk = disk, why = shown(&why));
                    (tr("The backup cannot be made"), text)
                }
                _ => {
                    let text = tf!(
                        "The backups of this computer are not on the disk {disk}, and nothing was written to it. Backup in the Menu \
                         shows what can be done.",
                        disk = disk
                    );
                    (tr("The backup cannot be made"), text)
                }
            };
            notice(title, &text, Kind::Warning);
            let mut choice = here.choice.clone();
            choice.told = Some(obstacle);
            let _ = here.save(choice);
            return 1;
        }
        Today::BackUp => {}
    }
    let store = found.map(|found| found.store).unwrap_or_default();
    // It only reads the files, so there is nothing to be asked and nobody to be told.
    match work::run(&Job::BackUpIfDue, &mut here, &store, &mut |_| Answer::Skip, &mut |_| true) {
        Outcome::BackedUp(Ok(backed_up)) => {
            let told = words::backed_up(&backed_up);
            let kind = if told.is_trouble { Kind::Warning } else { Kind::Info };
            // Which files it is about is no matter for a notice.
            notice(&told.title, &told.lines.join("\n"), kind);
            0
        }
        Outcome::BackedUp(Err(error)) => {
            notice(tr("The backup was not finished"), &words::not_backed_up(&error), Kind::Problem);
            1
        }
        // Somebody makes one, or has just made it.
        _ => 1,
    }
}
