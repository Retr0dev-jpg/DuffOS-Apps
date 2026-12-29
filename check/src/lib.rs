//! Looking for damage on a volume, and putting it right: what is asked, what is said, and who
//! has to allow it.
//!
//! The system does it, one volume at a time, and the volume cannot be used meanwhile. A
//! program asks for it ([`begin`]), follows how far it is ([`progress_of`]), and tells what
//! was found ([`findings`]).
//!
//! The File Explorer and Disks are made of it.

#![no_std]

extern crate alloc;

use alloc::string::String;

use duffos_sdk::disk::NotTaken;
use duffos_sdk::files::{self, FsError, path};
use duffos_sdk::gui::widgets::{self, Dialog};
use duffos_sdk::lang::{Plain, said, tf, tr, tr_name};
use duffos_sdk::volumes::{self, Content, Volume};
use duffos_sdk::{Error, rights};

/// Whether the system can look for damage on this volume now.
pub fn is_possible(volume: &Volume) -> bool {
    !volume.is_root
        && volume.progress.is_none()
        && matches!(volume.content, Content::Fat32 | Content::Duff)
        && (volume.path.is_some() || volume.can_be_opened())
}

/// What is asked before a check. The first button begins it.
pub fn question(volume: &Volume) -> Dialog {
    Dialog::confirm(
        &tf!("Check {disk} for errors?", disk = volume.title()),
        tr("It can take some minutes. Until it is done, nothing on this disk can be opened."),
        &[tr("Check"), tr("Cancel")],
    )
}

/// Why a volume does not do what it was asked for.
pub struct Refused {
    pub error: FsError,
    /// The program that has a file on it open, if it is that.
    pub by: Option<String>,
}

impl Refused {
    /// To be made right after the call that has failed, by the same thread.
    pub fn of(error: Error) -> Self {
        Self { by: NotTaken::of(error).by, error: files::error(error) }
    }

    /// The reason for a window, with `in_use` for what is in use without a program that could be
    /// named.
    fn explain(&self, in_use: &str) -> String {
        match (&self.by, self.error) {
            (Some(program), _) => {
                tf!("{program} has a file on it open. Close that program and try again.", program = tr_name(program))
            }
            (None, FsError::InUse) => in_use.into(),
            (None, error) => widgets::explain(error).into(),
        }
    }
}

/// Why a check or a repair was not begun.
pub enum NotBegun {
    /// An administrator was asked, and has said no.
    NotAllowed,
    Refused(Refused),
}

/// Has an open volume looked at, or repaired. A repair may cost files, of everybody: on a
/// computer with users an administrator is asked for it.
pub fn begin(volume: &Volume, repairs: bool) -> Result<(), NotBegun> {
    let begun = if repairs {
        let reason = said!("Repair the disk {disk}", disk = Plain(volume.title()));
        rights::with_administrator(&reason, || volumes::repair(volume.id))
    } else {
        volumes::check(volume.id)
    };
    begun.map_err(|error| match error {
        Error::Cancelled => NotBegun::NotAllowed,
        error => NotBegun::Refused(Refused::of(error)),
    })
}

/// Says that it was not begun, and why.
pub fn not_begun(volume: &Volume, why: &Refused) -> Dialog {
    let why = why.explain(tr("The system checks one disk at a time. Try again when it is done with the other one."));
    Dialog::message(&tf!("{disk} was not checked", disk = volume.title()), &why).warning()
}

/// The panel for as long as it goes on ([`Dialog::run_while`]). `words` says who tells what
/// was found when somebody does something else meanwhile.
pub fn waiting(volume: &Volume, repairs: bool, words: &str) -> Dialog {
    let title = if repairs {
        tf!("Repairing {disk}", disk = volume.title())
    } else {
        tf!("Checking {disk}", disk = volume.title())
    };
    Dialog::confirm(&title, words, &[tr("Hide")])
}

/// The folder at the top of a volume, whether it is open or not.
pub fn path_of(volume: &Volume) -> String {
    match &volume.path {
        Some(folder) => folder.clone(),
        None => path::join(&path::join(path::ROOT, path::VOLUMES), &volume.name),
    }
}

/// How far the check of a volume is, if there is one. Asks no disk.
pub fn progress_of(volume: &Volume) -> Option<u32> {
    volumes::of(&path_of(volume)).ok()?.progress
}

/// What a check has found.
pub struct Findings {
    pub dialog: Dialog,
    /// The first button of the dialog offers a repair.
    pub offers_repair: bool,
}

/// What came of the check that is over. `None` if the volume is gone, or if somebody has
/// closed it by now.
pub fn findings(volume: &Volume) -> Option<Findings> {
    let (now, found) = (volumes::of(&path_of(volume)).ok()?, volumes::report(volume.id).ok()?);
    let (title, found) = (tf!("Check of {disk}", disk = volume.title()), found.trim_end());
    let offers_repair = now.is_damaged && !now.is_write_protected;
    let dialog = if offers_repair {
        Dialog::confirm(&title, found, &[tr("Repair..."), tr("Close")])
    } else {
        Dialog::message(&title, found)
    };
    Some(Findings { dialog: if now.is_damaged { dialog.warning() } else { dialog }, offers_repair })
}

/// What is asked before a repair. The first button begins it.
pub fn repair_question(volume: &Volume) -> Dialog {
    let question = Dialog::confirm(
        &tf!("Repair {disk}?", disk = volume.title()),
        tr("What the check says is lost cannot be brought back afterwards. Copy the files that can still be read to another disk first."),
        &[tr("Repair"), tr("Cancel")],
    );
    question.warning()
}

/// Says that a disk cannot be taken out yet, and why.
pub fn not_ejected(volume: &Volume, why: &Refused) -> Dialog {
    let why = why.explain(tr("A program is at work with something on it. Close that program and try again."));
    Dialog::message(&tf!("{disk} cannot be taken out yet", disk = volume.title()), &why).warning()
}
