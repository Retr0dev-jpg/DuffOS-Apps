//! `--due`: what the desktop starts when a backup may be due. Nobody has asked for it, so it
//! works in what the others leave of the computer, and says in a notice what has come of it.

use duffos_backup::{Answer, Today};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::process::{self, Level};
use duffos_sdk::{files, test_line};

use crate::place::{Here, State};
use crate::words;
use crate::work::{self, Job, Outcome};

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
    let is_there = || found.insert(here.look()).state == State::Ready;
    match here.choice.today(files::clock(), is_there) {
        Today::Nothing => {
            test_line!("backup", "nothing is due");
            return 0;
        }
        Today::SayItIsMissing => {
            let disk = here.disk();
            let (title, text) = match found.map(|found| found.state) {
                Some(State::Unusable(why)) => {
                    let text = tf!("Nothing can be written to {disk}: {why}.", disk = disk, why = shown(&why));
                    (tr("The backup cannot be made"), text)
                }
                Some(State::Empty | State::Strange | State::Failed(_)) => {
                    let text = tf!(
                        "The backups of this computer are not on the disk {disk}, and nothing was written to it. Backup in the Menu \
                         shows what can be done.",
                        disk = disk
                    );
                    (tr("The backup cannot be made"), text)
                }
                _ => {
                    let text = tf!("A backup is due. It is made as soon as the disk {disk} is plugged in.", disk = disk);
                    (tr("The disk for the backup is not here"), text)
                }
            };
            notice(title, &text, Kind::Warning);
            let mut choice = here.choice.clone();
            choice.is_told = true;
            let _ = here.save(choice);
            return 1;
        }
        Today::BackUp => {}
    }
    let store = found.map(|found| found.store).unwrap_or_default();
    // It only reads the files, so there is nothing to be asked and nobody to be told.
    match work::run(&Job::BackUpIfDue, &mut here, &store, &mut |_| Answer::Skip, &mut |_| true) {
        Outcome::BackedUp(Ok(done)) => {
            let told = words::backed_up(&done);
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
