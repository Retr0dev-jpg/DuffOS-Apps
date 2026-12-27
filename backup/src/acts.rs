//! What a person can have done here, what is asked before it, and what is said when it is over.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_backup::{Answer, Every, Name, Scope, extras};
use duffos_explorer::{several, words as sizes};
use duffos_fs::path;
use duffos_sdk::files::Timestamp;
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::widgets::{Dialog, explain, pick_folder, way_to};
use duffos_sdk::lang::{said, shown, tf, tr};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::volumes::{self, Asked, Volume};
use duffos_sdk::{Error, packages, rights, test_line, users};

use crate::browse::Browse;
use crate::place::{Here, NotReady, Opening, Prepared, State, is_in, prepare};
use crate::words::{self, Told};
use crate::work::{Job, Outcome, Running, Wish};
use crate::{App, Page, SOON_MS, Stop};

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    BackUp,
    /// Shows what is in the marked backup.
    Open,
    Check,
    /// On the page with the folders.
    Add,
    Remove,
    TakeFolders,
    /// On the page with a backup.
    Back,
    RestoreAll,
    RestoreThis,
    Stop,
}

/// What a menu is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Whose,
    Targets,
    Every,
    /// The marked line of the list.
    Line,
}

/// What the numbers of the menu for a line of the list stand for.
const OPEN: u16 = 1;
const DELETE: u16 = 2;
const FOLDER: u16 = 3;

/// What is being done, for the page that says how far it is.
#[derive(Clone, PartialEq, Eq)]
pub enum Doing {
    BackingUp,
    Checking,
    Deleting,
    Reading,
    /// Which backup is put back.
    Restoring(Name),
}

/// A disk is made ready for the backups.
pub struct Preparing {
    asked: Asked<Result<Prepared, NotReady>>,
    top: String,
    /// What the computer is to be called there.
    name: String,
    /// Somebody wants a backup, and it is made when the disk is ready.
    then_back_up: bool,
}

impl App {
    /// The buttons at the lower right from left to right, and whether each can be pressed.
    pub fn buttons(&self) -> Vec<(Act, &'static str, bool)> {
        let has_marked = self.mark < self.lines();
        match self.page {
            Page::Main => {
                let is_free = !self.is_busy && self.preparing.is_none();
                let can_write = is_free && !matches!(self.found.state, State::Missing | State::Unusable(_) | State::Failed(_));
                Vec::from([
                    (Act::Check, tr("Check..."), is_free && has_marked),
                    (Act::Open, tr("Restore..."), is_free && has_marked),
                    (Act::BackUp, tr("Back up now"), can_write && self.has_looked),
                ])
            }
            Page::Folders => {
                Vec::from([(Act::Add, tr("Add..."), true), (Act::Remove, tr("Remove"), has_marked), (Act::TakeFolders, tr("OK"), true)])
            }
            Page::Browse => {
                let has_files = self.browse.as_ref().is_some_and(|browse| !browse.snapshot.things.is_empty());
                Vec::from([
                    (Act::Back, tr("Back"), true),
                    (Act::RestoreAll, tr("Restore everything..."), has_files),
                    (Act::RestoreThis, tr("Restore..."), self.line().is_some_and(|line| !line.is_empty)),
                ])
            }
            Page::Working => {
                let can = self.running.as_ref().is_some_and(|(running, doing)| !running.is_stopping() && *doing != Doing::Deleting);
                Vec::from([(Act::Stop, tr("Cancel"), can)])
            }
        }
    }

    pub fn act(&mut self, act: Act) {
        match act {
            Act::BackUp => self.back_up(),
            Act::Open => self.open_line(),
            Act::Check => {
                let text = tr("Every backup is read from its beginning to its end. With many of them this takes a while.");
                if self.ask(Dialog::confirm(tr("Check the backups?"), text, &[tr("Check|button"), tr("Cancel")])) == 0 {
                    self.start(Job::Check, Doing::Checking);
                }
            }
            Act::Add => self.add_folder(),
            Act::Remove => self.delete_line(),
            Act::TakeFolders => self.take_folders(),
            Act::Back => self.escape(),
            Act::RestoreAll => self.restore_everything(),
            Act::RestoreThis => self.restore_marked(),
            Act::Stop => {
                self.ask_to_stop();
            }
        }
    }

    pub fn escape(&mut self) {
        match self.page {
            Page::Main => {}
            Page::Folders => self.go_to(Page::Main),
            Page::Browse => {
                let name = self.browse.take().map(|browse| browse.snapshot.name);
                self.go_to(Page::Main);
                let place = self.backups().position(|other| Some(*other) == name);
                self.mark = place.unwrap_or(0);
                self.keep_in_view();
                self.tell_marked();
            }
            Page::Working => {
                self.ask_to_stop();
            }
        }
    }

    // --- Dialogs -------------------------------------------------------------------

    pub fn ask(&mut self, mut dialog: Dialog) -> usize {
        dialog.run(&self.window.clone(), &mut |canvas: &mut Canvas<'_>| self.paint(canvas))
    }

    fn tell_all(&mut self, told: &Told) {
        let dialog = Dialog::message(&told.title, &told.text());
        self.ask(if told.is_trouble { dialog.warning() } else { dialog });
    }

    pub fn say(&mut self, words: String) {
        test_line!("backup", "says: {words}");
        self.said = words;
    }

    // --- What is chosen --------------------------------------------------------------

    fn pop_up(&mut self, menu: Menu, stop: Stop, at: Option<(i32, i32)>, items: Vec<MenuItem>) {
        let stops = self.stops(self.bounds());
        let Some((_, rect)) = stops.iter().find(|(other, _)| *other == stop) else {
            return;
        };
        let told: Vec<String> = items
            .iter()
            .filter(|item| !item.separator)
            .map(|item| if item.enabled { item.label.clone() } else { format!("({})", item.label) })
            .collect();
        test_line!("backup", "menu: {}", told.join(" | "));
        self.menu = menu;
        let (x, y) = at.unwrap_or((rect.x, rect.bottom() + 2));
        self.window.popup_menu(x, y, items);
    }

    fn choice(id: usize, label: &str, is_chosen: bool) -> MenuItem {
        let item = MenuItem::new(id as u16, label);
        if is_chosen { item.icon(Icon::Check) } else { item }
    }

    pub fn open_whose(&mut self) {
        let is_everybodys = self.here.scope == Scope::Everybody;
        let items = [
            Self::choice(1, tr("My files"), !is_everybodys),
            Self::choice(2, tr("The files of all users"), is_everybodys),
        ];
        self.pop_up(Menu::Whose, Stop::Whose, None, items.into());
    }

    pub fn open_targets(&mut self) {
        if self.volumes.is_empty() {
            return;
        }
        let chosen = self.found.volume.as_ref().map(|volume| volume.id);
        let label = |volume: &Volume| {
            let words = match volume.remark() {
                Some(remark) => shown(&remark).to_string(),
                None => tf!("{size} free", size = sizes::size(volume.free_bytes)),
            };
            format!("{} ({words})", volume.title())
        };
        let can = |volume: &Volume| {
            let is_open = volume.path.is_some() && !volume.is_read_only && !volume.is_damaged && volume.progress.is_none();
            is_open || volume.can_be_opened()
        };
        let items = self.volumes.iter().enumerate();
        let items = items.map(|(place, volume)| Self::choice(place + 1, &label(volume), Some(volume.id) == chosen).enabled(can(volume)));
        let items = items.collect();
        self.offered = self.volumes.clone();
        self.pop_up(Menu::Targets, Stop::Target, None, items);
    }

    pub fn open_every(&mut self) {
        let chosen = self.here.choice.every;
        let items = Every::ALL.iter().enumerate();
        let items = items.map(|(place, every)| Self::choice(place + 1, how_often(*every), *every == chosen));
        self.pop_up(Menu::Every, Stop::Every, None, items.collect());
    }

    pub fn open_line_menu(&mut self, at: Option<(i32, i32)>) {
        if self.mark >= self.lines() {
            return;
        }
        let items = match self.page {
            Page::Main => Vec::from([
                MenuItem::new(OPEN, tr("Show what is in it")),
                MenuItem::separator(),
                MenuItem::new(DELETE, tr("Delete...")).shortcut("Del").enabled(!self.is_busy),
            ]),
            Page::Folders => Vec::from([MenuItem::new(DELETE, tr("Remove")).shortcut("Del")]),
            Page::Browse => {
                let (is_folder, is_empty) = self.line().map_or((false, true), |line| (line.is_folder, line.is_empty));
                let open = is_folder.then(|| MenuItem::new(FOLDER, tr("Open")));
                open.into_iter().chain([MenuItem::new(OPEN, tr("Restore...")).enabled(!is_empty)]).collect()
            }
            Page::Working => return,
        };
        let row = self.row_rect(self.bounds(), self.mark);
        self.pop_up(Menu::Line, Stop::List, Some(at.unwrap_or((row.x + 40, row.bottom()))), items);
    }

    pub fn menu_chosen(&mut self, id: u16) {
        let place = usize::from(id).saturating_sub(1);
        match self.menu {
            Menu::Whose => self.choose_whose(id == 2),
            Menu::Targets => {
                if let Some(volume) = self.offered.get(place).cloned() {
                    self.choose_target(&volume);
                }
            }
            Menu::Every => {
                if let Some(every) = Every::ALL.get(place) {
                    let mut choice = self.here.choice.clone();
                    choice.every = *every;
                    self.save(choice);
                }
            }
            Menu::Line => match (self.page, id) {
                (Page::Browse, OPEN) => self.restore_marked(),
                (_, OPEN | FOLDER) => self.open_line(),
                (_, DELETE) => self.delete_line(),
                _ => {}
            },
        }
    }

    fn say_unsaved(&mut self, error: &Error) {
        self.say(tf!("That holds until the computer is started again. It could not be written down: {why}.", why = shown(error)));
    }

    fn save(&mut self, choice: duffos_backup::Choice) {
        if let Err(error) = self.here.save(choice) {
            self.say_unsaved(&error);
        }
        self.look();
        self.tell();
    }

    fn choose_whose(&mut self, is_everybodys: bool) {
        if is_everybodys == (self.here.scope == Scope::Everybody) {
            return;
        }
        // All of what is done for everybody is refused otherwise. A yes holds until the window
        // is closed.
        if is_everybodys && rights::as_administrator(&said!("Back up and restore the files of all users")).is_err() {
            return;
        }
        self.here = Here::read(is_everybodys);
        self.found = Default::default();
        self.has_looked = false;
        self.opening = Opening::Quietly;
        self.said.clear();
        (self.mark, self.above) = (0, 0);
        self.look();
    }

    fn choose_target(&mut self, volume: &Volume) {
        if volume.is_root {
            let text = tr("The system runs from this disk, and the files are on it as well. A backup there helps when a file was deleted by mistake, but not when the disk breaks.");
            let dialog = Dialog::confirm(tr("Back up to the same disk?"), text, &[tr("Use it"), tr("Cancel")]).warning().careful();
            if self.ask(dialog) != 0 {
                return;
            }
        }
        // A volume that is closed is called so when it is open.
        let top = match &volume.path {
            Some(path) => path.clone(),
            None => format!("{}{}/{}", path::ROOT, path::VOLUMES, volume.name),
        };
        let closed = volume.path.is_none().then_some(volume.id);
        let name = String::from(self.here.name());
        self.prepare(top, name, false, false, closed);
    }

    /// Makes a disk ready, on a thread of its own, and opens the volume with this number first.
    fn prepare(&mut self, top: String, name: String, is_this_computer: bool, then_back_up: bool, closed: Option<u32>) {
        let (here, poster) = (self.here.clone(), self.window.poster());
        let (to, called) = (top.clone(), name.clone());
        let work = move || {
            if let Some(id) = closed {
                volumes::open(id).map_err(|error| match error {
                    Error::Cancelled => NotReady::Locked,
                    error => NotReady::Failed(duffos_sdk::files::error(error)),
                })?;
            }
            prepare(here.clone(), &to, &called, is_this_computer)
        };
        let asked = Asked::send(work, move || {
            let _ = poster.post(0);
        });
        self.said.clear();
        self.preparing = Some(Preparing { asked, top, name, then_back_up });
    }

    /// Looks whether a disk is ready.
    pub fn follow_preparing(&mut self) -> bool {
        let Some(result) = self.preparing.as_mut().and_then(|preparing| preparing.asked.answer(0)) else {
            return false;
        };
        let Some(Preparing { top, name, then_back_up, .. }) = self.preparing.take() else {
            return false;
        };
        match result {
            Ok(Prepared { here, unsaved }) => {
                test_line!("backup", "ready: {top}, called {name}");
                self.here = here;
                self.found = self.here.look(Opening::Not);
                self.look();
                self.tell();
                if let Some(error) = unsaved {
                    self.say_unsaved(&error);
                }
                if then_back_up {
                    self.back_up();
                }
            }
            // He knows why.
            Err(NotReady::Locked) => {}
            Err(NotReady::Strange) => self.ask_whose_they_are(top, name, then_back_up),
            Err(NotReady::Failed(error)) => self.say(tf!("The disk cannot be used: {why}", why = explain(error))),
            Err(NotReady::NoNumber(error)) => self.say(tf!("The disk cannot be used: {why}", why = shown(&error))),
        }
        true
    }

    /// There are backups of a computer that is called like this one.
    fn ask_whose_they_are(&mut self, top: String, name: String, then_back_up: bool) {
        let text = tf!(
            "On this disk there are backups of a computer that is called {name} already. If it was this one, before DuffOS was installed \
             anew or on another disk, they can be restored, and new ones are added to them.",
            name = name
        );
        let buttons = [tr("It was this one"), tr("Another one"), tr("Cancel")];
        match self.ask(Dialog::confirm(tr("Are these the backups of this computer?"), &text, &buttons)) {
            0 => self.prepare(top, name, true, then_back_up, None),
            1 => {
                let text = tr("The backups of this computer get a folder of their own. What is it to be called?");
                let mut dialog = Dialog::prompt(tr("A name for this computer"), text, &format!("{name} 2"), tr("OK"));
                let window = self.window.clone();
                if dialog.run(&window, &mut |canvas: &mut Canvas<'_>| self.paint(canvas)) == 0 {
                    let name = dialog.value();
                    let name = if name.trim().is_empty() { self.here.computer.clone() } else { name.trim().into() };
                    self.prepare(top, name, false, then_back_up, None);
                }
            }
            _ => {}
        }
    }

    // --- The folders -------------------------------------------------------------------

    fn add_folder(&mut self) {
        let window = self.window.clone();
        let Some(folder) = pick_folder(&window, &mut |canvas: &mut Canvas<'_>| self.paint(canvas), "/Home") else {
            return;
        };
        if !self.here.scope.may_choose(&folder) {
            let words = tr("That folder is not backed up: it belongs to the system or to the backups, or what is in it is only there for a while.");
            self.say(words.into());
            return;
        }
        if let Some(outer) = self.folders.iter().find(|outer| is_in(&folder, outer)) {
            let words = tf!("{folder} is in {outer} already. To back up this one alone, remove the other.", folder = folder, outer = outer);
            self.say(words);
            return;
        }
        self.folders.retain(|inner| !is_in(inner, &folder));
        self.folders.push(folder);
        self.said.clear();
        self.mark = self.folders.len() - 1;
        self.keep_in_view();
        self.tell();
    }

    fn take_folders(&mut self) {
        let mut choice = self.here.choice.clone();
        // The usual ones are no choice, and none at all stand for them.
        choice.folders = if self.folders == self.here.scope.paths(&[]) { Vec::new() } else { self.folders.clone() };
        self.go_to(Page::Main);
        self.save(choice);
    }

    // --- The list --------------------------------------------------------------------

    /// Enter, or two clicks: shows what is in a backup, opens a folder, or restores a file.
    pub fn open_line(&mut self) {
        match self.page {
            Page::Main => {
                let name = self.backups().nth(self.mark).copied();
                if let Some(name) = name.filter(|_| !self.is_busy) {
                    self.start(Job::Read(name), Doing::Reading);
                }
            }
            Page::Browse => match self.line() {
                Some(line) if line.is_folder => {
                    let folder = line.path.clone();
                    if let Some(browse) = &mut self.browse {
                        browse.enter(&folder);
                    }
                    (self.mark, self.above) = (0, 0);
                    self.said.clear();
                    self.tell();
                }
                Some(_) => self.restore_marked(),
                None => {}
            },
            Page::Folders | Page::Working => {}
        }
    }

    pub fn go_up(&mut self) {
        if let Some(place) = self.browse.as_mut().and_then(Browse::go_up) {
            (self.mark, self.above) = (place, 0);
            self.keep_in_view();
            self.tell();
        }
    }

    pub fn delete_line(&mut self) {
        match self.page {
            Page::Main if !self.is_busy => {
                let Some(name) = self.backups().nth(self.mark).copied() else {
                    return;
                };
                let text = tf!(
                    "Of the backup of {time} nothing is left then. All others stay complete, and the files on the computer are not touched.",
                    time = words::backup(&name)
                );
                let dialog = Dialog::confirm(tr("Delete this backup?"), &text, &[tr("Delete"), tr("Cancel")]).warning().careful();
                if self.ask(dialog) == 0 {
                    self.start(Job::Delete([name].into()), Doing::Deleting);
                }
            }
            Page::Folders if self.mark < self.folders.len() => {
                self.folders.remove(self.mark);
                self.said.clear();
                self.keep_in_view();
                self.tell();
            }
            _ => {}
        }
    }

    // --- Restoring ---------------------------------------------------------------------

    /// Asks where something is to go. `None` if nowhere, `Some(None)` for the place it had.
    fn ask_where(&mut self, title: &str, text: &str, tick: Option<&str>) -> Option<(Option<String>, bool)> {
        let buttons = [tr("Where it was"), tr("Into a folder..."), tr("Cancel")];
        let mut dialog = Dialog::confirm(title, text, &buttons);
        if let Some(words) = tick {
            dialog = dialog.tick(words, false);
        }
        let window = self.window.clone();
        let answer = dialog.run(&window, &mut |canvas: &mut Canvas<'_>| self.paint(canvas));
        let ticked = dialog.ticked();
        match answer {
            0 => Some((None, ticked)),
            1 => {
                let folder = pick_folder(&window, &mut |canvas: &mut Canvas<'_>| self.paint(canvas), "/Home")?;
                Some((Some(folder), ticked))
            }
            _ => None,
        }
    }

    fn start_restoring(&mut self, wish: Wish, folder: Option<String>) {
        let Some(snapshot) = self.browse.as_ref().map(|browse| browse.snapshot.clone()) else {
            return;
        };
        let name = snapshot.name;
        self.start(Job::Restore { snapshot, wish, folder }, Doing::Restoring(name));
    }

    fn restore_everything(&mut self) {
        let Some(browse) = &self.browse else {
            return;
        };
        let (count, bytes) = browse.snapshot.size();
        let text = tf!(
            "All files of the backup of {time}: {count}, {size}. What was made since stays. If a file is there already with other \
             contents, it is asked about.",
            time = words::backup(&browse.snapshot.name),
            count = count,
            size = sizes::size(bytes)
        );
        let has_settings = browse.snapshot.get(extras::SETTINGS).is_some();
        let tick = has_settings.then(|| tr("The settings as well"));
        if let Some((folder, settings)) = self.ask_where(tr("Restore everything?"), &text, tick) {
            self.start_restoring(Wish::Everything { settings }, folder);
        }
    }

    fn restore_marked(&mut self) {
        let Some(line) = self.line().filter(|line| !line.is_empty).cloned() else {
            return;
        };
        if line.path == extras::PROGRAMS && line.is_extra {
            return self.start_reading_programs();
        }
        let Some(name) = self.browse.as_ref().map(|browse| browse.snapshot.name) else {
            return;
        };
        let time = words::backup(&name);
        if line.is_extra {
            let text = tf!(
                "They get the values that they had on {time}. What the backup says nothing about stays as it is. Passwords are not in it.",
                time = time
            );
            let dialog = Dialog::confirm(tr("Put the settings back?"), &text, &[tr("Put back"), tr("Cancel")]).warning();
            if self.ask(dialog) == 0 {
                self.start_restoring(Wish::Settings, None);
            }
            return;
        }
        let text = if line.is_folder {
            tf!("The folder with everything in it, as it was on {time}. What was made in it since stays.", time = time)
        } else {
            tf!("The file as it was on {time}, {size}.", time = time, size = sizes::size(line.bytes))
        };
        if let Some((folder, _)) = self.ask_where(&tf!("Restore {name}?", name = line.title), &text, None) {
            self.start_restoring(Wish::Thing(line.path), folder);
        }
    }

    /// Shows which programs were installed, and which of them are not there now.
    fn start_reading_programs(&mut self) {
        let Some(snapshot) = self.browse.as_ref().map(|browse| browse.snapshot.clone()) else {
            return;
        };
        self.start(Job::Programs(snapshot), Doing::Reading);
    }

    // --- Work ------------------------------------------------------------------------

    pub fn back_up(&mut self) {
        match self.found.state {
            State::Ready => self.start(Job::BackUp, Doing::BackingUp),
            State::NotChosen => self.press(Stop::Target),
            State::Empty | State::Strange => {
                if let Some(top) = self.found.volume.as_ref().and_then(|volume| volume.path.clone()) {
                    let name = String::from(self.here.name());
                    self.prepare(top, name, false, true, None);
                }
            }
            State::Missing | State::Unusable(_) | State::Failed(_) => {}
        }
    }

    pub fn start(&mut self, job: Job, doing: Doing) {
        self.said.clear();
        // What is on show was read there, wherever the disk is now.
        let store = match (&job, &self.browse) {
            (Job::Restore { .. } | Job::Programs(_), Some(browse)) => browse.store.clone(),
            _ => self.found.store.clone(),
        };
        match Running::start(job, self.here.clone(), store, self.window.poster()) {
            Ok(running) => {
                self.running = Some((running, doing));
                self.kept = (self.mark, self.above);
                self.go_to(Page::Working);
            }
            Err(error) => self.say(tf!("That could not be begun: {why}.", why = shown(&error))),
        }
    }

    /// Asks whether the work is to be stopped, and stops it. Returns whether it does.
    pub fn ask_to_stop(&mut self) -> bool {
        let Some((_, doing)) = &self.running else {
            return false;
        };
        let text = match doing {
            Doing::BackingUp => tr("What was done so far is not lost: the next backup goes on from there. The older ones stay as they are."),
            Doing::Restoring(_) => tr("What was restored so far stays where it is."),
            Doing::Checking | Doing::Deleting | Doing::Reading => tr("The backups stay as they are."),
        };
        let dialog = Dialog::confirm(tr("Stop it?"), text, &[tr("Go on"), tr("Stop|button")]);
        let is_to_stop = self.ask(dialog) == 1;
        // It may have come to its end meanwhile.
        if let Some((running, _)) = self.running.as_ref().filter(|_| is_to_stop) {
            running.stop();
        }
        is_to_stop
    }

    /// Looks how far the work is: whether it has a question, or is over.
    pub fn follow_work(&mut self) {
        if let Some(question) = self.running.as_ref().and_then(|(running, _)| running.question()) {
            let about = |(bytes, time): (u64, Option<Timestamp>)| format!("{}, {}", sizes::size(bytes), sizes::long_date(time));
            let name = path::file_name(&question.path).unwrap_or_default();
            let folder = way_to(path::parent(&question.path)).join(" > ");
            let text = [
                tf!("There is a file with this name in {folder}.", folder = folder),
                tf!("There: {file}", file = about(question.there)),
                tf!("In the backup: {file}", file = about(question.kept)),
            ];
            let answers = [Answer::Replace, Answer::Skip, Answer::KeepBoth, Answer::Stop];
            let buttons = [tr("Replace"), tr("Skip"), tr("Keep both"), tr("Cancel")];
            let first = if several::may_lose_newer(question.there.1, question.kept.1) { Answer::KeepBoth } else { Answer::Replace };
            let first = answers.iter().position(|answer| *answer == first).unwrap_or(0);
            let mut dialog = Dialog::confirm(name, &text.join("\n"), &buttons)
                .warning()
                .tick(tr("For all that follow"), false)
                .beginning_with(first);
            let window = self.window.clone();
            let answer = dialog.run(&window, &mut |canvas: &mut Canvas<'_>| self.paint(canvas));
            if let Some((running, _)) = &self.running {
                running.answer(answers[answer.min(3)], dialog.ticked());
            }
        }
        if let Some((running, doing)) = self.running.take_if(|(running, _)| running.is_over()) {
            let store = String::from(running.store());
            let (outcome, here) = running.end();
            self.here = here;
            self.is_over(outcome, doing, store);
        }
    }

    /// Something is done, with the backups in the folder `store`.
    fn is_over(&mut self, outcome: Outcome, doing: Doing, store: String) {
        // The list is right at once, and not only when the disk was looked at.
        match &outcome {
            Outcome::BackedUp(Ok(backed_up)) => self.found.backups.push(backed_up.done.name),
            Outcome::Deleted(Ok(removed)) => self.found.backups.retain(|name| !removed.names.contains(name)),
            _ => {}
        }
        let is_restoring = matches!(doing, Doing::Restoring(_)) || matches!(outcome, Outcome::Programs(_));
        self.go_to(if is_restoring && self.browse.is_some() { Page::Browse } else { Page::Main });
        // A new backup is the first one, and it is the one that somebody may want to see.
        if doing != Doing::BackingUp {
            (self.mark, self.above) = self.kept;
            self.keep_in_view();
        }
        // A question may come next, and what is behind it stays as it is until it is answered.
        // The first answer can be of a look that had begun before.
        self.look();
        self.take_look(SOON_MS);
        self.take_look(SOON_MS);
        let told = match outcome {
            Outcome::NotBegun => return self.say(words::not_begun().into()),
            Outcome::Read(Ok(snapshot)) => {
                if !snapshot.whole {
                    let text = tr("Its list is damaged. What can still be read of it is shown, and can be restored.");
                    self.ask(Dialog::message(tr("This backup is damaged"), text).warning());
                }
                self.browse = Some(Browse::new(snapshot, store));
                self.go_to(Page::Browse);
                return;
            }
            Outcome::Programs(Ok(programs)) => return self.show_programs(&programs),
            Outcome::Programs(Err(why)) => Told::failed(tr("The list cannot be read"), format!("{}.", shown(&why))),
            Outcome::Read(Err(error)) => Told::failed(tr("The backup cannot be read"), words::error(&error)),
            Outcome::BackedUp(Ok(backed_up)) => words::backed_up(&backed_up),
            Outcome::BackedUp(Err(error)) => Told::failed(tr("The backup was not finished"), words::not_backed_up(&error)),
            Outcome::Deleted(Ok(removed)) => {
                if let Some(other) = removed.held_back_by.first() {
                    let time = words::backup(other);
                    return self.say(tf!(
                        "The backup was deleted. It gives no room as long as the one of {time} is there: its list is damaged, and does not say what it needs.",
                        time = time
                    ));
                }
                let size = sizes::size(removed.bytes);
                return self.say(tf!("The backup was deleted. That gives {size} of room.", size = size));
            }
            Outcome::Deleted(Err(error)) => Told::failed(tr("The backup could not be deleted"), words::error(&error)),
            Outcome::Checked(Err(error)) => Told::failed(tr("The backups were not checked"), words::error(&error)),
            Outcome::Restored { restored, end, settings } => words::restored(&restored, &end, settings.as_ref()),
            Outcome::Checked(Ok(checked)) => {
                let told = words::checked(&checked);
                self.tell_elsewhere(&told);
                // Whatever a file still has the next backup copies anew: what is damaged, and what is missing.
                let has_damage = checked.snapshots.iter().any(|snapshot| !snapshot.damaged.is_empty());
                if !has_damage || self.found.state != State::Ready {
                    self.tell_all(&told);
                } else {
                    let dialog = Dialog::confirm(&told.title, &told.text(), &[tr("Back up now"), tr("Close")]).warning();
                    if self.ask(dialog) == 0 {
                        self.start(Job::MendAndBackUp(checked), Doing::BackingUp);
                    }
                }
                return;
            }
        };
        self.tell_elsewhere(&told);
        if told.is_trouble {
            self.tell_all(&told);
        } else {
            self.say(told.lines.join(" "));
        }
    }

    fn show_programs(&mut self, programs: &[extras::Program]) {
        let there = packages::installed();
        let line = |program: &extras::Program| {
            let is_there = there.iter().any(|other| other.id == program.id);
            if is_there { program.title.clone() } else { tf!("{program}: not installed now", program = program.title) }
        };
        let lines: Vec<String> = programs.iter().map(line).collect();
        let text = if lines.is_empty() { tr("There were none but those of the system.").into() } else { lines.join("\n") };
        self.ask(Dialog::message(tr("Installed programs"), &text));
    }

    /// Whoever works in another window is told that something is over.
    fn tell_elsewhere(&mut self, told: &Told) {
        if self.in_front {
            return;
        }
        let kind = if told.is_trouble { Kind::Warning } else { Kind::Info };
        let text = told.lines.join("\n");
        self.told = notify::show(&Notification { title: &told.title, text: &text, kind, argument: None }).ok();
    }

    /// Whose files can be chosen at all.
    pub fn has_users(&self) -> bool {
        users::has_accounts()
    }
}

/// How often a backup is made, in words.
pub fn how_often(every: Every) -> &'static str {
    match every {
        Every::Day => tr("Every day"),
        Every::Week => tr("Every week"),
        Every::Month => tr("Every month"),
        Every::Never => tr("Only when I start it"),
    }
}
