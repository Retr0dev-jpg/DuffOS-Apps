//! What opening a file or a folder does.
//!
//! A folder is shown. A program is started. Any other file is handed to
//! the program that opens files of its kind. A shortcut is opened as what
//! it leads to. Before any of that, what a file is called is held against
//! what it holds: where the two do not agree, nobody can tell what opening
//! it would do, and it is not opened.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_desk::shortcut::{self, Points};
use duffos_sdk::files::{self as fs, FsError, Metadata, path};
use duffos_sdk::gui::widgets;
use duffos_sdk::lang::{self, t, tf, tr};
use duffos_sdk::process::{self, Command};
use duffos_sdk::programs::{self, Content, PROMPT, types};

use crate::act::{missing_disk, said_path};
use crate::kinds::{Kinds, SAMPLE_BYTES, Shown, Unreadable, holds, read_shortcut};

/// How many shortcuts in a row are followed: a shortcut may lead to a
/// shortcut, but not for ever.
const MAX_STEPS: usize = 4;

/// What opening something does.
pub enum Opening {
    /// A folder is to be shown: its path.
    Folder(String),
    /// A program is to be started for itself: the path of its file.
    Program(String),
    /// A file is to be handed to a program.
    File {
        /// The path of the file.
        path: String,
        /// Its kind.
        shown: Rc<Shown>,
        /// The file of the program the system has for files of the kind,
        /// if it has one.
        program: Option<String>,
    },
}

/// Why something is not opened, in words for the user and in the language in
/// use.
pub struct Refusal {
    /// The heading of the message.
    pub title: String,
    pub text: String,
    /// What a test is told about it: English in every language.
    pub told: String,
    /// The folder may not hold what the program shows of it any more.
    pub stale: bool,
    /// It is a shortcut, and what it leads to is not there: the shortcut
    /// can only be kept for the day the thing is back, or deleted.
    pub nowhere: bool,
}

/// The headings that more than one refusal has.
const NOT_OPENED: &str = t!("The file could not be opened");
const NOWHERE: &str = t!("This shortcut leads nowhere");

impl Refusal {
    /// `title` is English, and marked for the translators where it stands.
    fn new(title: &'static str, text: String, told: String) -> Self {
        Self {
            title: String::from(tr(title)),
            text,
            told,
            stale: false,
            nowhere: false,
        }
    }

    /// The same, for a shortcut whose program or target is not there.
    fn nowhere(text: String, told: String) -> Self {
        let mut refusal = Self::new(NOWHERE, text, told);
        refusal.nowhere = true;
        refusal
    }
}

/// Works out what opening the entry at `target` does. Nothing is started
/// here.
pub fn opening_of(kinds: &mut Kinds, target: &str, entry: &Metadata) -> Result<Opening, Refusal> {
    open_step(kinds, target, &entry.name, entry.is_dir, 0)
}

/// The folder that takes what is let go over the entry at `target`: the
/// entry itself if it is a folder, and the folder a shortcut leads to.
/// `None` for everything else. Only a shortcut is read for this.
pub fn folder_of(kinds: &mut Kinds, target: &str, entry: &Metadata) -> Option<String> {
    if entry.is_dir {
        return Some(String::from(target));
    }
    if !shortcut::is_named_one(&entry.name) {
        return None;
    }
    match opening_of(kinds, target, entry) {
        Ok(Opening::Folder(folder)) => Some(folder),
        _ => None,
    }
}

/// The program that is handed the files let go over the entry at
/// `target`: the entry itself if it is a program, and the program a
/// shortcut leads to. `None` for everything else.
pub fn program_of(kinds: &mut Kinds, target: &str, entry: &Metadata) -> Option<String> {
    if entry.is_dir {
        return None;
    }
    match opening_of(kinds, target, entry) {
        Ok(Opening::Program(program)) => Some(program),
        _ => None,
    }
}

fn open_step(kinds: &mut Kinds, target: &str, name: &str, is_dir: bool, steps: usize) -> Result<Opening, Refusal> {
    if is_dir {
        return Ok(Opening::Folder(String::from(target)));
    }
    let mut sample = alloc::vec![0u8; SAMPLE_BYTES];
    let count = match fs::read_at(target, 0, &mut sample) {
        Ok(count) => count,
        Err(error) => {
            let mut refusal = Refusal::new(
                NOT_OPENED,
                tf!("{name} could not be read. {why}", name = name, why = widgets::explain(error)),
                format!("could not read {target}"),
            );
            refusal.stale = true;
            return Err(refusal);
        }
    };
    // What a file is, its name says and what it holds says.
    let shown = kinds.of(name);
    let kind = &shown.kind;
    let holds = holds(target, &sample[..count]);
    let (called, found) = (lang::shown(&kind.name), tr(holds.words()));
    let disagree = match (kind.content, holds) {
        (Content::Program, Content::Program) => None,
        (Content::Program, _) => Some(tf!(
            "{name} is called a program: its name ends with .{ending}. What it holds is {found}, not a program. It was not started.",
            name = name,
            ending = types::PROGRAM,
            found = found
        )),
        (_, Content::Program) => Some(tf!(
            "{name} holds a program, but its name calls it something else ({kind}): the name of a program ends with .{ending}. It was not opened.",
            name = name,
            kind = called,
            ending = types::PROGRAM
        )),
        (Content::Package, Content::Package) => None,
        (Content::Package, _) => Some(tf!(
            "{name} is called a package: its name ends with .{ending}. What it holds is {found}, not a package. It was not opened.",
            name = name,
            ending = types::PACKAGE,
            found = found
        )),
        (_, Content::Package) => Some(tf!(
            "{name} holds a package, but its name calls it something else ({kind}): the name of a package ends with .{ending}. It was not opened.",
            name = name,
            kind = called,
            ending = types::PACKAGE
        )),
        (Content::Shortcut, Content::Shortcut) => None,
        (Content::Shortcut, _) => Some(tf!(
            "{name} is called a shortcut: its name ends with .{ending}. What it holds is {found}, not a shortcut. It was not opened.",
            name = name,
            ending = types::SHORTCUT,
            found = found
        )),
        // A shortcut is a text, and is opened as one where its name calls
        // it a text.
        (Content::Text, Content::Text | Content::Shortcut) => None,
        (Content::Text, _) => Some(tf!(
            "{name} is called text ({kind}), but what it holds is {found}, not text. It was not opened.",
            name = name,
            kind = called,
            found = found
        )),
        _ => None,
    };
    if let Some(text) = disagree {
        return Err(Refusal::new(
            t!("This file is not what its name says"),
            text,
            format!("refused {target}: its name says {}, it holds {}", kind.name, holds.words()),
        ));
    }
    match kind.content {
        Content::Program => Ok(Opening::Program(String::from(target))),
        Content::Shortcut => follow(kinds, target, name, steps),
        _ => Ok(Opening::File {
            path: String::from(target),
            program: kind.program.as_deref().and_then(programs::file_of),
            shown,
        }),
    }
}

/// What opening the shortcut at `target` does: what opening the thing it
/// leads to does.
fn follow(kinds: &mut Kinds, target: &str, name: &str, steps: usize) -> Result<Opening, Refusal> {
    let shortcut = match read_shortcut(target) {
        Ok(shortcut) => shortcut,
        Err(Unreadable::Disk(error)) => {
            return Err(Refusal::new(
                NOT_OPENED,
                tf!("{name} could not be read. {why}", name = name, why = widgets::explain(error)),
                format!("could not read {target}"),
            ));
        }
        Err(Unreadable::Text(trouble)) => {
            return Err(Refusal::new(
                t!("This shortcut cannot be used"),
                tf!(
                    "{name} is a shortcut that does not say where it leads: {why}. Nothing was opened.",
                    name = name,
                    why = lang::shown(&trouble)
                ),
                format!("refused the shortcut {target}: {trouble}"),
            ));
        }
    };
    match shortcut.points {
        Points::Program(id) => match programs::file_of(&id) {
            Some(file) => Ok(Opening::Program(file)),
            None => Err(Refusal::nowhere(
                tf!(
                    "{name} stands for the program \"{id}\", and this system has no program of that name.",
                    name = name,
                    id = id
                ),
                format!("the shortcut {target} leads to the program {id}, which is not there"),
            )),
        },
        Points::Target(to) => {
            let found = match fs::metadata(&to) {
                Ok(found) => found,
                // The thing may well be there still: the shortcut is not to be
                // deleted for that.
                Err(_) if let Some(disk) = missing_disk(&to) => {
                    return Err(Refusal::new(
                        NOT_OPENED,
                        tf!(
                            "{name} leads to something on the disk {disk}, and that disk is not open. Put it into the computer if it is not there, or open it under Computer in the File Explorer.",
                            name = name,
                            disk = disk
                        ),
                        format!("the shortcut {target} leads to {to}, on a disk that is not open"),
                    ));
                }
                Err(FsError::NotFound) => {
                    return Err(Refusal::nowhere(
                        tf!("{name} leads to {path}, and that is not there any more.", name = name, path = said_path(&to)),
                        format!("the shortcut {target} leads to {to}, which is not there"),
                    ));
                }
                Err(error) => {
                    return Err(Refusal::new(
                        NOT_OPENED,
                        tf!(
                            "{name} leads to {path}, which could not be read. {why}",
                            name = name,
                            path = said_path(&to),
                            why = widgets::explain(error)
                        ),
                        format!("could not read {to}"),
                    ));
                }
            };
            if found.is_dir {
                return Ok(Opening::Folder(to));
            }
            if steps + 1 >= MAX_STEPS {
                return Err(Refusal::new(
                    NOWHERE,
                    tf!("{name} leads to a shortcut that leads to a shortcut, and so on. Nothing was opened.", name = name),
                    format!("the shortcut {target} leads to too many shortcuts in a row"),
                ));
            }
            let to_name = String::from(path::file_name(&to).unwrap_or(&to));
            open_step(kinds, &to, &to_name, false, steps + 1)
        }
    }
}

/// Starts a program: for itself, or with a `file` to open. The program is
/// let go of at once. One that belongs into the Command Prompt is run by a new prompt, in the folder of the
/// file. Returns what the program calls itself; if it could not
/// be started, what it calls itself and why not, in the words of the system.
pub fn launch(program: &str, file: Option<&str>) -> Result<String, (String, String)> {
    let about = programs::about(program);
    let prompt = about.as_ref().is_ok_and(|about| about.is_for_the_prompt).then(|| programs::file_of(PROMPT)).flatten();
    let title = about.map_or_else(|_| String::from(path::file_name(program).unwrap_or(program)), |about| about.name);
    let started = match &prompt {
        Some(prompt) => {
            let words: Vec<&str> = [program].into_iter().chain(file).collect();
            Command::new(prompt).args(&words).folder(file.map_or(path::ROOT, path::parent)).start_detached()
        }
        None => process::spawn_detached(program, file.as_slice()),
    };
    match started {
        Ok(_) => Ok(title),
        Err(error) => Err((title, process::describe(error))),
    }
}
