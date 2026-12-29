//! What can be done with a disk, and everything that is asked and said on the way.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use check::{Findings, NotBegun, Refused};
use drives::disks::{is_carried, model_of, name_of};
use duffos_disks::{Failed, Left, Made, Obstacle, Plan, Wish, Why, Writing, can, is_not_ours, is_the_word, word};
use duffos_fs::VolumeKind;
use duffos_fs::probe::Content;
use duffos_sdk::disk::{Disk, NotTaken};
use duffos_sdk::files::{self, path};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::Key;
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::widgets::{Dialog, Edited, explain, pick_file};
use duffos_sdk::lang::{Said, Word, locale, shown, t, tf, tr};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::volumes::{self, Asked, Volume};
use duffos_sdk::{Error, boot, rights, system, test_line};
use duffos_setup::{DiskView, Room, Run};

use crate::form::{self, Form, Place};
use crate::image::{ImageFile, NewImage};
use crate::look::Found;
use crate::work::{self, Job, NotDone, Running};
use crate::{App, Menu, Page, Stop};

/// What can be done with a disk, or with a piece of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Format,
    Delete,
    New,
    Check,
    Eject,
    Table,
    WriteImage,
    MakeImage,
    Mend,
}

impl Action {
    /// In the order of their numbers in a menu, which begin with 1.
    const ALL: [Action; 9] = [
        Action::Format,
        Action::Delete,
        Action::New,
        Action::Check,
        Action::Eject,
        Action::Table,
        Action::WriteImage,
        Action::MakeImage,
        Action::Mend,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Action::Format => tr("Format..."),
            Action::Delete => tr("Delete..."),
            Action::New => tr("New..."),
            Action::Check => tr("Check..."),
            Action::Eject => tr("Safely remove"),
            Action::Table => tr("New partition table..."),
            Action::WriteImage => tr("Write an image to this disk..."),
            Action::MakeImage => tr("Make an image of this disk..."),
            Action::Mend => tr("Repair the table..."),
        }
    }

    fn number(self) -> u16 {
        Self::ALL.iter().position(|&action| action == self).map_or(0, |place| place as u16 + 1)
    }

    fn from_number(number: u16) -> Option<Self> {
        Self::ALL.get(usize::from(number).checked_sub(1)?).copied()
    }
}

/// What is being done to a disk, for the headings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Doing {
    pub action: Action,
    /// What the page says as long as it goes on, and what a message says at the end.
    pub heading: &'static str,
    done: &'static str,
    failed: &'static str,
}

/// For each thing that is done to a disk. English, and marked for the translators.
const DOING: [Doing; 7] = [
    Doing {
        action: Action::Format,
        heading: t!("Formatting a partition"),
        done: t!("The partition is formatted."),
        failed: t!("The partition was not formatted"),
    },
    Doing {
        action: Action::Delete,
        heading: t!("Deleting a partition"),
        done: t!("The partition is deleted."),
        failed: t!("The partition was not deleted"),
    },
    Doing {
        action: Action::New,
        heading: t!("Making a partition"),
        done: t!("The new partition is made."),
        failed: t!("The partition was not made"),
    },
    Doing {
        action: Action::Table,
        heading: t!("Making a partition table"),
        done: t!("The disk has its new partition table."),
        failed: t!("The partition table was not made"),
    },
    Doing {
        action: Action::WriteImage,
        heading: t!("Writing an image"),
        done: t!("The image is on the disk, and every byte of it was compared."),
        failed: t!("The image was not written"),
    },
    Doing {
        action: Action::MakeImage,
        heading: t!("Making an image"),
        done: t!("The image of the disk is made."),
        failed: t!("The image was not made"),
    },
    Doing {
        action: Action::Mend,
        heading: t!("Repairing the partition table"),
        done: t!("The partition table is repaired."),
        failed: t!("The partition table was not repaired"),
    },
];

/// Something that is done to a disk, and which one that is.
pub struct UnderWay {
    pub running: Running,
    pub doing: Doing,
    pub disk: Disk,
    /// For an image that is made: its file, and where it hears that what there is of it is to
    /// be kept.
    image: Option<(String, Arc<AtomicBool>)>,
}

/// What a volume does on a thread of its own, because its disk can take its time.
pub struct Errand {
    volume: Volume,
    /// It is closed, to be taken out. Otherwise it is opened, to be looked at for damage.
    ejects: bool,
    asked: Asked<Result<(), Refused>>,
}

/// The window waits so long for a volume before it goes on without its answer.
const AT_ONCE_MS: u64 = 150;

/// The largest file that a volume with FAT32 can have.
const FAT32_FILE: u64 = u32::MAX as u64;

/// Where the panel for choosing a file begins, if there is such a folder.
const DOCUMENTS: &str = "/Home/Documents";

/// Why an administrator is asked. It is one reason for everything, because his yes holds for
/// everything that is done here afterwards.
const REASON: Word = Word(t!("Look at the disks, and change what is on them"));

/// What somebody hears whose image is not all of the disk, and who may throw the disk away
/// after that.
fn what_is_missing(made: &Made, file: String) -> String {
    let (name, list) = (path::file_name(&file).unwrap_or(&file), NewImage::list_of(&file));
    let bytes = |sectors: u64| locale().size(sectors * 512);
    let (missing, all) = (bytes(made.missing.sectors()), bytes(made.missing.on_disk()));
    let mut words = match made.ended {
        None => tf!(
            "The image is made, but {missing} of {all} could not be read. In {name} there are zeros there.",
            missing = missing,
            all = all,
            name = name
        ),
        Some(why) => format!(
            "{} {}",
            shown(&why),
            tf!("{name} is kept, but {missing} of {all} are missing in it.", name = name, missing = missing, all = all)
        ),
    };
    if files::metadata(&list).is_ok() {
        words.push(' ');
        words.push_str(&tf!("What is missing is listed in {list}.", list = path::file_name(&list).unwrap_or(&list)));
    }
    words
}

impl App {
    // --- What can be done -------------------------------------------------------------

    /// The same as the crate has it that knows what can be done to a disk. `None` for what is
    /// not a change of the table.
    fn wish(&self, action: Action) -> Option<Wish> {
        let piece = self.marked();
        match action {
            Action::Table => Some(Wish::Table),
            Action::Mend => Some(Wish::Mend),
            Action::Format => Some(Wish::Format(piece?.number?)),
            Action::Delete => Some(Wish::Delete(piece?.number?)),
            Action::New => Some(Wish::New(self.free_run()?)),
            _ => None,
        }
    }

    /// The part of the marked free room that can be used.
    fn free_run(&self) -> Option<Run> {
        let piece = self.marked().filter(|piece| piece.number.is_none())?;
        match self.found()?.view() {
            Some(view) => view.free.iter().filter(|free| free.overlaps(&piece.run)).max_by_key(|free| free.sectors).copied(),
            None => piece.run.whole_mebibytes(),
        }
    }

    /// Why nothing is changed on the chosen disk, or on the marked piece of it.
    fn obstacle(&self) -> Option<Obstacle> {
        let (found, piece) = (self.found()?, self.marked()?);
        let Some(view) = found.view() else {
            return found.refused().map(Obstacle::Refused).or_else(|| is_not_ours(piece));
        };
        let wish = match piece.number {
            Some(number) => Wish::Format(number),
            // What is in the way of a new partition is in the way of all of them. Nobody has to
            // be told that there is none in room that is too small for any.
            None => Wish::New(self.free_run().unwrap_or(piece.run)),
        };
        can(view, found.refused(), wish).err().filter(|why| *why != Obstacle::NotFree)
    }

    /// Whether a volume of the chosen disk is being looked at for damage. Nothing is done to
    /// the disk meanwhile.
    fn is_checked(&self) -> bool {
        self.found().is_some_and(|found| found.volumes.iter().any(|volume| volume.progress.is_some()))
    }

    /// Whether any volume is.
    pub fn is_checking(&self) -> bool {
        self.disks.iter().flat_map(|found| &found.volumes).any(|volume| volume.progress.is_some())
    }

    fn is_possible(&self, action: Action) -> bool {
        let Some(found) = self.found() else {
            return false;
        };
        if self.errand.is_some() || self.is_checked() {
            return false;
        }
        match action {
            Action::Check => {
                self.volume().is_some_and(|volume| check::is_possible(volume) || volume.is_root && self.checks_at_start)
            }
            Action::Eject => found.volumes.iter().any(Volume::can_be_taken_out),
            Action::WriteImage => found.refused().is_none(),
            // An image of a disk on which files are written meanwhile is one of a disk that
            // never was: half of a file from before and half from after.
            Action::MakeImage => !found.disk.holds_root && !matches!(found.view, Some(Err(_))),
            _ => match (found.view(), self.wish(action)) {
                (_, None) => false,
                (Some(view), Some(wish)) => can(view, found.refused(), wish).is_ok(),
                // An administrator is asked first, and then the disk is read.
                (None, Some(wish)) => {
                    let is_ours = || self.marked().is_some_and(|piece| is_not_ours(piece).is_none());
                    found.refused().is_none() && (!matches!(wish, Wish::Format(_)) || is_ours())
                }
            },
        }
    }

    /// What the buttons do on the page with the disks, and whether they can.
    pub fn actions(&self) -> Vec<(Action, bool)> {
        let (Some(found), Some(piece)) = (self.found(), self.marked()) else {
            return Vec::new();
        };
        let closed = found.view().filter(|view| view.closed.is_some() && found.refused().is_none());
        let mut actions = Vec::new();
        match (closed, piece.number) {
            // Whoever can have everything back is not to erase it.
            (Some(view), _) if view.can_mend_table() => actions.push(Action::Mend),
            // Nothing else can be done with it than to begin anew.
            (Some(_), _) => actions.push(Action::Table),
            (None, None) => actions.push(Action::New),
            (None, Some(_)) => actions.extend([Action::Format, Action::Delete]),
        }
        if piece.number.is_some() {
            actions.push(Action::Check);
        }
        if found.volumes.iter().any(Volume::can_be_taken_out) {
            actions.push(Action::Eject);
        }
        actions.into_iter().map(|action| (action, self.is_possible(action))).collect()
    }

    /// What is said below the table: what came of the last thing that was done, or why
    /// nothing can be done with what is marked.
    pub fn words(&self) -> String {
        let Some(found) = self.found() else {
            return String::new();
        };
        if !self.said.is_empty() {
            return self.said.clone();
        }
        if let Some(errand) = &self.errand {
            let disk = errand.volume.title();
            return if errand.ejects { tf!("Closing {disk}...", disk = disk) } else { tf!("Opening {disk}...", disk = disk) };
        }
        if self.wanted.is_some() {
            return tr("Looking at the disks...").into();
        }
        if self.is_checked() {
            return tr("The disk can be changed when the check is over.").into();
        }
        if found.disk.holds_root {
            return tr("DuffOS is running from this disk. It can be looked at, and nothing on it is changed.").into();
        }
        self.obstacle().map_or(String::new(), |why| shown(&why).to_string())
    }

    pub fn act_if_possible(&mut self, action: Action) {
        if self.is_possible(action) {
            self.act(action);
        }
    }

    // --- The menus --------------------------------------------------------------------

    /// The menu for the whole disk, at a point of the window or below its button.
    pub fn open_disk_menu(&mut self, at: Option<(i32, i32)>) {
        if self.found().is_none() {
            return;
        }
        let item = |action: Action| MenuItem::new(action.number(), action.label()).enabled(self.is_possible(action));
        let mut items = Vec::new();
        if self.found().and_then(Found::view).is_some_and(DiskView::can_mend_table) {
            items.push(item(Action::Mend));
        }
        items.extend([
            item(Action::Table),
            MenuItem::separator(),
            item(Action::WriteImage),
            item(Action::MakeImage),
        ]);
        if self.found().is_some_and(|found| found.volumes.iter().any(Volume::can_be_taken_out)) {
            items.extend([MenuItem::separator(), item(Action::Eject).icon(Icon::Eject)]);
        }
        let button = self.places(self.bounds()).menu;
        self.pop_up(at.unwrap_or((button.x, button.bottom() + 2)), items);
    }

    /// The menu for the marked piece.
    pub fn open_piece_menu(&mut self, at: Option<(i32, i32)>) {
        let items: Vec<MenuItem> = self
            .actions()
            .into_iter()
            .map(|(action, can)| {
                let item = MenuItem::new(action.number(), action.label()).enabled(can);
                if action == Action::Delete { item.shortcut("Del") } else { item }
            })
            .collect();
        if !items.is_empty() {
            let row = self.row_rect(self.bounds(), self.piece);
            self.pop_up(at.unwrap_or((row.x + 40, row.bottom())), items);
        }
    }

    fn pop_up(&mut self, (x, y): (i32, i32), items: Vec<MenuItem>) {
        let told = items.iter().filter(|item| !item.separator);
        let told: Vec<String> =
            told.map(|item| if item.enabled { item.label.clone() } else { format!("({})", item.label) }).collect();
        test_line!("disks", "menu: {}", told.join(" | "));
        self.menu = Menu::Actions;
        self.window.popup_menu(x, y, items);
    }

    pub fn menu_chosen(&mut self, id: u16) {
        match self.menu {
            Menu::Actions => {
                if let Some(action) = Action::from_number(id) {
                    self.act_if_possible(action);
                }
            }
            Menu::Name => {
                if let Some(form) = &mut self.form
                    && form.name.menu(id) == Edited::Text
                {
                    self.tell_form();
                }
            }
        }
        self.keep_focus();
    }

    // --- Asking and telling -------------------------------------------------------------

    fn ask(&mut self, mut dialog: Dialog) -> (usize, String) {
        self.draw();
        let window = self.window.clone();
        let chosen = dialog.run(&window, &mut |canvas| self.paint(canvas));
        self.pressed = None;
        (chosen, dialog.value())
    }

    /// Says what came of something, below the table.
    pub fn say(&mut self, words: String) {
        test_line!("disks", "says: {words}");
        self.said = words;
    }

    /// Says what has become of a disk that goes. It is said when the list does not have it any
    /// more, for what was said of a disk until then goes with it.
    fn say_farewell(&mut self, disk: u32, words: String) {
        if self.disks.iter().any(|found| found.disk.number == disk) {
            self.farewell = Some((disk, words));
        } else {
            self.say(words);
        }
    }

    /// Asks before a whole disk is erased. A word has to be typed, for a click is made too
    /// fast. `action` is what the button says.
    fn is_sure(&mut self, title: &str, question: &str, action: &'static str) -> bool {
        let wanted = tf!("Type {word} to go on.", word = word());
        let mut text = format!("{question}\n\n{wanted}");
        loop {
            let (chosen, typed) = self.ask(Dialog::prompt(title, &text, "", action).warning());
            if chosen != 0 {
                return false;
            }
            if is_the_word(&typed) {
                return true;
            }
            text = format!("{question}\n\n{} {wanted}", tr("That was another word."));
        }
    }

    // --- Doing it -----------------------------------------------------------------------

    /// Does something with the chosen disk or the marked piece, or begins to ask about it.
    pub fn act(&mut self, action: Action) {
        self.said.clear();
        self.wanted = None;
        match action {
            Action::Check => return self.check(),
            Action::Eject => return self.eject(),
            _ => {}
        }
        if !self.may_read() {
            // All the others need an administrator, and what is on the disk.
            match rights::as_administrator(&REASON) {
                Ok(()) => {
                    self.is_allowed = true;
                    self.wanted = Some(action);
                    self.look(None);
                }
                Err(Error::Cancelled) => {
                    test_line!("disks", "no administrator has allowed it");
                    self.say(tr("No administrator has allowed it.").into());
                }
                Err(error) => {
                    let why = explain(files::error(error));
                    self.ask(Dialog::message(tr("The disk cannot be changed now"), why).warning());
                }
            }
            return;
        }
        if self.found().is_some_and(|found| found.view.is_none()) {
            // It is only being read now, or the look that is under way began before anybody
            // was allowed to read it.
            self.wanted = Some(action);
            self.look(None);
            return;
        }
        if !self.is_possible(action) {
            // It could be so when it was asked for, and now the disk was read.
            self.tell_marked();
            return;
        }
        match action {
            Action::Format => self.ask_about_partition(),
            Action::New => {
                if let Some(run) = self.free_run() {
                    self.show_form(Place::Free(run), self.usual_kind(), "");
                }
            }
            Action::Table => self.show_form(Place::Disk, self.usual_kind(), ""),
            Action::Delete => self.delete(),
            Action::Mend => self.mend(),
            Action::WriteImage => self.write_image(),
            Action::MakeImage => self.make_image(),
            Action::Check | Action::Eject => {}
        }
    }

    /// The format that somebody most likely wants: what everybody can read for what is
    /// carried around.
    fn usual_kind(&self) -> VolumeKind {
        let is_carried = self.found().is_some_and(|found| is_carried(&found.disk));
        if is_carried { VolumeKind::Fat32 } else { VolumeKind::Duff }
    }

    fn ask_about_partition(&mut self) {
        let Some((found, piece)) = self.found().zip(self.marked()) else {
            return;
        };
        let Some(number) = piece.number else {
            return;
        };
        let volume = found.volume(number);
        let kind = match volume.map(|volume| volume.content) {
            Some(Content::Fat32) => VolumeKind::Fat32,
            Some(Content::Duff | Content::Encrypted) => VolumeKind::Duff,
            _ => self.usual_kind(),
        };
        // What it is called now, if somebody has called it anything.
        let name = match &piece.name {
            duffos_disks::Name::Own(name) if volume.is_some_and(|volume| volume.name == *name) => name.clone(),
            _ => String::new(),
        };
        self.show_form(Place::Partition(number), kind, &name);
    }

    fn show_form(&mut self, place: Place, kind: VolumeKind, name: &str) {
        let Some(found) = self.found() else {
            return;
        };
        self.form = Some(Form::new(place, found, kind, name));
        self.page = Page::Form;
        self.focus_on(Stop::Kinds);
        self.tell_form();
    }

    pub fn leave_form(&mut self) {
        self.form = None;
        self.page = Page::Disks;
        self.focus_on(Stop::Pieces);
        self.tell_marked();
    }

    /// Whether what the questions are about is not there any more.
    pub fn has_lost(&self, form: &Form) -> bool {
        let Some(view) = self.found().and_then(|found| found.view()) else {
            return true;
        };
        match form.place {
            Place::Partition(number) => view.part(number).is_none(),
            Place::Free(run) => !view.free.contains(&run),
            Place::Disk => false,
        }
    }

    /// Tells the test scenarios what the form says now.
    pub fn tell_form(&self) {
        let (Some(form), Some(found)) = (&self.form, self.found()) else {
            return;
        };
        let (kind, size) = (form::about(form.chosen()).0, form.room.as_ref().map(|room| room.run().bytes()));
        let size = size.map_or(String::new(), |size| format!(", {}", locale().size(size)));
        let why = form.plan(found).err().map_or(String::new(), |why| format!(": {}", shown(&why)));
        test_line!("disks", "form: {kind}, \"{}\"{size}{why}", form.name.text());
    }

    pub fn choose_kind(&mut self, place: usize) {
        if let Some(form) = &mut self.form
            && place < form.kinds.len()
            && core::mem::replace(&mut form.kind, place) != place
        {
            self.tell_form();
        }
    }

    pub fn key_in_form(&mut self, key: Key) {
        let Some(form) = &mut self.form else {
            return;
        };
        if self.focus == Stop::Kinds {
            let to = match key {
                Key::Up => form.kind.saturating_sub(1),
                Key::Down => (form.kind + 1).min(form.kinds.len() - 1),
                _ => return,
            };
            self.choose_kind(to);
        } else if let Some(room) = &mut form.room {
            match key {
                Key::Left | Key::Down => room.step(-1),
                Key::Right | Key::Up => room.step(1),
                Key::PageDown => room.step(-8),
                Key::PageUp => room.step(8),
                Key::Home => room.step(i32::MIN / 2),
                Key::End => room.step(i32::MAX / 2),
                _ => return,
            }
            self.tell_form();
        }
    }

    /// The button that chooses the size follows the mouse.
    pub fn drag_size(&mut self, x: i32) {
        let Some(track) = self.form_places(self.bounds()).and_then(|places| places.track) else {
            return;
        };
        if let Some(room) = self.form.as_mut().and_then(|form| form.room.as_mut()) {
            Room::go_to(room, (x - track.x).max(0) as u32, track.w.max(1) as u32);
        }
    }

    /// The button of the form that goes on.
    pub fn form_is_filled_in(&mut self) {
        let (Some(form), Some(found)) = (&self.form, self.found()) else {
            return;
        };
        let action = match form.place {
            Place::Partition(_) => Action::Format,
            Place::Free(_) => Action::New,
            Place::Disk => Action::Table,
        };
        if let Ok(plan) = form.plan(found) {
            self.change(action, plan);
        }
    }

    fn delete(&mut self) {
        let (Some(found), Some(number)) = (self.found(), self.marked().and_then(|piece| piece.number)) else {
            return;
        };
        let Some(view) = found.view() else {
            return;
        };
        if let Ok(plan) = Plan::new(view, found.refused(), duffos_disks::Change::Delete { number }) {
            self.change(Action::Delete, plan);
        }
    }

    fn mend(&mut self) {
        let plan = self.found().and_then(|found| Plan::new(found.view()?, found.refused(), duffos_disks::Change::Mend).ok());
        if let Some(plan) = plan {
            self.change(Action::Mend, plan);
        }
    }

    /// Asks whether a change is to be made, and begins.
    fn change(&mut self, action: Action, plan: Plan) {
        let Some(found) = self.found() else {
            return;
        };
        let question = plan.question(&name_of(&found.disk), &found.pieces).map(|question| {
            let mut words = Vec::from([shown(&question).to_string()]);
            words.extend(plan.warnings().iter().map(|warning| shown(warning).to_string()));
            words.join(" ")
        });
        let is_sure = match (question, action) {
            // Nothing is lost, and whoever has filled in the form knows what he wants.
            (None, _) => true,
            (Some(question), Action::Table) => {
                self.is_sure(tr("Make a new partition table?"), &question, tr("Erase the disk"))
            }
            // Nothing is lost by this one.
            (Some(question), Action::Mend) => {
                let title = tr("Repair the partition table?");
                self.ask(Dialog::confirm(title, &question, &[tr("Repair"), tr("Cancel")])).0 == 0
            }
            (Some(question), _) => {
                let (title, label) = match action {
                    Action::Format => (tr("Format this partition?"), tr("Format|button")),
                    _ => (tr("Delete this partition?"), tr("Delete")),
                };
                let dialog = Dialog::confirm(title, &question, &[label, tr("Cancel")]);
                self.ask(dialog.warning().careful()).0 == 0
            }
        };
        if is_sure {
            let takes = plan.takes();
            self.begin(action, Job::Change(plan), &takes);
        }
    }

    /// The folder in which a file is looked for first.
    fn first_folder() -> &'static str {
        if files::metadata(DOCUMENTS).is_ok_and(|found| found.is_dir) { DOCUMENTS } else { path::ROOT }
    }

    fn pick(&mut self, save: bool, name: &str) -> Option<String> {
        self.draw();
        let window = self.window.clone();
        let picked = pick_file(&window, &mut |canvas| self.paint(canvas), save, Self::first_folder(), name);
        self.pressed = None;
        picked
    }

    fn write_image(&mut self) {
        let Some(file) = self.pick(false, "") else {
            return;
        };
        let title = tr("The image was not written");
        let (Some(found), at) = (self.found(), volumes::of(&file).ok()) else {
            return;
        };
        let disk = name_of(&found.disk);
        if at.is_some_and(|volume| volume.disk == found.disk.number) {
            let words = tr("The file is on this very disk. Copy it to another one first.");
            self.ask(Dialog::message(title, words).warning());
            return;
        }
        let looked = ImageFile::open(&file).map_err(duffos_disks::NoImage::Unreadable);
        let looked = looked.and_then(|mut image| Writing::look(&mut image).map(|contents| (image, contents)));
        let (image, plan) = match (looked, found.view()) {
            (Err(why), _) => {
                self.ask(Dialog::message(title, &shown(&why).to_string()).warning());
                return;
            }
            (_, None) => return,
            (Ok((image, contents)), Some(view)) => match Writing::new(view, found.refused(), contents) {
                Ok(plan) => (image, plan),
                Err(why) => {
                    self.ask(Dialog::message(title, &shown(&why).to_string()).warning());
                    return;
                }
            },
        };
        let question = plan.question(&disk, path::file_name(&file).unwrap_or(&file), &found.pieces);
        let mut words = Vec::from([shown(&question).to_string()]);
        words.extend(plan.warnings().iter().map(|warning| shown(warning).to_string()));
        if self.is_sure(tr("Write this image?"), &words.join(" "), tr("Erase the disk")) {
            let takes = plan.writes();
            self.begin(Action::WriteImage, Job::Write(plan, image), &takes);
        }
    }

    fn make_image(&mut self) {
        let Some(sectors) = self.found().map(|found| found.disk.sectors) else {
            return;
        };
        let Some(file) = self.pick(true, "disk.img") else {
            return;
        };
        let bytes = sectors * 512;
        let size = locale().size(bytes);
        let number = self.found().map(|found| found.disk.number);
        let why = match volumes::of(&file) {
            Err(error) => Some(explain(files::error(error)).into()),
            Ok(volume) if Some(volume.disk) == number => {
                Some(tr("The file would be on this very disk. Choose a folder on another one.").into())
            }
            Ok(volume) if volume.content == Content::Fat32 && bytes > FAT32_FILE => Some(tf!(
                "The image has {size}, and with FAT32 a file can have 4 GB at most. Choose a folder on a disk with DuffFS.",
                size = size
            )),
            Ok(volume) if volume.free_bytes < bytes => {
                let free = locale().size(volume.free_bytes);
                Some(tf!("The image has {size}, and on {disk} there are only {free} free.", size = size, disk = volume.title(), free = free))
            }
            Ok(_) => None,
        };
        match why {
            Some(why) => {
                let why: String = why;
                self.ask(Dialog::message(tr("The image was not made"), &why).warning());
            }
            // Everything on it is claimed, so that nobody writes there while it is read.
            None => {
                let image = NewImage::at(&file);
                let keep = image.keep();
                self.begin(Action::MakeImage, Job::Read(image), &[Run { first: 0, sectors }]);
                if let Some(work) = &mut self.running {
                    work.image = Some((file, keep));
                }
            }
        }
    }

    /// Does what was agreed to, which takes these parts of the disk.
    fn begin(&mut self, action: Action, job: Job, takes: &[Run]) {
        let Some(disk) = self.found().map(|found| found.disk.clone()) else {
            return;
        };
        let Some(&doing) = DOING.iter().find(|doing| doing.action == action) else {
            return;
        };
        let takes = takes.iter().map(|run| (run.first, run.sectors)).collect();
        match work::start(job, disk.clone(), takes, self.window.poster()) {
            Ok(running) => {
                self.page = Page::Working;
                self.running = Some(UnderWay { running, doing, disk, image: None });
                self.was_warned = false;
                self.focus_on(Stop::Button(0));
                // From here on the system asks before it ends this program.
                self.window.set_unsaved(true);
            }
            Err(error) => self.tell_refusal(&disk, &NotTaken { error, by: None }),
        }
    }

    /// Says why the system did not give what a change takes.
    fn tell_refusal(&mut self, disk: &Disk, why: &NotTaken) {
        // The questions of a form are answered already: whoever wants to can try again.
        let (page, stop) = if self.form.is_some() { (Page::Form, Stop::Kinds) } else { (Page::Disks, Stop::Pieces) };
        self.page = page;
        self.focus_on(stop);
        test_line!("disks", "refused: {}", Said::of(why));
        let why = tf!("{disk}: {why}.", disk = model_of(disk), why = shown(why));
        let words = format!("{why} {}", tr("Nothing on the disk was changed."));
        self.ask(Dialog::message(tr("The disk cannot be changed now"), &words).warning());
    }

    /// Asks whether what is being done is to be stopped. It waits for the answer. `closes` is
    /// for somebody who wants to close the window.
    pub fn ask_to_stop(&mut self, closes: bool) {
        let can = self.running.as_ref().is_some_and(|work| work.running.may_stop());
        if can {
            if closes {
                self.window.close_prompting();
            }
            let writes = self.running.as_ref().is_some_and(|work| work.running.wait());
            let action = self.running.as_ref().map(|work| work.doing.action);
            let text = match action {
                Some(Action::MakeImage) => {
                    t!("Nothing on the disk was changed. What was read until now can be kept, with a list of what is missing.")
                }
                _ if !writes => t!("Nothing on the disk was changed yet."),
                _ => t!("What was on the disk is gone already, and nothing starts from it."),
            };
            let is_image = action == Some(Action::MakeImage);
            let buttons = [tr("Keep what there is"), tr("Delete the file"), tr("Continue")];
            let buttons = if is_image { &buttons[..] } else { &[tr("Stop"), tr("Continue")] };
            let dialog = Dialog::confirm(tr("Stop now?"), tr(text), buttons);
            let answer = self.ask(dialog.warning().careful().for_closing()).0;
            let stops = answer + 1 < buttons.len();
            if let Some(UnderWay { running, image, .. }) = &self.running {
                if let Some((_, keep)) = image {
                    keep.store(answer == 0, Ordering::Release);
                }
                // It can have come to its end before it heard that it was to wait.
                if stops && running.may_stop() {
                    running.stop();
                }
                running.go_on();
            }
        }
        if closes {
            self.window.close_declined();
            self.was_warned = true;
            test_line!("disks", "says: {}", tr("Do not turn the computer off."));
        }
    }

    /// What was being done may be over.
    pub fn follow_work(&mut self) {
        let Some(UnderWay { running, doing, disk, image }) = self.running.take_if(|work| work.running.is_over()) else {
            return;
        };
        let result = running.end();
        self.window.set_unsaved(false);
        // The table of the disk is another one, whatever came of it.
        self.look(Some(disk.number));
        let result = match result {
            Err(NotDone::Refused(why)) => return self.tell_refusal(&disk, &why),
            Err(NotDone::Failed(failed)) => Err(failed),
            Ok(made) => Ok(made.filter(|made| !made.missing.is_nothing())),
        };
        (self.form, self.page) = (None, Page::Disks);
        self.focus_on(Stop::Pieces);
        let (title, words) = match &result {
            Ok(None) => (tr("Disks"), String::from(tr(doing.done))),
            Ok(Some(made)) => (tr("The image is not whole"), what_is_missing(made, image.map_or(String::new(), |(file, _)| file))),
            Err(Failed { why: Why::Stopped, left }) => (tr("Disks"), format!("{} {}", shown(&Why::Stopped), shown(left))),
            Err(failed) => (tr(doing.failed), shown(failed).to_string()),
        };
        if !self.in_front {
            let kind = if matches!(result, Ok(None)) { Kind::Info } else { Kind::Warning };
            self.told = notify::show(&Notification { title, text: &words, kind, argument: None }).ok();
        }
        match result {
            Err(failed) if failed.why != Why::Stopped || failed.left != Left::Untouched => {
                self.ask(Dialog::message(tr(doing.failed), &words).warning());
            }
            Ok(Some(_)) => {
                self.ask(Dialog::message(title, &words).warning());
            }
            _ => self.say(words),
        }
    }

    // --- Volumes: taking out, and looking for damage ------------------------------------

    /// Has a volume do something on a thread.
    fn send(&mut self, volume: Volume, ejects: bool) {
        let (poster, id) = (self.window.poster(), volume.id);
        let ask = move || if ejects { volumes::take_out(id) } else { volumes::open(id) }.map_err(Refused::of);
        let mut asked = Asked::send(ask, move || {
            // The window looks by itself now and then.
            let _ = poster.post(0);
        });
        match asked.answer(AT_ONCE_MS) {
            Some(result) => self.has_answered(volume, ejects, result),
            None => self.errand = Some(Errand { volume, ejects, asked }),
        }
    }

    /// Closes what is on the chosen disk, so that it can be taken out. The system says that
    /// it can be, in a notice.
    fn eject(&mut self) {
        let volume = self.found().and_then(|found| found.volumes.iter().find(|volume| volume.can_be_taken_out()));
        if let Some(volume) = volume.cloned() {
            self.send(volume, true);
        }
    }

    fn check(&mut self) {
        let Some(volume) = self.volume().cloned() else {
            return;
        };
        if volume.is_root {
            self.check_at_start(&volume);
        } else if self.ask(check::question(&volume)).0 == 0 {
            if volume.path.is_some() {
                self.begin_check(&volume, false);
            } else {
                self.send(volume, false);
            }
        }
    }

    /// The volume the system runs from is looked at when the computer starts, before anything
    /// is read from it.
    fn check_at_start(&mut self, volume: &Volume) {
        let question = Dialog::confirm(
            &tf!("Check {disk} for errors?", disk = volume.title()),
            tr("DuffOS runs from this disk, so it is checked when the computer starts the next time, and repaired if it is damaged. If it is too full for that, files that are damaged anyway are deleted."),
            &[tr("Restart now"), tr("At the next start"), tr("Cancel")],
        );
        let chosen = self.ask(question).0;
        if chosen == 2 {
            return;
        }
        let wanted = || boot::set_next_start(Some(boot::NextStart::Check)).map_err(|failure| failure.error);
        match rights::with_administrator(&Word(t!("Check the disk of the system at the next start")), wanted) {
            Ok(()) if chosen == 0 => {
                if let Err(error) = system::restart() {
                    test_line!("disks", "no restart: {}", error.message());
                }
            }
            Ok(()) => self.say(tr("The disk is checked when the computer starts the next time.").into()),
            Err(Error::Cancelled) => self.say(tr("No administrator has allowed it.").into()),
            Err(error) => {
                self.ask(check::not_begun(volume, &Refused::of(error)));
            }
        }
    }

    /// Whether a volume has done what it was asked for, or a check is over. Returns whether
    /// there is something new to be seen.
    pub fn follow_volumes(&mut self) -> bool {
        let mut is_new = false;
        if let Some(mut errand) = self.errand.take() {
            match errand.asked.answer(0) {
                Some(result) => {
                    self.has_answered(errand.volume, errand.ejects, result);
                    is_new = true;
                }
                None => self.errand = Some(errand),
            }
        }
        if let Some(volume) = self.checked.take_if(|volume| check::progress_of(volume).is_none()) {
            self.tell_findings(&volume);
            is_new = true;
        }
        is_new
    }

    fn has_answered(&mut self, volume: Volume, ejects: bool, result: Result<(), Refused>) {
        self.look(None);
        match result {
            Ok(()) if ejects => self.say_farewell(volume.disk, tf!("The disk {disk} was closed.", disk = volume.title())),
            Ok(()) => self.begin_check(&volume, false),
            Err(why) if why.error == files::error(Error::DiskRemoved) => {
                self.say_farewell(volume.disk, tf!("The disk {disk} was taken out.", disk = volume.title()));
            }
            Err(why) if ejects => {
                self.ask(check::not_ejected(&volume, &why));
            }
            Err(why) => {
                let title = tf!("{disk} was not opened", disk = volume.title());
                self.ask(Dialog::message(&title, explain(why.error)).warning());
            }
        }
    }

    /// Begins a check, or a repair, and shows how far it is.
    fn begin_check(&mut self, volume: &Volume, repairs: bool) {
        // The panel with the question is gone from the window before the system asks one.
        self.draw();
        match check::begin(volume, repairs) {
            Err(NotBegun::NotAllowed) => {
                test_line!("disks", "no administrator has allowed it");
                return self.say(tr("No administrator has allowed it.").into());
            }
            Err(NotBegun::Refused(why)) => {
                self.ask(check::not_begun(volume, &why));
                return;
            }
            Ok(()) => {}
        }
        let words = tr("You can go on with something else: this window says what was found when it is done.");
        let mut dialog = check::waiting(volume, repairs, words);
        let window = self.window.clone();
        let chosen = dialog.run_while(&window, &mut |canvas| self.paint(canvas), &mut || check::progress_of(volume));
        self.pressed = None;
        self.look(None);
        if chosen.is_none() {
            self.tell_findings(volume);
        } else {
            self.checked = Some(volume.clone());
        }
    }

    /// The check is over: says what was found, and offers a repair if there is something to be
    /// done.
    fn tell_findings(&mut self, volume: &Volume) {
        self.look(None);
        let Some(Findings { dialog, offers_repair }) = check::findings(volume) else {
            return self.say(tf!("The disk {disk} is not there any more.", disk = volume.title()));
        };
        if self.ask(dialog).0 == 0 && offers_repair && self.ask(check::repair_question(volume)).0 == 0 {
            self.begin_check(volume, true);
        }
    }
}
