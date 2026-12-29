//! What is done with the files and folders that are chosen.
//!
//! The File Explorer chooses in a list and the Desktop among icons, but
//! what Cut, Copy, Paste, Delete and Properties then do is the same, and
//! so are the questions before and the words after: the words are those
//! of `duffos_explorer::several`, the work is here. The program that asks
//! shows the question where it can (the File Explorer over its window, the
//! Desktop through Message) and says the result where it has room.
//!
//! Deleting puts a thing into the Recycle Bin (`duffos_desk::bin`), from
//! where it can be brought back; what the bin does not take, and what is
//! deleted with Shift held, is deleted for good after a question. The bin is on
//! the volume of the system, and takes nothing from any other.
//!
//! What is said is in the language in use. The name of a folder is not
//! translated: it is what the folder is called on the disk.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_desk::bin::{self, Thing, Trouble};
use duffos_desk::shortcut::{self, Points, Shortcut};
use duffos_desk::standard;
use duffos_explorer::drop::{self, Dropping, Wish};
use duffos_explorer::ops::{self, Halt, LeftOut, Measure, Unpasted};
use duffos_explorer::several::{self, Words};
use duffos_explorer::{Files, Place, names, words};
use duffos_sdk::clipboard;
use duffos_sdk::drag::Effect;
use duffos_sdk::files::{FsError, Metadata, path};
use duffos_sdk::gui::widgets;
use duffos_sdk::lang::{Plain, Said, said, shown, tf, tr, tr_name};
use duffos_sdk::programs::{self, Content};
use duffos_sdk::{Error, volumes};

use crate::owners::Rights;
use crate::{Kinds, Refusal, kinds, stopped};

/// More things than this are not opened at once: every one of them may be
/// a program that starts.
pub const MAX_OPENED: usize = 8;

/// The folders on the way to a folder, from the top: the names the user
/// reads, not the path.
pub use duffos_sdk::gui::widgets::way_to;

/// The disk that a path leads to, if nobody can tell what is there: it is not
/// in the computer, or it is closed.
pub fn missing_disk(path: &str) -> Option<&str> {
    path::volume_of(path).filter(|_| volumes::of(path).is_err())
}

/// What to say of the disk that a path leads to, if that is not open any more.
pub fn what_became_of_disk(target: &str) -> Option<Said> {
    let disk = Plain(path::volume_of(target)?);
    match volumes::of(target) {
        Ok(_) => None,
        Err(Error::DiskRemoved) => Some(said!("The disk {disk} was taken out.", disk = disk)),
        Err(_) => Some(said!("The disk {disk} was closed.", disk = disk)),
    }
}

/// A path as a window says it. On another disk it is the way there, for the
/// folder that the volumes are in is one that people do not see.
pub fn said_path(target: &str) -> String {
    if path::volume_of(target).is_some() { way_to(target).join(" > ") } else { String::from(target) }
}

/// The names of entries, for the words about them.
pub fn names_of(entries: &[Metadata]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

/// The full paths of entries of a folder.
pub fn paths_of(folder: &str, entries: &[Metadata]) -> Vec<String> {
    entries.iter().map(|entry| path::join(folder, &entry.name)).collect()
}

/// What the things hold together: the files among them counted as files,
/// and what is in the folders among them. Of what cannot be measured it says that
/// there may be more.
pub fn measure(files: &mut dyn Files, folder: &str, entries: &[Metadata]) -> Measure {
    let mut all = Measure::default();
    for entry in entries {
        match ops::measure(files, &path::join(folder, &entry.name)) {
            Ok(one) => all.add(one),
            Err(why) => all.missing = all.missing.or(Some(why)),
        }
    }
    all
}

// --- Deleting ------------------------------------------------------------------

/// The question before the things are deleted for good. On a disk that the
/// Recycle Bin takes nothing from, it says so.
pub fn delete_question(files: &mut dyn Files, folder: &str, entries: &[Metadata]) -> Words {
    let things: Vec<(&str, bool)> = entries.iter().map(|entry| (entry.name.as_str(), entry.is_dir)).collect();
    let mut words = several::delete_question(&things, measure(files, folder, entries));
    if let Some(disk) = path::volume_of(folder) {
        words.text.push(' ');
        words.text.push_str(&several::no_bin_on(disk));
    }
    words
}

/// The same for things that were let go over the Recycle Bin, and are known
/// by their paths. `None` if the bin takes them, or if they lie where the
/// system keeps its own: those nobody deletes in passing.
pub fn delete_question_at_bin(files: &mut dyn Files, targets: &[String]) -> Option<Words> {
    let folder = path::parent(targets.first()?);
    path::volume_of(folder)?;
    let entries: Vec<Metadata> = targets.iter().filter_map(|target| files.metadata(target).ok()).collect();
    (!entries.is_empty()).then(|| delete_question(files, folder, &entries))
}

/// How deleting went.
pub struct Deleted {
    /// The paths of what is gone.
    pub gone: Vec<String>,
    /// The name of the thing that stopped it, and why; `None` if all of
    /// it is gone. The things behind that one were left alone.
    pub halt: Option<(String, Halt)>,
    /// That thing is a folder, and something of it may be gone.
    begun: bool,
}

impl Deleted {
    /// Deletes one more thing, called `name`, unless the user has stopped it
    /// before. Returns whether it is gone.
    fn goes_on(
        &mut self,
        name: &str,
        go_on: &mut dyn FnMut() -> bool,
        delete: impl FnOnce(&mut dyn FnMut() -> bool) -> Result<(), Halt>,
    ) -> bool {
        self.begun = go_on();
        let halt = if self.begun { delete(go_on).err() } else { Some(Halt::Stopped) };
        self.halt = halt.map(|halt| (String::from(name), halt));
        self.halt.is_none()
    }

    /// What the status line says about it; `None` if nothing is gone.
    pub fn said(&self) -> Option<Said> {
        (!self.gone.is_empty()).then(|| several::deleted(&names_in(&self.gone)))
    }

    /// What there is to say if the user has stopped it: `count` is how many
    /// things were to go.
    pub fn stopped(&self, count: usize) -> Option<Words> {
        match &self.halt {
            Some((name, Halt::Stopped)) => Some(stopped::deleting(self.begun.then_some(name), self.gone.len(), count)),
            _ => None,
        }
    }

    /// What has to be told when not everything is gone. Nothing, if the
    /// user stopped it.
    pub fn failure(&self) -> Option<Words> {
        match &self.halt {
            Some((name, Halt::Error(error))) => Some(several::not_deleted(name, widgets::explain(*error))),
            _ => None,
        }
    }
}

/// Deletes the things at these paths for good, one after the other, with
/// everything the folders among them hold.
pub fn delete(files: &mut dyn Files, targets: &[String], go_on: &mut dyn FnMut() -> bool) -> Deleted {
    let mut deleted = Deleted {
        gone: Vec::new(),
        halt: None,
        begun: false,
    };
    for target in targets {
        let name = path::file_name(target).unwrap_or(target);
        if !deleted.goes_on(name, go_on, |go_on| ops::remove(files, target, go_on)) {
            break;
        }
        deleted.gone.push(target.clone());
    }
    deleted
}

// --- Copying and moving ----------------------------------------------------------

/// Remembers the things for pasting: as copies, or to be moved. Returns
/// what the status line says.
pub fn copy(folder: &str, entries: &[Metadata], cut: bool) -> Said {
    clipboard::set_files(paths_of(folder, entries), cut);
    several::copied(&names_of(entries), cut)
}

/// What became of a paste.
pub enum Pasted {
    /// There was nothing to paste.
    Nothing,
    /// The names the things have where they were pasted, and whether they
    /// were moved there. If not all of what was copied could be read, what to
    /// tell of that.
    Done { names: Vec<String>, cut: bool, unread: Option<Words> },
    /// The user stopped it: what to say about that. Of a copy that has left
    /// nothing it is no news: that is what he has asked for.
    Stopped { words: Words, is_news: bool },
    /// It could not be done: what to tell.
    Failed(Words),
}

/// Copies or moves the things at these paths into the folder `into`, one
/// after the other. The first one that cannot be done ends it: what came
/// before it is done, and the words say so.
///
/// `place` is what the folder is called in a sentence: "in this folder", "on
/// the desktop". It is English here and in the functions below, and marked for
/// the translators.
fn put(
    files: &mut dyn Files,
    sources: &[String],
    cut: bool,
    into: &str,
    place: &'static str,
    go_on: &mut dyn FnMut() -> bool,
) -> Pasted {
    if sources.is_empty() {
        return Pasted::Nothing;
    }
    let mut left_out = LeftOut::default();
    let pasted = ops::paste(files, sources, cut, into, &mut left_out, go_on);
    let why = left_out.first().first().map(|thing| widgets::explain(thing.why));
    match pasted {
        Ok(names) => match why.map(|why| several::not_all_copied(&left_out, !names.is_empty(), why)) {
            Some(words) if names.is_empty() => Pasted::Failed(words),
            unread => Pasted::Done { names, cut, unread },
        },
        Err(Unpasted { source, halt: Halt::Stopped, .. }) => {
            let name = path::file_name(&source).unwrap_or(&source);
            let before = sources.iter().position(|other| *other == source).unwrap_or(0);
            let mut words = stopped::putting(name, before, sources.len(), cut);
            // What was there before it stays, and he would take that for whole.
            if let Some(why) = why.filter(|_| !cut && before > 0) {
                words.text.push(' ');
                words.text.push_str(&several::not_all_copied(&left_out, true, why).text);
            }
            Pasted::Stopped { words, is_news: cut || before > 0 }
        }
        // From another volume a thing is taken away where it was when all of it has arrived. If
        // that fails, it is in both places.
        Err(Unpasted { source, halt: Halt::Error(error), has_arrived }) => {
            let name = path::file_name(&source).unwrap_or(&source);
            let mut text = match error {
                other if has_arrived => tf!(
                    "All of {name} has arrived, but it could not be taken away where it was, or not all of it. {why}",
                    name = name,
                    why = widgets::explain(other)
                ),
                _ if cut && let Some(why) = why => several::stays(name, &left_out, why),
                FsError::AlreadyExists => tf!(
                    "There is already something called {name} {place}. Give one of the two another name first.",
                    name = name,
                    place = tr(place)
                ),
                FsError::NotFound => tf!("{name} is not where it was any more.", name = name),
                other if cut => tf!("{name} could not be moved here. {why}", name = name, why = widgets::explain(other)),
                other => tf!("{name} could not be copied here. {why}", name = name, why = widgets::explain(other)),
            };
            // The things in front of it in the row are where they were to go.
            let before = sources.iter().position(|other| *other == source).unwrap_or(0);
            let done = match (before, cut) {
                (0, _) => None,
                (1, true) => Some(String::from(tr("The one thing before it was moved."))),
                (1, false) => Some(String::from(tr("The one thing before it was copied."))),
                (more, true) => Some(tf!("The {count} things before it were moved.", count = more)),
                (more, false) => Some(tf!("The {count} things before it were copied.", count = more)),
            };
            // What of those could not be read is told as well, or he would take them for whole.
            let unread = why.filter(|_| !cut).map(|why| several::not_all_copied(&left_out, true, why).text);
            for more in done.into_iter().chain(unread) {
                text.push(' ');
                text.push_str(&more);
            }
            let title = match (before, cut) {
                (0, true) if !has_arrived => tr("Nothing was moved"),
                (0, false) => tr("Nothing was copied"),
                (_, true) => tr("Not everything was moved"),
                (_, false) => tr("Not everything was copied"),
            };
            Pasted::Failed(Words::new(title, text))
        }
    }
}

/// Puts what was copied or cut into the folder `into`: `sources` are the
/// paths of it, and `was_cut` says which of the two it was, as the clipboard
/// had it when the user has asked for this. Until it is their turn he may have
/// copied something else. `place` is what the folder is called in a sentence:
/// "in this folder", "on the desktop". `moves` says that what was copied is to
/// be moved if it comes from another volume (Shift is held): within a volume
/// there is Cut for that.
pub fn paste(
    files: &mut dyn Files,
    sources: Vec<String>,
    was_cut: bool,
    into: &str,
    place: &'static str,
    moves: bool,
    go_on: &mut dyn FnMut() -> bool,
) -> Pasted {
    let cut = pastes_by_moving(&sources, was_cut, into, moves);
    let pasted = put(files, &sources, cut, into, place, go_on);
    // What was cut has arrived, and is not pasted a second time. If it was not all of it,
    // the rest can still be.
    if cut && clipboard::files().is_some_and(|(now, _)| now == sources) {
        if matches!(pasted, Pasted::Done { .. }) {
            clipboard::take();
        } else {
            let (count, mut rest) = (sources.len(), sources);
            rest.retain(|source| ops::exists(files, source));
            if !rest.is_empty() && rest.len() < count {
                clipboard::set_files(rest, was_cut);
            }
        }
    }
    pasted
}

/// Moves the things at these paths into the folder `into`: what dropping
/// them on a folder does. The clipboard has no part in it.
pub fn move_into(
    files: &mut dyn Files,
    sources: &[String],
    into: &str,
    place: &'static str,
    go_on: &mut dyn FnMut() -> bool,
) -> Pasted {
    put(files, sources, true, into, place, go_on)
}

// --- Things that are dragged -----------------------------------------------------

/// What letting go of the things at `sources` over the folder `into`
/// would do, with the keys that say `wish`: nothing, a move or a copy
/// (`duffos_explorer::drop` has the rule). The Recycle Bin takes things as
/// Delete does, whatever key is held: for it the answer is a move or nothing,
/// and the one who asked puts them there with [`bin`].
pub fn would_drop(sources: &[String], into: &str, wish: Wish) -> Dropping {
    drop::into_folder(sources, into, if into.eq_ignore_ascii_case(bin::FOLDER) { Wish::Move } else { wish })
}

/// What a window answers the system about things that are dragged over a
/// folder of its: the effect that goes with [`would_drop`].
pub fn effect_of(dropping: Dropping) -> Effect {
    match dropping {
        Dropping::Nothing => Effect::Nothing,
        Dropping::Move => Effect::Move,
        Dropping::Copy => Effect::Copy,
    }
}

/// Things that were dragged are let go over the folder `into`: they are
/// moved there, or copied, or left where they are, as [`would_drop`] has said.
/// `place` is what the folder is called in a sentence, as for [`paste`].
/// The clipboard has no part in it. Not for the Recycle Bin: see [`bin`].
pub fn drop_into(
    files: &mut dyn Files,
    sources: &[String],
    dropping: Dropping,
    into: &str,
    place: &'static str,
    go_on: &mut dyn FnMut() -> bool,
) -> Pasted {
    match dropping {
        Dropping::Nothing => Pasted::Nothing,
        Dropping::Move => put(files, sources, true, into, place, go_on),
        Dropping::Copy => put(files, sources, false, into, place, go_on),
    }
}

/// Whether a program can be handed the things at these paths to open:
/// files and no folder, and no more than [`MAX_OPENED`] of them.
pub fn can_open_all(files: &mut dyn Files, sources: &[String]) -> bool {
    !sources.is_empty()
        && sources.len() <= MAX_OPENED
        && sources.iter().all(|source| files.metadata(source).is_ok_and(|found| !found.is_dir))
}

/// The names of the things at these paths, for the words about them.
pub fn names_in(paths: &[String]) -> Vec<&str> {
    paths.iter().map(|path| path::file_name(path).unwrap_or(path)).collect()
}

/// Whether the clipboard holds something a paste would work with.
pub fn can_paste() -> bool {
    clipboard::has_files()
}

/// What the status line says while things come into a folder, moved or as copies.
pub fn pasting(moving: bool) -> &'static str {
    if moving { tr("Moving...") } else { tr("Copying...") }
}

/// Whether a paste into the folder `into` moves the things at `sources`: what was
/// `cut`, and with `moves` as for [`paste`] what comes from another volume.
pub fn pastes_by_moving(sources: &[String], cut: bool, into: &str, moves: bool) -> bool {
    cut || moves && !sources.iter().any(|source| path::on_one_volume(source, into))
}

// --- Shortcuts -------------------------------------------------------------------

/// The shortcut that leads to the thing at `target`, and what its icon is
/// to be called. The file of a program the system knows by an id gets a
/// shortcut that names the id, called as the program is: it goes on
/// working when a newer version is installed. A shortcut gets one that
/// leads where it leads. Everything else is named by its path.
pub fn shortcut_to(target: &str) -> (String, Shortcut) {
    let name = path::file_name(target).unwrap_or(target);
    if let Some(known) = programs::known().into_iter().find(|known| known.file.eq_ignore_ascii_case(target)) {
        // What the program calls itself, if a file can be called that.
        let called = programs::about(target).ok().map(|about| about.name);
        let label = called.filter(|label| names::check(label).is_ok()).unwrap_or_else(|| String::from(name));
        return (label, Shortcut::to_program(&known.id));
    }
    if shortcut::is_named_one(name)
        && let Ok(held) = kinds::read_shortcut(target)
    {
        return (String::from(shortcut::label(name)), held);
    }
    (String::from(name), Shortcut::to_target(target))
}

/// What the user reads as the name of a shortcut that is called `label`, as the
/// Desktop shows it below the icon: the name of a program or of a folder of the
/// system in the language in use, everything else as it is.
fn read_as(label: &str, shortcut: &Shortcut) -> String {
    let thing = match &shortcut.points {
        Points::Program(id) => programs::file_of(id).and_then(|file| programs::about(&file).ok()).map(|about| about.name),
        Points::Target(target) => standard::name_of_folder(target).map(String::from),
    };
    match thing {
        Some(thing) => shortcut::shown_label(label, &thing),
        None => String::from(label),
    }
}

/// A shortcut that was put on the desktop.
pub struct Made {
    /// The name of its file in the folder of the desktop.
    pub file: String,
    /// What the status line says about it.
    pub said: String,
}

/// Puts a shortcut to the thing at `target` on the desktop, under the
/// name of the thing, or under the next free one.
pub fn shortcut_on_desktop(files: &mut dyn Files, target: &str) -> Result<Made, Words> {
    let (label, shortcut) = shortcut_to(target);
    let to = read_as(&label, &shortcut);
    match shortcut::place(files, standard::FOLDER, &label, &shortcut) {
        Ok(file) => {
            let said = several::shortcut_made(&to, &read_as(shortcut::label(&file), &shortcut));
            Ok(Made { file, said })
        }
        Err(error) => Err(several::no_shortcut(&to, widgets::explain(error))),
    }
}

/// Puts shortcuts to what was copied or cut on the desktop, one for each
/// thing. The clipboard stays as it is: a shortcut moves nothing.
pub fn paste_shortcuts(files: &mut dyn Files) -> Pasted {
    let Some((sources, _)) = clipboard::files() else {
        return Pasted::Nothing;
    };
    let mut names = Vec::with_capacity(sources.len());
    for source in &sources {
        match shortcut_on_desktop(files, source) {
            Ok(made) => names.push(made.file),
            Err(words) => return Pasted::Failed(words),
        }
    }
    if names.is_empty() { Pasted::Nothing } else { Pasted::Done { names, cut: false, unread: None } }
}

// --- Properties ------------------------------------------------------------------

/// What there is to know about one file or folder: `target` is its path,
/// `found` what the folder says about it. Here and below: what each fact is
/// called, and the fact. The first are short in every language, for the room
/// is that of the facts.
pub fn properties_of_one(
    kinds: &mut Kinds,
    files: &mut dyn Files,
    target: &str,
    found: &Metadata,
) -> Vec<(&'static str, String)> {
    let mut facts: Vec<(&'static str, String)> = Vec::new();
    facts.push((tr("Name"), found.name.clone()));
    facts.push((tr("Kind"), shown(&kinds.name_of(found)).to_string()));
    if !found.is_dir {
        let of_its_kind = kinds.of(&found.name);
        let kind = &of_its_kind.kind;
        if kind.content == Content::Program {
            // What the program says about itself.
            if let Ok(about) = programs::about(target) {
                let mut program = String::from(tr_name(&about.name));
                if !about.version.is_empty() {
                    program.push(' ');
                    program.push_str(&about.version);
                }
                facts.push((tr("Program"), program));
            }
        } else if kind.content == Content::Shortcut {
            facts.push((tr("Leads to"), kinds::leads_to(target)));
        } else if let Some(file) = kind.program.as_deref().and_then(programs::file_of) {
            let title = programs::about(&file).map_or(file, |about| String::from(tr_name(&about.name)));
            facts.push((tr("Opens with"), title));
        }
    }
    facts.push((tr("Location"), way_to(path::parent(target)).join(" > ")));
    if found.is_dir {
        match ops::measure(files, target) {
            Ok(measure) => {
                facts.push((tr("Contains"), several::contents(measure)));
                facts.push((tr("Size"), several::both_sizes(measure.bytes)));
            }
            Err(error) => facts.push((tr("Contains"), String::from(widgets::explain(error)))),
        }
    } else {
        facts.push((tr("Size"), several::both_sizes(found.size)));
    }
    facts.push((tr("Modified"), words::long_date(found.modified)));
    facts.extend(Rights::of(files, target, found.is_dir).iter().flat_map(Rights::facts));
    facts
}

/// What there is to know about several things of one folder together:
/// how many they are, and what they hold.
pub fn properties_of_several(files: &mut dyn Files, folder: &str, entries: &[Metadata]) -> Vec<(&'static str, String)> {
    let folders = entries.iter().filter(|entry| entry.is_dir).count() as u32;
    let chosen = Measure { files: entries.len() as u32 - folders, folders, ..Measure::default() };
    let all = measure(files, folder, entries);
    let mut facts: Vec<(&'static str, String)> = Vec::new();
    facts.push((
        tr("Selected"),
        tf!("{count} things ({contents})", count = entries.len(), contents = several::contents_inside(chosen)),
    ));
    facts.push((tr("Location"), way_to(folder).join(" > ")));
    if folders > 0 {
        // The folders themselves, and what is in them.
        let held = Measure {
            folders: all.folders + folders,
            ..all
        };
        facts.push((tr("Contains"), several::contents(held)));
    }
    facts.push((tr("Size"), several::both_sizes(all.bytes)));
    facts
}

/// What there is to know about what is chosen: one thing, or several.
pub fn properties(
    kinds: &mut Kinds,
    files: &mut dyn Files,
    folder: &str,
    entries: &[Metadata],
) -> Vec<(&'static str, String)> {
    match entries {
        [one] => properties_of_one(kinds, files, &path::join(folder, &one.name), one),
        many => properties_of_several(files, folder, many),
    }
}

/// Whether working these properties out reads whole folders, which can
/// take a while.
pub fn properties_take_time(entries: &[Metadata]) -> bool {
    entries.iter().any(|entry| entry.is_dir)
}

// --- The Recycle Bin ---------------------------------------------------------------

/// Whether deleting the things at these paths puts them into the Recycle
/// Bin. If one of them lies where the bin takes nothing from, none goes:
/// they are deleted for good together, after the question.
pub fn go_to_bin(targets: &[String]) -> bool {
    !targets.is_empty() && targets.iter().all(|target| bin::takes(target))
}

/// The question about the shortcut at `target`, which was not opened
/// because what it leads to is not there: whether it is to be deleted
/// (the answers are [`several::NOWHERE_ANSWERS`]). `None` for any other
/// refusal, and where the bin would not take the shortcut: then what was
/// refused is told, and nothing is asked.
pub fn nowhere_question(refusal: &Refusal, target: &str) -> Option<Words> {
    (refusal.nowhere && bin::takes(target)).then(|| several::nowhere_question(&refusal.title, &refusal.text))
}

/// How putting things into the bin went.
pub struct Binned {
    /// The paths of what went.
    pub gone: Vec<String>,
    /// The paths of what did not go because the volume has no room for
    /// what the bin writes down: the thing that found it full, and the
    /// ones behind it.
    pub full: Vec<String>,
    /// The name of the thing that stopped it for another reason, and the
    /// reason. The things behind that one were left alone.
    pub halt: Option<(String, Trouble)>,
    /// The user has stopped it.
    pub was_stopped: bool,
}

impl Binned {
    /// What the status line says about it; `None` if nothing went.
    pub fn said(&self) -> Option<Said> {
        (!self.gone.is_empty()).then(|| several::binned(&names_in(&self.gone)))
    }

    /// What there is to say if the user has stopped it: `count` is how many
    /// things were to go.
    pub fn stopped(&self, count: usize) -> Option<Words> {
        self.was_stopped.then(|| stopped::binning(self.gone.len(), count))
    }

    /// The question whether what found the volume full is to be deleted
    /// for good; `None` if there was room.
    pub fn full_question(&self) -> Option<Words> {
        (!self.full.is_empty()).then(|| several::bin_full_question(&names_in(&self.full)))
    }

    /// What has to be told when something else went wrong.
    pub fn failure(&self) -> Option<Words> {
        let (name, trouble) = self.halt.as_ref()?;
        let why = match trouble {
            Trouble::Disk(error) => widgets::explain(*error),
            Trouble::Never | Trouble::Taken => tr("What lies there does not go to the Recycle Bin."),
        };
        Some(several::not_binned(name, why))
    }
}

/// Puts the things at these paths into the Recycle Bin, one after the
/// other.
pub fn bin(files: &mut dyn Files, targets: &[String]) -> Binned {
    bin_while(files, targets, &mut || true)
}

/// The same for what can take long. `go_on` is asked between two things whether
/// to continue.
pub fn bin_while(files: &mut dyn Files, targets: &[String], go_on: &mut dyn FnMut() -> bool) -> Binned {
    let now = duffos_sdk::files::clock();
    let mut binned = Binned {
        gone: Vec::new(),
        full: Vec::new(),
        halt: None,
        was_stopped: false,
    };
    for (index, target) in targets.iter().enumerate() {
        if !go_on() {
            binned.was_stopped = true;
            break;
        }
        match bin::put(files, target, now) {
            Ok(_) => binned.gone.push(target.clone()),
            Err(Trouble::Disk(error)) if error.is_full() => {
                binned.full = targets[index..].to_vec();
                break;
            }
            Err(trouble) => {
                let name = path::file_name(target).unwrap_or(target);
                binned.halt = Some((String::from(name), trouble));
                break;
            }
        }
    }
    binned
}

/// What became of bringing one thing back from the bin.
pub enum Back {
    /// It is back: the path it has now.
    Done(String),
    /// Something with its name is at its place: the question whether to
    /// keep both. On a yes, [`restore`] is asked again with `keep_both`.
    Taken(Words),
    /// It could not be done: what to tell.
    Failed(Words),
}

/// Brings one thing back from the bin to where it was.
pub fn restore(files: &mut dyn Files, thing: &Thing, keep_both: bool) -> Back {
    match bin::restore(files, thing, keep_both) {
        Ok(back) => Back::Done(back),
        Err(Trouble::Taken) => match bin::name_beside(files, thing) {
            Ok(other) => Back::Taken(several::restore_taken(&thing.name, &way_to(thing.home()).join(" > "), &other)),
            Err(error) => Back::Failed(several::not_restored(&thing.name, widgets::explain(error))),
        },
        Err(Trouble::Disk(error)) => Back::Failed(several::not_restored(&thing.name, widgets::explain(error))),
        Err(Trouble::Never) => Back::Failed(several::not_restored(&thing.name, tr("It is not in the Recycle Bin."))),
    }
}

/// The question before things in the bin are deleted for good.
pub fn remove_question(files: &mut dyn Files, things: &[Thing]) -> Words {
    let named: Vec<(&str, bool)> = things.iter().map(|thing| (thing.name.as_str(), thing.is_dir)).collect();
    several::delete_question(&named, measure_things(files, things))
}

/// What things in the bin hold together: the files among them counted as
/// files, and what is in the folders among them.
pub fn measure_things(files: &mut dyn Files, things: &[Thing]) -> Measure {
    let mut all = Measure::default();
    for thing in things {
        match ops::measure(files, &thing.path()) {
            Ok(one) => all.add(one),
            Err(why) => all.missing = all.missing.or(Some(why)),
        }
    }
    all
}

/// Deletes things in the bin for good, one after the other.
pub fn remove(files: &mut dyn Files, things: &[Thing], go_on: &mut dyn FnMut() -> bool) -> Deleted {
    let mut deleted = Deleted {
        gone: Vec::new(),
        halt: None,
        begun: false,
    };
    for thing in things {
        if !deleted.goes_on(&thing.name, go_on, |go_on| bin::remove(files, thing, go_on)) {
            break;
        }
        deleted.gone.push(thing.path());
    }
    deleted
}

/// The question before the bin is emptied; `None` if it holds nothing.
pub fn empty_question(files: &mut dyn Files) -> Option<Words> {
    let things = bin::list(files).ok()?;
    if things.is_empty() {
        return None;
    }
    let mut inside = measure_things(files, &things);
    // The folders among the things count as folders too.
    inside.folders += things.iter().filter(|thing| thing.is_dir).count() as u32;
    Some(several::empty_question(things.len(), inside))
}

/// What there is to know about the bin as a whole.
pub fn properties_of_bin(files: &mut dyn Files) -> Vec<(&'static str, String)> {
    let things = bin::list(files).unwrap_or_default();
    let mut inside = measure_things(files, &things);
    // The folders among the things count as folders too.
    inside.folders += things.iter().filter(|thing| thing.is_dir).count() as u32;
    let mut facts: Vec<(&'static str, String)> = Vec::new();
    facts.push((tr("Name"), String::from(tr(Place::Bin.label()))));
    facts.push((tr("Folder"), String::from(bin::FOLDER)));
    facts.push((
        tr("Holds"),
        match things.len() {
            0 => String::from(tr("Nothing")),
            1 => String::from(tr("1 thing that was deleted")),
            more => tf!("{count} things that were deleted", count = more),
        },
    ));
    if !things.is_empty() {
        facts.push((tr("Contains"), several::contents(inside)));
        facts.push((tr("Size"), several::both_sizes(inside.bytes)));
    }
    facts
}

/// What there is to know about several things in the bin together.
pub fn properties_of_things(files: &mut dyn Files, things: &[Thing]) -> Vec<(&'static str, String)> {
    let folders = things.iter().filter(|thing| thing.is_dir).count() as u32;
    let chosen = Measure { files: things.len() as u32 - folders, folders, ..Measure::default() };
    let all = measure_things(files, things);
    let mut facts: Vec<(&'static str, String)> = Vec::new();
    facts.push((
        tr("Selected"),
        tf!("{count} things ({contents})", count = things.len(), contents = several::contents_inside(chosen)),
    ));
    facts.push((tr("Location"), String::from(tr(Place::Bin.label()))));
    if folders > 0 {
        // The folders themselves, and what is in them.
        let held = Measure {
            folders: all.folders + folders,
            ..all
        };
        facts.push((tr("Contains"), several::contents(held)));
    }
    facts.push((tr("Size"), several::both_sizes(all.bytes)));
    facts
}

/// What there is to know about one thing in the bin.
pub fn properties_of_thing(kinds: &mut Kinds, files: &mut dyn Files, thing: &Thing) -> Vec<(&'static str, String)> {
    let found = Metadata {
        name: thing.name.clone(),
        is_dir: thing.is_dir,
        size: thing.size,
        modified: None,
    };
    let mut facts: Vec<(&'static str, String)> = Vec::new();
    facts.push((tr("Name"), thing.name.clone()));
    facts.push((tr("Kind"), shown(&kinds.name_of(&found)).to_string()));
    facts.push((
        tr("Was in"),
        match &thing.from {
            Some(_) => way_to(thing.home()).join(" > "),
            None => String::from(tr("Nobody knows: it comes back to Home")),
        },
    ));
    if thing.when.is_some() {
        facts.push((tr("Deleted"), words::long_date(thing.when)));
    }
    if thing.is_dir {
        match ops::measure(files, &thing.path()) {
            Ok(measure) => {
                facts.push((tr("Contains"), several::contents(measure)));
                facts.push((tr("Size"), several::both_sizes(measure.bytes)));
            }
            Err(error) => facts.push((tr("Contains"), String::from(widgets::explain(error)))),
        }
    } else {
        facts.push((tr("Size"), several::both_sizes(thing.size)));
    }
    facts
}
