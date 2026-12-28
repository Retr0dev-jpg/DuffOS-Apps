//! The page *Programs*: what the catalogue has, with a box to search in it. A program is
//! installed with what it needs, or brought up to date, and so are all of them at once.
//!
//! What is to be done is asked in one question that names everything that comes with it.
//! Then the thread does it (`install.rs`), and the page shows how far it is and what came of
//! it in the place of the list.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use alloc::{format, vec};
use core::cmp::Ordering;

use duffos_explorer::several;
use duffos_sdk::catalogue::{self, NoCatalogue, Program, Trouble, Update as Newer, resolve, update_all};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::widgets::{Dialog, Edited, Scrollbar, TextField};
use duffos_sdk::lang::{locale, said, shown, t, tf, tr, tr_name, Name, Plain};
use duffos_sdk::notify::Kind;
use duffos_sdk::packages::{Installed, compare_versions};
use duffos_sdk::permissions::{self, Agreed, Word};
use duffos_sdk::{boot, programs, test_line};

use super::app::{Act, Acts, App, News, Panel, Stock, Tab};
use super::install::{NotInstalled, Order, Outcome};
use super::sentence;
use super::updates::State;
use super::work::{Job, Step, Worker};

/// What stands in the box as long as it is empty.
pub const SEARCH: &str = t!("Search");
/// Lines that the wheel turns the list by.
const WHEEL_ROWS: i32 = 3;
/// A question has room for so many characters about programs that stay as they are.
const MOST_REASONS: usize = 200;

/// How a program of the list stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It is not installed. The bytes that would be fetched.
    New(u64),
    /// The version of the catalogue is installed, or a later one.
    Installed,
    /// This newer version can be had.
    Newer(String),
    /// It is installed, and the catalogue does not have it.
    Gone,
}

/// A program in the list.
pub struct Line {
    pub id: String,
    /// What it is called, in the language in use.
    pub name: String,
    /// The version that is installed, or else the one that can be had.
    pub version: String,
    pub about: String,
    pub standing: Standing,
    pub icon: Icon,
}

impl Line {
    /// Whether what was typed into the box is somewhere in it.
    fn has(&self, wanted: &str) -> bool {
        [&self.name, &self.id, &self.about].iter().any(|text| text.to_lowercase().contains(wanted))
    }

    /// The button that does something for it.
    fn act(&self) -> Option<Act> {
        match self.standing {
            Standing::New(_) => Some(Act::InstallProgram),
            Standing::Newer(_) => Some(Act::UpdateProgram),
            Standing::Installed | Standing::Gone => None,
        }
    }
}

/// What is going on.
pub enum Doing {
    /// Nothing: the list shows.
    Rest,
    /// These are being fetched and installed.
    Works(Arc<Order>),
    /// The user has not yet read what came of it.
    Ended(Outcome),
}

/// What of the page the keyboard is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Search,
    List,
    Buttons,
}

/// The state of the page.
pub struct Programs {
    pub field: TextField,
    /// Every program there is something to say about, in the order of the list.
    all: Vec<Line>,
    /// The places in it of those that show: what was typed is in them.
    pub shown: Vec<usize>,
    /// The marked one, and the first one that is in view, among those that show.
    pub cursor: usize,
    pub top: usize,
    pub bar: Scrollbar,
    pub hover: Option<usize>,
    pub place: Place,
    pub doing: Doing,
}

impl Programs {
    pub fn new() -> Self {
        Self {
            field: TextField::new(tr(SEARCH)).with_icon(Icon::Search),
            all: Vec::new(),
            shown: Vec::new(),
            cursor: 0,
            top: 0,
            bar: Scrollbar::new(true),
            hover: None,
            place: Place::Search,
            doing: Doing::Rest,
        }
    }

    /// The program in a row of the list.
    pub fn line(&self, row: usize) -> Option<&Line> {
        self.all.get(*self.shown.get(row)?)
    }

    pub fn marked(&self) -> Option<&Line> {
        self.line(self.cursor)
    }

    /// Lists the programs that have what was typed in them, with the mark on the one that had
    /// it, if it is still there.
    fn filter(&mut self) {
        let marked = self.marked().map(|line| line.id.clone());
        let wanted = self.field.text().trim().to_lowercase();
        self.shown = (0..self.all.len()).filter(|place| self.all[*place].has(&wanted)).collect();
        let again = self.shown.iter().position(|place| Some(&self.all[*place].id) == marked.as_ref());
        self.cursor = again.unwrap_or(0);
    }

    /// The keyboard is on a button now.
    pub fn leave_the_list(&mut self) {
        self.move_to(Place::Buttons);
    }

    fn move_to(&mut self, place: Place) {
        self.place = place;
        self.field.set_focused(place == Place::Search);
    }

    /// The button of the mouse was let go.
    pub fn let_go(&mut self) {
        self.field.release();
        self.bar.release();
    }

    /// What the keyboard is on while there is a list, for the test scenarios, unless it is a
    /// button.
    pub fn told_keyboard(&self) -> Option<&'static str> {
        match self.place {
            Place::Search => Some("the search box"),
            Place::List => Some("the list"),
            Place::Buttons => None,
        }
    }
}

/// The picture that the program in a file asks for.
fn icon_of(file: &str) -> Option<Icon> {
    let about = programs::about(file).ok()?;
    Icon::from_description(&about.icon).ok()
}

/// How one that is installed stands to the version of the catalogue.
fn standing(installed: Option<&Installed>, program: &Program) -> Standing {
    match installed.map(|installed| compare_versions(&installed.version, &program.version)) {
        None => Standing::New(program.file.bytes),
        Some(Ordering::Less) => Standing::Newer(program.version.clone()),
        Some(_) => Standing::Installed,
    }
}

impl App {
    /// Makes the list anew, of the catalogue and of what is installed: first what has a newer
    /// version, then the others by their names.
    pub fn list_programs(&mut self) {
        let mut all = Vec::new();
        if let Some(catalogue) = self.catalogue() {
            let of = |id: &str| self.installed.iter().find(|installed| installed.id == id);
            for program in catalogue.programs() {
                let installed = of(&program.id);
                all.push(Line {
                    id: program.id.clone(),
                    name: tr_name(&program.name).into(),
                    version: installed.map_or(&program.version, |installed| &installed.version).clone(),
                    about: program.about.clone(),
                    standing: standing(installed, program),
                    icon: installed.and_then(|installed| icon_of(&installed.program)).unwrap_or(Icon::Package),
                });
            }
            let gone = self.installed.iter().filter(|installed| catalogue.get(&installed.id).is_none());
            all.extend(gone.map(|installed| Line {
                id: installed.id.clone(),
                name: tr_name(&installed.name).into(),
                version: installed.version.clone(),
                about: String::new(),
                standing: Standing::Gone,
                icon: icon_of(&installed.program).unwrap_or(Icon::Package),
            }));
        }
        let order = |line: &Line| (!matches!(line.standing, Standing::Newer(_)), line.name.to_lowercase());
        all.sort_by_key(order);
        self.programs.all = all;
        self.programs.filter();
        self.arrange();
        self.stale = true;
    }

    /// Whether the page has its list: there is a catalogue, and nothing else has the room.
    pub fn has_list(&self) -> bool {
        matches!((&self.programs.doing, &self.stock), (Doing::Rest, Stock::Here(_)))
    }

    /// Where the keyboard is at first: in the box, also if that is yet to come.
    pub fn first_focus_of_programs(&mut self) -> Act {
        let first = self.acts_of_programs().iter().next();
        if self.has_list() || first.is_none() {
            self.programs.move_to(Place::Search);
        } else {
            self.programs.leave_the_list();
        }
        first.unwrap_or(Act::Check)
    }

    pub fn acts_of_programs(&self) -> Acts {
        match &self.programs.doing {
            Doing::Works(_) if self.is_too_late() => Acts::default(),
            Doing::Works(_) => Acts::right(vec![Act::Cancel]),
            Doing::Ended(outcome) => {
                let again = outcome.wrong.iter().any(|(_, why)| why.may_go_away()).then_some(Act::TryAgain);
                Acts::right(again.into_iter().chain([Act::Done]).collect())
            }
            Doing::Rest if self.is_updating() => Acts::default(),
            Doing::Rest => match &self.stock {
                Stock::Nowhere | Stock::Asking => Acts::default(),
                Stock::Trouble(NoCatalogue::NoMaker) => Acts::default(),
                Stock::Trouble(_) => Acts::right(vec![Act::Check]),
                Stock::Here(_) => {
                    let is_newer = |line: &Line| matches!(line.standing, Standing::Newer(_));
                    let all = self.programs.all.iter().any(is_newer).then_some(Act::UpdateAll);
                    let marked = self.programs.marked().and_then(Line::act);
                    Acts { left: Some(Act::Check), ..Acts::right(marked.into_iter().chain(all).collect()) }
                }
            },
        }
    }

    // --- What is done ------------------------------------------------------------------

    pub fn press_on_programs(&mut self, act: Act) {
        match act {
            Act::InstallProgram | Act::UpdateProgram => {
                if let Some(id) = self.programs.marked().map(|line| line.id.clone()) {
                    self.install_program(&id);
                }
            }
            Act::Cancel => {
                self.stop();
            }
            Act::TryAgain => {
                if let Doing::Ended(outcome) = core::mem::replace(&mut self.programs.doing, Doing::Rest) {
                    match &outcome.order.wanted {
                        Some(wanted) => self.install_program(wanted),
                        None => self.update_all(),
                    }
                }
                self.focus = self.first_focus();
            }
            Act::Done => {
                self.programs.doing = Doing::Rest;
                self.focus = self.first_focus();
                self.arrange();
            }
            // These are for both pages, or for the other one.
            _ => {}
        }
    }

    /// Asks whether a program is to be installed, with what it needs, and has it done.
    fn install_program(&mut self, id: &str) {
        let Some(catalogue) = self.catalogue() else { return };
        let there = catalogue::installed(&self.installed);
        let programs: Vec<Program> = match resolve(catalogue, &there, &self.runs, id) {
            Ok(items) => items.into_iter().map(|item| item.program.clone()).collect(),
            Err(why) => {
                let name = catalogue.get(id).map_or(id, |program| &program.name);
                let title = tf!("{name} cannot be installed", name = tr_name(name));
                test_line!("update", "cannot install {id}: {why}");
                self.ask(&mut Dialog::message(&title, &format!("{}", shown(&why))).warning());
                return;
            }
        };
        let Some((program, others)) = programs.split_last() else { return };
        let (name, version) = (tr_name(&program.name), &program.version);
        let before = self.installed.iter().find(|installed| installed.id == id);
        let fetched = self.what_is_fetched(&programs);
        let mut text = match before {
            Some(before) => {
                let old = tf!("Version {version} makes room for it, and its settings stay.", version = before.version);
                format!("{old} ")
            }
            None => String::new(),
        };
        text += &match others {
            [] => fetched,
            [other] => {
                let needs = tf!("{name} needs {other}, which is installed with it.", name = name, other = with_version(other));
                format!("{needs} {fetched}")
            }
            others => {
                let needs = tf!("{name} needs {others}, which are installed with it.", name = name, others = some_of(others));
                format!("{needs} {fetched}")
            }
        };
        let (title, action) = match before {
            Some(_) => (tf!("Update {name} to {version}?", name = name, version = version), tr("Update now")),
            None => (tf!("Install {name} {version}?", name = name, version = version), tr("Install")),
        };
        test_line!("update", "asks about {}", told(&programs));
        // A catalogue from before there were such lines says nothing, and the user is asked later.
        let agreed = program.asks.as_deref().map(|asks| permissions::agreed(Some(asks), program.reaches.as_deref(), before));
        if let Some(agreed) = &agreed {
            text += &what_it_may(agreed, before.is_none());
        }
        let mut dialog = Dialog::confirm(&title, &text, &[action, tr("Cancel")]);
        let is_new = before.is_none();
        if is_new {
            // One that takes the place of a version leaves the desktop as the user has it.
            dialog = dialog.tick(tr("Put a shortcut on the desktop"), true);
        }
        let answer = self.ask(&mut dialog);
        let wish = said!("Install {name} {version}", name = Name(&program.name), version = Plain(version));
        if answer == 0 && self.is_allowed(&wish) {
            let on_desktop = is_new && dialog.ticked();
            self.install_these(Order { wanted: Some(id.into()), agreed, on_desktop, programs });
        }
    }

    /// Asks whether every program with a newer version is to have it, and has it done. Those
    /// that have to stay as they are, are named.
    pub fn update_all(&mut self) {
        let Some(catalogue) = self.catalogue() else { return };
        let there = catalogue::installed(&self.installed);
        let (items, stay) = update_all(catalogue, &there, &self.runs);
        let programs: Vec<Program> = items.into_iter().map(|item| item.program.clone()).collect();
        let stay = why_they_stay(&stay);
        if programs.is_empty() {
            if !stay.is_empty() {
                self.ask(&mut Dialog::message(tr("Nothing can be brought up to date"), &stay).warning());
            }
            return;
        }
        let mut text = format!("{}. {}", some_of(&programs), self.what_is_fetched(&programs));
        if !stay.is_empty() {
            text = format!("{text} {stay}");
        }
        let title = match programs.len() {
            1 => tr("Install the newer version?").into(),
            count => tf!("Install {count} newer versions?", count = count),
        };
        test_line!("update", "asks about {}", told(&programs));
        let answer = self.ask(&mut Dialog::confirm(&title, &text, &[tr("Update now"), tr("Cancel")]));
        if answer == 0 && self.is_allowed(&said!("Bring the installed programs up to date")) {
            self.install_these(Order { wanted: None, agreed: None, on_desktop: false, programs });
        }
    }

    /// How much is fetched, and from where, in a sentence.
    fn what_is_fetched(&self, programs: &[Program]) -> String {
        let bytes: u64 = programs.iter().map(|program| program.file.bytes).sum();
        let server = catalogue::source().map(|source| catalogue::server_of(&source)).unwrap_or_default();
        tf!("{size} are fetched from {server}.", size = locale().size(bytes), server = server)
    }

    fn install_these(&mut self, order: Order) {
        // Something else may have been begun behind the question.
        if self.is_updating() || self.installs_programs() {
            return;
        }
        let order = Arc::new(order);
        if self.begin(Job::Install(order.clone())) {
            self.programs.doing = Doing::Works(order);
            self.is_stopping = false;
            self.say_whether_unsaved();
            self.programs.leave_the_list();
            self.focus = Act::Cancel;
        }
    }

    /// The thread is done with an order.
    pub fn programs_installed(&mut self, outcome: Outcome) {
        if !outcome.wrong.is_empty() {
            // The window was to go because the last one was as good as installed.
            self.stay();
        }
        self.is_stopping = false;
        if outcome.is_stopped && outcome.done.is_empty() && outcome.wrong.is_empty() {
            self.programs.doing = Doing::Rest;
        } else {
            let (title, text) = words_of(&outcome);
            let kind = if outcome.wrong.is_empty() { Kind::Info } else { Kind::Warning };
            self.news = Some(News { tab: Tab::Programs, title, text, kind });
            self.programs.doing = Doing::Ended(outcome);
        }
        self.say_whether_unsaved();
        self.read_installed();
        self.focus_again(Tab::Programs);
    }

    // --- What there is to say --------------------------------------------------------------

    /// What stands in the place of the list.
    pub fn panel_of_programs(&self) -> Panel {
        match &self.programs.doing {
            Doing::Works(order) => {
                let far = self.worker().map(Worker::far).unwrap_or_default();
                let heading = match order.chosen() {
                    Some(chosen) => {
                        tf!("Installing {name} {version}", name = tr_name(&chosen.name), version = chosen.version)
                    }
                    None => tr("Bringing the programs up to date").into(),
                };
                let status = match far.step {
                    Some(Step::Fetches) => tf!("Fetching {what}", what = far.what),
                    Some(Step::Installs) => tf!("Installing {what}", what = far.what),
                    _ => tr("It begins...").into(),
                };
                Panel { heading, bar: Some((far.done, far.all)), status: self.status(status), ..Panel::default() }
            }
            Doing::Ended(outcome) => {
                let (heading, text) = words_of(outcome);
                Panel { heading, text, is_warning: !outcome.wrong.is_empty(), ..Panel::default() }
            }
            Doing::Rest => match &self.stock {
                Stock::Nowhere => Panel {
                    heading: tr("There is nowhere yet to fetch programs from").into(),
                    text: tr("DuffOS has no address where it could look for programs. Whoever makes one gives it to you as a file whose name ends with .duff. Open that file in the File Explorer, and the Installer puts the program in its place.").into(),
                    ..Panel::default()
                },
                Stock::Asking => Panel { status: tr("Looking which programs there are...").into(), ..Panel::default() },
                Stock::Trouble(why) => Panel {
                    heading: tr("It cannot be seen which programs there are").into(),
                    is_warning: true,
                    text: format!("{}", shown(why)),
                    ..Panel::default()
                },
                Stock::Here(_) => Panel::default(),
            },
        }
    }

    /// What stands at the bottom while the list cannot be worked with.
    pub fn why_nothing_can_be_begun(&self) -> Option<&'static str> {
        (self.has_list() && self.is_updating()).then(|| match self.state {
            State::Reads(_) => tr("An update of DuffOS is being read just now."),
            _ => tr("DuffOS is being updated just now."),
        })
    }

    // --- What the user does -----------------------------------------------------------------

    pub fn key_on_programs(&mut self, key: KeyEvent) {
        if !self.has_list() {
            self.key(key);
            return;
        }
        let rows = self.programs.shown.len();
        let page = self.visible_rows().max(1);
        let cursor = self.programs.cursor;
        match key.key {
            Key::Tab => self.go_through(key.modifiers.shift),
            Key::Down if self.programs.place != Place::Buttons => self.mark(cursor + 1),
            Key::Up if self.programs.place != Place::Buttons => self.mark(cursor.saturating_sub(1)),
            Key::PageDown => self.mark(cursor + page),
            Key::PageUp => self.mark(cursor.saturating_sub(page)),
            Key::Home if self.programs.place == Place::List => self.mark(0),
            Key::End if self.programs.place == Place::List => self.mark(rows),
            Key::Enter if self.programs.place != Place::Buttons => {
                let act = self.programs.marked().and_then(Line::act);
                if let Some(act) = act.filter(|_| !self.is_updating()) {
                    self.press_now(act);
                }
            }
            Key::Escape if !self.programs.field.is_empty() => {
                self.programs.field.set_text("");
                self.search();
            }
            _ if self.programs.place == Place::Buttons => self.key(key),
            _ => {
                // A letter goes into the box also while the list has the keyboard.
                self.programs.move_to(Place::Search);
                if self.programs.field.key(&key) == Edited::Text {
                    self.search();
                }
            }
        }
        self.stale = true;
    }

    /// The box, the list, and then the buttons one after another.
    fn go_through(&mut self, is_back: bool) {
        let acts: Vec<Act> = self.acts().iter().collect();
        let stops = 2 + acts.len();
        let now = match self.programs.place {
            Place::Search => 0,
            Place::List => 1,
            Place::Buttons => 2 + acts.iter().position(|act| *act == self.focus).unwrap_or(0),
        };
        match (now + if is_back { stops - 1 } else { 1 }) % stops {
            0 => self.programs.move_to(Place::Search),
            1 => self.programs.move_to(Place::List),
            place => {
                self.programs.leave_the_list();
                self.focus = acts[place - 2];
            }
        }
    }

    /// What is in the box is another text.
    fn search(&mut self) {
        self.programs.filter();
        self.programs.top = 0;
        self.keep_in_view();
    }

    /// Marks a program, by its row.
    fn mark(&mut self, row: usize) {
        self.programs.cursor = row.min(self.programs.shown.len().saturating_sub(1));
        self.keep_in_view();
    }

    fn keep_in_view(&mut self) {
        let visible = self.visible_rows().max(1);
        let Programs { cursor, top, .. } = &mut self.programs;
        *top = (*top).clamp((*cursor + 1).saturating_sub(visible), *cursor);
        self.arrange();
        self.stale = true;
    }

    pub fn scroll_programs(&mut self, delta: i32) {
        if self.has_list() {
            let last = self.programs.shown.len().saturating_sub(self.visible_rows());
            let top = self.programs.top as i32 + delta * WHEEL_ROWS;
            self.programs.top = (top.max(0) as usize).min(last);
            self.arrange();
            self.stale = true;
        }
    }

    pub fn mouse_down_on_programs(&mut self, x: i32, y: i32, clicks: u8, extend: bool) {
        if !self.has_list() {
            return;
        }
        self.stale = true;
        if self.programs.field.contains(x, y) {
            self.programs.move_to(Place::Search);
            self.programs.field.press(x, clicks, extend);
        } else if self.programs.bar.contains(x, y) {
            if let Some(top) = self.programs.bar.press(x, y) {
                self.programs.top = top;
                self.arrange();
            }
        } else if let Some(row) = self.row_at(x, y) {
            self.programs.move_to(Place::List);
            self.mark(row);
            if clicks == 2
                && let Some(act) = self.programs.marked().and_then(Line::act).filter(|_| !self.is_updating())
            {
                self.press_now(act);
            }
        }
    }

    pub fn mouse_moves_on_programs(&mut self, x: i32, y: i32) {
        if self.programs.field.is_selecting() {
            self.programs.field.drag(x);
            self.stale = true;
        }
        if let Some(top) = self.programs.bar.drag(x, y) {
            self.programs.top = top;
            self.arrange();
            self.stale = true;
        }
        let hover = self.row_at(x, y);
        self.stale |= hover != self.programs.hover;
        self.programs.hover = hover;
    }

    // --- What the test scenarios are told ----------------------------------------------------

    pub fn told_of_programs(&self) -> String {
        match (&self.programs.doing, &self.stock) {
            (Doing::Works(order), _) => format!("installing {}", told(&order.programs)),
            (Doing::Ended(outcome), _) => {
                let name = |place: usize| format!("{} {}", outcome.order.programs[place].id, outcome.order.programs[place].version);
                let done: Vec<String> = outcome.done.iter().map(|place| name(*place)).collect();
                let wrong: Vec<String> = outcome.wrong.iter().map(|(place, why)| format!("{}: {why}", name(*place))).collect();
                let stopped = if outcome.is_stopped { ", stopped" } else { "" };
                format!("what came of it: installed ({}), not ({}){stopped}", done.join(", "), wrong.join("; "))
            }
            (Doing::Rest, Stock::Nowhere) => "that there is no address of programs".into(),
            (Doing::Rest, Stock::Asking) => "that it looks which programs there are".into(),
            (Doing::Rest, Stock::Trouble(_)) => "why there are no programs".into(),
            (Doing::Rest, Stock::Here(_)) => {
                let lines: Vec<String> = self.programs.shown.iter().map(|place| told_line(&self.programs.all[*place])).collect();
                let marked = self.programs.marked().map_or("nothing", |line| &line.id);
                format!("the programs: {}; marked {marked}", if lines.is_empty() { "none".into() } else { lines.join(", ") })
            }
        }
    }
}

/// A program of the list, for the test scenarios.
fn told_line(line: &Line) -> String {
    let standing = match &line.standing {
        Standing::New(_) => "new".into(),
        Standing::Installed => "installed".into(),
        Standing::Newer(version) => format!("{version} available"),
        Standing::Gone => "not in the catalogue".into(),
    };
    format!("{} {} ({standing})", line.id, line.version)
}

/// Programs of an order, for the test scenarios.
fn told(programs: &[Program]) -> String {
    let names: Vec<String> = programs.iter().map(|program| format!("{} {}", program.id, program.version)).collect();
    names.join(", ")
}

/// The name with the version, in the language in use.
fn with_version(program: &Program) -> String {
    format!("{} {}", tr_name(&program.name), program.version)
}

/// The names of several programs in a question. Of many some are counted and not named, for the
/// buttons below the question have to stay in the window.
fn some_of(programs: &[Program]) -> String {
    let names: Vec<String> = programs.iter().map(with_version).collect();
    several::listed(&names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// What the user agrees to when he installs a program, in paragraphs of their own below the question. All of it is
/// there, however much it is: the text can be scrolled.
fn what_it_may(agreed: &Agreed, is_new: bool) -> String {
    let words: Vec<&str> = agreed.new.words().map(|word| tr(word.shown())).collect();
    let servers: Vec<String> = agreed.new_servers.shown().collect();
    test_line!("update", "it may then: {}; servers: {}", agreed.new, servers.join(", "));
    let mut text = String::new();
    let mut add = |paragraph: &str| text += &format!("\n\n{paragraph}");
    if !words.is_empty() {
        let words = words.join(", ");
        add(&match is_new {
            true => tf!("This program will be able to: {words}.", words = words),
            false => tf!("This version asks for more than the installed one: {words}.", words = words),
        });
    }
    if !servers.is_empty() {
        // Each in a line of its own: a name can be longer than half a line.
        let above = match is_new {
            true => tr("It uses these servers, and you are asked about any other one:"),
            false => tr("It uses these servers as well, which are new:"),
        };
        add(&format!("{above}\n{}", servers.join("\n")));
    } else if agreed.new.has(Word::Network) {
        add(tr("You are asked about each server."));
    }
    text
}

/// Why programs with a newer version stay as they are. Of many some are counted here as well.
fn why_they_stay(stay: &[(Newer<'_>, Trouble)]) -> String {
    let mut text = String::new();
    for (index, (_, why)) in stay.iter().enumerate() {
        let why = format!("{}", shown(why));
        if index > 0 && text.chars().count() + why.chars().count() > MOST_REASONS {
            return match stay.len() - index {
                1 => format!("{text} {}", tr("Another program stays as it is too.")),
                count => format!("{text} {}", tf!("{count} other programs stay as they are too.", count = count)),
            };
        }
        if index > 0 {
            text.push(' ');
        }
        text += &why;
    }
    text
}

/// What came of an order: a heading, and what there is to say about it.
fn words_of(outcome: &Outcome) -> (String, String) {
    let Outcome { order, done, wrong, .. } = outcome;
    let name = |place: &usize| with_version(&order.programs[*place]);
    let names = |places: &[usize]| places.iter().map(name).collect::<Vec<_>>().join(", ");
    let is_in_the_menu = || {
        // The Menu of safe mode has the programs of the system alone.
        if boot::info().is_ok_and(|info| info.safe) {
            tr("Safe mode does not show it in the Menu.")
        } else if outcome.is_on_desktop {
            tr("It is in the Menu and on the desktop now.")
        } else {
            tr("It is in the Menu now.")
        }
    };
    let what_was_done = match done.as_slice() {
        [] => tr("Nothing was changed.").into(),
        done => tf!("Installed: {names}.", names = names(done)),
    };
    match (wrong.as_slice(), order.chosen()) {
        ([], Some(chosen)) if !outcome.is_stopped => {
            let others = done.iter().copied().filter(|place| order.programs[*place].id != chosen.id).collect::<Vec<_>>();
            let heading = tf!("{name} {version} is installed", name = tr_name(&chosen.name), version = chosen.version);
            let text = if others.is_empty() {
                is_in_the_menu().into()
            } else {
                format!("{} {}", is_in_the_menu(), tf!("With it came {names}.", names = names(&others)))
            };
            (heading, text)
        }
        ([], None) if !outcome.is_stopped => (tr("The programs are up to date").into(), what_was_done),
        ([], _) => (tr("It was stopped").into(), what_was_done),
        ([(place, why)], Some(chosen)) => {
            let heading = tf!("{name} {version} was not installed", name = tr_name(&chosen.name), version = chosen.version);
            let mut text = sentence(why);
            // Where it is not the chosen one, that has to be said.
            if order.programs[*place].id != chosen.id {
                text = format!("{}: {text}", name(place));
            }
            // This one says itself that nothing was changed.
            if done.is_empty() && matches!(why, NotInstalled::Broken(_)) {
                return (heading, text);
            }
            (heading, format!("{text} {what_was_done}"))
        }
        (wrong, _) => {
            let heading = match wrong {
                [(place, _)] => tf!("{name} was not installed", name = name(place)),
                _ => tf!("{count} programs were not installed", count = wrong.len()),
            };
            let whys: Vec<String> = wrong.iter().map(|(place, why)| format!("{}: {}", name(place), sentence(why))).collect();
            (heading, format!("{} {what_was_done}", whys.join(" ")))
        }
    }
}
