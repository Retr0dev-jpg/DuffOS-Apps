//! What has come of something, in sentences: for the window, for a notice and for the prompt.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_backup::{BackupError, Checked, Name, Restored, Trouble, extras};
use duffos_explorer::words;
use duffos_sdk::files::{self, FsError, Timestamp};
use duffos_sdk::gui::widgets::explain;
use duffos_sdk::lang::{Say, locale, shown, tf, tr};

use crate::work::{self, BackedUp, Settings};

/// So many files are named; the others are counted.
const MOST_NAMED: usize = 100;

/// What has come of something: a sentence for the title, more of them, and the files that they
/// are about.
#[derive(Default)]
pub struct Told {
    pub title: String,
    pub lines: Vec<String>,
    pub files: Vec<String>,
    /// Somebody has to know it, and it does not do to say it in passing.
    pub is_trouble: bool,
}

impl Told {
    fn new(title: &str) -> Self {
        Self { title: title.into(), ..Self::default() }
    }

    pub fn failed(title: &str, why: String) -> Self {
        Self { lines: [why].into(), is_trouble: true, ..Self::new(title) }
    }

    /// Something that is not as it should be, with the files it is about.
    fn trouble(&mut self, line: String, files: impl IntoIterator<Item = String>) {
        self.is_trouble = true;
        self.lines.push(line);
        self.files.extend(files);
    }

    /// Everything but the title, a paragraph for each.
    pub fn text(&self) -> String {
        let mut lines = self.lines.clone();
        if !self.files.is_empty() {
            lines.push(String::new());
            lines.extend(self.files.iter().take(MOST_NAMED).cloned());
        }
        if let Some(more) = self.files.len().checked_sub(MOST_NAMED).filter(|more| *more > 0) {
            lines.push(tf!("and {count} more", count = more));
        }
        lines.join("\n")
    }
}

fn files(count: u64) -> String {
    if count == 1 { tr("1 file").into() } else { tf!("{count} files", count = locale().grouped(count)) }
}

/// Which backup: by the day and the time it was made.
pub fn backup(name: &Name) -> String {
    words::long_date(Some(name.made))
}

/// When something was, seen from now.
pub fn when(time: Timestamp) -> String {
    words::date(Some(time), files::clock())
}

/// A file with the reason why nothing came of it.
fn with_reason(path: &str, why: &dyn Say) -> String {
    format!("{path}: {}", shown(why))
}

fn explained((path, error): &(String, FsError)) -> String {
    format!("{path}: {}", explain(*error))
}

/// Why something with the backups came to nothing.
pub fn error(error: &BackupError) -> String {
    if work::is_gone(error) {
        return tr("The disk with the backups was taken out before the work was done.").into();
    }
    shown(error).to_string()
}

/// The same of a backup: what is there already is not lost, and there is something to be done.
pub fn not_backed_up(why: &BackupError) -> String {
    match why {
        _ if work::is_gone(why) => {
            tr("The disk with the backups was taken out before the work was done. The next backup goes on from there.").into()
        }
        BackupError::NoRoom => {
            tr("There is not enough room on the disk. Older backups can be deleted, or another disk chosen.").into()
        }
        BackupError::Stopped => tr("It was stopped. What was done so far is not lost: the next backup goes on from there.").into(),
        why => error(why),
    }
}

/// Why nothing was begun.
pub fn not_begun() -> &'static str {
    tr("Another program is at work with the backups at the moment.")
}

pub fn backed_up(backed_up: &BackedUp) -> Told {
    let BackedUp { done, damaged } = backed_up;
    let mut told = Told::new(tr("Backed up"));
    told.lines.push(tf!(
        "In the backup: {files}. New on the disk: {size}.",
        files = files(done.files),
        size = locale().size(done.written)
    ));
    match done.unread.len() {
        0 => {}
        1 => {
            told.title = tr("Backed up, but 1 file could not be read").into();
            told.trouble(tr("1 file could not be read and is not in the backup.").into(), done.unread.iter().map(explained));
        }
        count => {
            told.title = tf!("Backed up, but {count} files could not be read", count = count);
            told.trouble(tf!("{count} files could not be read and are not in the backup.", count = count), done.unread.iter().map(explained));
        }
    }
    if !done.cut.is_empty() {
        let text = tr("Some folders could not be read whole. What is missing in them is not in the backup.");
        told.trouble(text.into(), done.cut.iter().map(explained));
    }
    for disk in damaged {
        if done.unread.is_empty() {
            told.title = tr("Backed up, but files can be missing").into();
        }
        told.trouble(
            tf!(
                "The disk {disk} is damaged. What can no longer be found there is not in this backup either, but older ones may have it: \
                 none of them was deleted.",
                disk = disk
            ),
            None,
        );
    }
    if !done.torn.is_empty() {
        told.trouble(
            tf!(
                "{files} changed while being read, and may be of no use in this backup.",
                files = files(done.torn.len() as u64)
            ),
            done.torn.iter().cloned(),
        );
    }
    if let Some(untidy) = &done.untidy {
        told.trouble(tf!("What is not needed any more could not be deleted: {why}", why = shown(untidy)), None);
    }
    told
}

/// What has come of putting something back. `end` is why it did not come to its end.
pub fn restored(restored: &Restored, end: &Result<(), BackupError>, settings: Option<&Result<Settings, Trouble>>) -> Told {
    let mut told = Told::new(tr("Restored"));
    let Restored { files: count, same, skipped, damaged, failed, torn, without_times, .. } = restored;
    let has_files = *count + *same + *skipped > 0 || settings.is_none();
    if has_files {
        told.lines.push(tf!("Restored: {files}.", files = files(*count)));
    }
    if *same > 0 {
        told.lines.push(tf!("As they were in the backup already: {files}.", files = files(*same)));
    }
    if *skipped > 0 {
        told.lines.push(tf!("Left as they are: {files}.", files = files(*skipped)));
    }
    match settings {
        Some(Ok(settings)) => {
            told.lines.push(tf!("Settings put back: {count}.", count = settings.written));
            if settings.refused > 0 {
                told.trouble(tf!("Settings that were not put back: {count}.", count = settings.refused), None);
            }
        }
        Some(Err(why)) => told.trouble(tf!("The settings cannot be put back: {why}.", why = shown(why)), None),
        None => {}
    }
    if *without_times && *count > 0 {
        told.lines.push(tr("What was put back counts as changed just now, not when the backup says.").into());
    }
    if !damaged.is_empty() {
        let named = damaged.iter().map(|(path, why)| with_reason(path, why));
        told.trouble(tf!("Damaged in the backup, and not restored: {files}.", files = files(damaged.len() as u64)), named);
    }
    if !failed.is_empty() {
        told.trouble(tf!("Not written: {files}.", files = files(failed.len() as u64)), failed.iter().map(explained));
    }
    if !torn.is_empty() {
        let line = tf!("Perhaps of no use, because they were being changed when the backup was made: {files}.", files = files(torn.len() as u64));
        told.trouble(line, torn.iter().cloned());
    }
    if let Err(why) = end {
        told.title = tr("Not everything was restored").into();
        told.lines.insert(0, error(why));
        told.is_trouble = true;
    } else if told.is_trouble {
        told.title = tr("Restored, but not everything").into();
    }
    told
}

pub fn checked(checked: &Checked) -> Told {
    if checked.snapshots.is_empty() {
        let mut told = Told::new(tr("There is no backup yet"));
        told.lines.push(tr("There is nothing that could be checked.").into());
        return told;
    }
    if checked.is_good() {
        let mut told = Told::new(tr("The backups are good"));
        told.lines.push(match checked.snapshots.len() {
            1 => tr("Every file of the one backup can be restored.").into(),
            count => tf!("Every file of all {count} backups can be restored.", count = count),
        });
        return told;
    }
    let mut told = Told::new(tr("Some of the backups are damaged"));
    told.lines.push(tr("Everything else can be restored. The next backup copies anew what is still there on the computer.").into());
    for snapshot in &checked.snapshots {
        let name = backup(&snapshot.name);
        if snapshot.is_later {
            told.trouble(tf!("{backup}: made by a later DuffOS, and not checked.", backup = name), None);
        } else if !snapshot.whole {
            told.trouble(tf!("{backup}: its list is damaged, and files are missing in it.", backup = name), None);
        }
        if !snapshot.damaged.is_empty() {
            let line = tf!("{backup}: {files} with damage.", backup = name, files = files(snapshot.damaged.len() as u64));
            told.trouble(line, snapshot.damaged.iter().map(|path| format!("{name}: {path}")));
        }
    }
    told
}

/// What a file of a backup is that is none of the volume.
pub fn title_of(path: &str) -> Option<&'static str> {
    match path {
        extras::SETTINGS => Some(tr("Settings")),
        extras::PROGRAMS => Some(tr("Installed programs")),
        _ => None,
    }
}
