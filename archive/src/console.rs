//! The work for whoever reads what the program writes: lines of text, and no
//! questions, for there is nobody to answer them.
//!
//! What is there already is never written over: a file that would be is left as
//! it is and named, and the program ends with another code than nothing. Only in
//! an archive the newer file takes the place of the older one, for that is what
//! adding to an archive in a line of commands means everywhere.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_archive::printable;
use duffos_archive::volume::{Answer, Contents, Failure, Progress, Taken, Watch};
use duffos_archive::words::{Job, USAGE, Wrong};
use duffos_explorer::words;
use duffos_sdk::files::Timestamp;
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::Dialog;
use duffos_sdk::gui::window::Window;
use duffos_sdk::lang::{said, shown, tf, tr};
use duffos_sdk::{io, println, time};
use files::Disk;

use crate::{NOT_ALL, NOT_UNDERSTOOD, work};

/// Says what went wrong, and gives the code to end with.
pub fn complain(why: &str) -> i32 {
    println!("archive: {why}");
    NOT_ALL
}

/// Says what is wrong with the words and what is right, wherever there is
/// somebody to see it.
pub fn explain(window: Option<Rc<Window>>, wrong: &Wrong) -> i32 {
    let text = alloc::format!("{}\n{}", shown(wrong), tr(USAGE));
    match window {
        Some(window) => {
            let mut nothing = |canvas: &mut Canvas<'_>| {
                let bounds = canvas.bounds();
                Painter::new(canvas).fill(bounds, theme::SURFACE);
            };
            Dialog::message(tr("Archive"), &alloc::format!("{}", shown(wrong))).warning().run(&window, &mut nothing);
        }
        None => println!("archive: {text}"),
    }
    NOT_UNDERSTOOD
}

/// Does what there is to do while nobody can be asked.
struct Alone {
    /// Something is added to an archive.
    packs: bool,
    /// The files that were left as they are.
    left: Vec<String>,
    /// Nobody reads any more.
    closed: bool,
}

impl Watch for Alone {
    fn go_on(&mut self, _: Progress<'_>) -> bool {
        !self.closed
    }

    fn taken(&mut self, taken: Taken<'_>) -> Answer {
        if self.packs {
            return Answer::Replace;
        }
        self.left.push(String::from(taken.path));
        let line = tf!("{path} is there already and was left as it is.", path = taken.path);
        self.closed = io::write(alloc::format!("{line}\n").as_bytes()).is_err();
        Answer::Skip
    }
}

/// Unpacks or packs. Returns the code to end with.
pub fn run(job: &Job) -> i32 {
    let mut alone = Alone { packs: matches!(job, Job::Pack { .. }), left: Vec::new(), closed: false };
    let outcome = work::run(job, &mut alone);
    if let Some(trouble) = outcome.trouble() {
        println!("{}", shown(&trouble));
        for line in outcome.done.told(usize::MAX) {
            println!("  {line}");
        }
    }
    if outcome.end.is_ok() {
        println!("{}", shown(&outcome.told()));
    }
    if outcome.trouble().is_none() && alone.left.is_empty() { 0 } else { NOT_ALL }
}

/// A date as it stands in a list: the same in every language, and as wide.
fn date(time: Option<Timestamp>) -> String {
    time.map_or_else(
        || alloc::format!("{:16}", ""),
        |time| alloc::format!("{:04}-{:02}-{:02} {:02}:{:02}", time.year, time.month, time.day, time.hour, time.minute),
    )
}

/// Lists what is in an archive. Returns the code to end with.
pub fn list(archive: &str) -> i32 {
    let archive = work::found(archive);
    let mut alone = Alone { packs: false, left: Vec::new(), closed: false };
    let contents = match Contents::read(&mut Disk, &archive, time::zone(), &mut alone) {
        Ok(contents) => contents,
        Err(why) => return complain(&cannot_be_opened(&archive, &why)),
    };
    let mut files = 0;
    for entry in &contents.entries {
        let name = printable(&entry.name);
        if entry.is_dir {
            println!("{:>10}  {}  {name}", "<DIR>", date(entry.modified));
        } else {
            files += 1;
            println!("{:>10}  {}  {name}", entry.size, date(entry.modified));
        }
    }
    let size = contents.entries.iter().fold(0u64, |sum, entry| sum.saturating_add(entry.size));
    let folders = contents.entries.len() - files;
    println!(
        "{}",
        tf!(
            "Files: {files}, folders: {folders}, {size}; the archive has {packed}.",
            files = files,
            folders = folders,
            size = words::size(size),
            packed = words::size(contents.size)
        )
    );
    if contents.left_out > 0 {
        println!("{}", tf!("Links and devices that are not listed: {count}.", count = contents.left_out));
    }
    if contents.refused() > 0 {
        println!("{}", tf!("Names that cannot be used, and are not extracted: {count}.", count = contents.refused()));
    }
    0
}

/// Why an archive is not shown.
pub fn cannot_be_opened(archive: &str, why: &Failure) -> String {
    alloc::format!("{}", shown(&said!("{path} cannot be opened: {why}.", path = duffos_sdk::lang::Plain(archive), why = why)))
}
