//! The window with its two pages, *Updates* (`updates.rs`) and *Programs* (`programs.rs`),
//! and what they share: the threads that do the work, what the catalogue has, what is
//! installed, and what the user is told when another window is in front.
//!
//! One thing is done at a time, on either page. While it is under way the other page can be
//! looked at, and says why nothing can be begun there.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::catalogue::{self, Catalogue, NoCatalogue, SystemVersion, Update as Newer, date_text};
use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::files::path;
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::widgets::Dialog;
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Say, said, t, tf, tr};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::packages::{self, Installed};
use duffos_sdk::programs::types;
use duffos_sdk::registry::{self, Value, updates};
use duffos_sdk::update::ENDING;
use duffos_sdk::{Error, env, rights, system, test_line, time};

use super::programs::{Doing, Place, Programs, SEARCH};
use super::updates::{Seen, State, is_on_trial, name_of};
use super::work::{Answer, END_MS, END_OF_FETCHING_MS, Job, Step, Worker};
use super::{PROGRAMS, UPDATES, fetch};

/// When the window comes to the front, it looks again at the versions if the last time was
/// so long ago: the Command Prompt can take an update as well.
const OLD_MS: u64 = 3000;
/// The same for the catalogue, which is on a server.
const OLD_CATALOGUE_MS: u64 = 60 * 60 * 1000;

/// The two pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Updates,
    Programs,
}

impl Tab {
    pub const ALL: [Tab; 2] = [Tab::Updates, Tab::Programs];

    /// What it is called, in English.
    pub fn label(self) -> &'static str {
        match self {
            Tab::Updates => t!("Updates"),
            Tab::Programs => t!("Programs"),
        }
    }

    /// What it is for, in the language in use.
    pub fn about(self) -> &'static str {
        match self {
            Tab::Updates => tr("New versions of DuffOS, and the way back"),
            Tab::Programs => tr("Programs from the network, and newer versions"),
        }
    }

    /// The word that somebody names the page with who starts the program.
    fn word(self) -> &'static str {
        match self {
            Tab::Updates => UPDATES,
            Tab::Programs => PROGRAMS,
        }
    }

    pub fn named(word: &str) -> Option<Self> {
        Tab::ALL.into_iter().find(|tab| tab.word() == word)
    }

    pub fn other(self) -> Self {
        match self {
            Tab::Updates => Tab::Programs,
            Tab::Programs => Tab::Updates,
        }
    }
}

/// What can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Has the version before used again.
    GoBack,
    /// Does not go back after all.
    Keep,
    /// Brings every installed program up to date.
    UpdateAll,
    /// Whether the computer looks for new versions once a day: a box to tick.
    Daily,
    /// Takes an update from a file.
    FromFile,
    /// Asks for the catalogue again.
    Check,
    Restart,
    /// Closes the window: the next start comes sooner or later.
    Later,
    /// Takes the update that was read.
    Install,
    /// Fetches the newer system that the catalogue has, and takes it.
    InstallSystem,
    /// Installs the marked program.
    InstallProgram,
    /// Brings the marked program up to date.
    UpdateProgram,
    Cancel,
    TryAgain,
    /// The user has read what came of it.
    Done,
}

impl Act {
    /// The words on the button, in English.
    pub fn label(self) -> &'static str {
        match self {
            Act::GoBack => t!("Go back..."),
            Act::Keep => t!("Keep this version"),
            Act::UpdateAll => t!("Update all"),
            Act::Daily => t!("Look for new versions once a day"),
            Act::FromFile => t!("From a file..."),
            Act::Check => t!("Check now"),
            Act::Restart => t!("Restart now"),
            Act::Later => t!("Later"),
            Act::Install | Act::InstallSystem | Act::InstallProgram => t!("Install"),
            Act::UpdateProgram => t!("Update now"),
            Act::Cancel => t!("Cancel"),
            Act::TryAgain => t!("Try again"),
            Act::Done => t!("OK"),
        }
    }
}

/// The buttons there are, in the order in which the keyboard goes through them.
#[derive(Default)]
pub struct Acts {
    /// Beside the lines at the top, each of them with a button at most.
    pub rows: Vec<Act>,
    /// The box to tick, above the buttons at the bottom.
    pub tick: Option<Act>,
    /// At the bottom, on the left.
    pub left: Option<Act>,
    /// At the bottom, on the right. The first one is what one has come for.
    pub right: Vec<Act>,
}

impl Acts {
    /// The buttons at the bottom on the right alone.
    pub fn right(acts: Vec<Act>) -> Self {
        Self { right: acts, ..Self::default() }
    }

    pub fn iter(&self) -> impl Iterator<Item = Act> + '_ {
        self.rows.iter().copied().chain(self.tick).chain(self.left).chain(self.right.iter().copied())
    }
}

/// What stands on a page in place of its list or its lines.
#[derive(Default)]
pub struct Panel {
    pub heading: String,
    /// The heading is about something that went wrong.
    pub is_warning: bool,
    /// What there is to know about an update.
    pub facts: Vec<Fact>,
    /// What there is to say, in whole sentences.
    pub text: String,
    /// The text is about something that cannot be undone.
    pub text_warns: bool,
    /// How much is done, of how much.
    pub bar: Option<(u64, u64)>,
    /// What is being done just now.
    pub status: String,
}

/// Something that is known of an update.
pub struct Fact {
    /// What it is called.
    pub name: &'static str,
    pub value: String,
    /// It is something to rely on, and has a shield in front of it.
    pub is_sure: bool,
}

/// What came of the work, for somebody who does not see the page it was done on.
pub struct News {
    pub tab: Tab,
    pub title: String,
    pub text: String,
    pub kind: Kind,
}

/// What is known of the catalogue.
pub enum Stock {
    /// There is no address that one could be asked from.
    Nowhere,
    /// The server is being asked.
    Asking,
    Here(Catalogue),
    /// There is none, for this reason.
    Trouble(NoCatalogue),
}

pub struct App {
    pub window: Rc<Window>,
    /// The size of the window.
    pub size: (i32, i32),
    pub tab: Tab,
    /// The thread that does the work. There is none before there was any.
    worker: Option<Worker>,
    /// The thread that asks for the catalogue. There is none while there is no address.
    asker: Option<Worker>,
    /// The version that runs.
    pub runs: String,
    pub stock: Stock,
    /// When the catalogue was asked for.
    asked: u64,
    /// The computer looks for new versions once a day.
    pub daily: bool,
    /// The programs that were installed from packages.
    pub installed: Vec<Installed>,
    /// The page *Updates*: the versions, and what is going on.
    pub seen: Seen,
    /// It is only what everybody may know. Whether an update waits is not among that, nor
    /// whether somebody has gone back: an administrator has to allow a look at it.
    pub is_glimpse: bool,
    /// The button of that page that the user has pressed, for as soon as all is known.
    wants: Option<Act>,
    pub state: State,
    /// The page *Programs*.
    pub programs: Programs,
    /// The work was to stop, and has not yet.
    pub is_stopping: bool,
    /// A file that is to be read as soon as the one before has let go.
    pub next_file: Option<String>,
    /// The file of an update that was fetched, for as long as it is of use.
    pub fetched: Option<String>,
    /// When the versions were looked at, and when that is to be done again.
    looked: u64,
    pub look_again: Option<u64>,
    /// The version that runs had not shown yet that it works when they were looked at.
    pub was_on_trial: bool,
    /// The button the keyboard is on, the one under the pointer, and the one the mouse went
    /// down on.
    pub focus: Act,
    pub hover: Option<Act>,
    pub pressed: Option<Act>,
    /// The name of a page under the pointer.
    pub hover_tab: Option<Tab>,
    is_in_front: bool,
    /// Whether what is carried over the window would be taken.
    pub takes: Option<bool>,
    pub news: Option<News>,
    /// The number of the notification that said so, and the page it is about.
    notified: Option<(u32, Tab)>,
    /// The window goes as soon as the work has stopped.
    pub closes: bool,
    pub ended: bool,
    pub stale: bool,
    /// What the test scenarios were told last.
    pub told: [String; 4],
}

/// Shows the window until the user closes it. `wish` is what the program was started with: a
/// page, or an update that is to be taken.
pub fn run(window: Rc<Window>, wish: Option<&str>) {
    let (width, height) = window.size();
    let mut app = App {
        window,
        size: (width as i32, height as i32),
        tab: Tab::Updates,
        worker: None,
        asker: None,
        runs: system::version(),
        stock: Stock::Nowhere,
        asked: 0,
        daily: registry::read_yes_no(updates::CHECK).unwrap_or(false),
        installed: packages::installed(),
        seen: Seen::Nothing,
        is_glimpse: false,
        wants: None,
        state: State::Rest,
        programs: Programs::new(),
        is_stopping: false,
        next_file: None,
        fetched: None,
        looked: 0,
        look_again: None,
        was_on_trial: false,
        focus: Act::Check,
        hover: None,
        pressed: None,
        hover_tab: None,
        is_in_front: true,
        takes: None,
        news: None,
        notified: None,
        closes: false,
        ended: false,
        stale: true,
        told: Default::default(),
    };
    app.look();
    app.check();
    app.list_programs();
    if let Some(wish) = wish {
        app.wants(&env::folder(), wish);
    }
    while !app.ended {
        app.refresh();
        // What has happened to the window up to now is read first: then it is known whether
        // the user sees it.
        let event = match app.window.poll_event() {
            Some(event) => Some(event),
            None => {
                app.tell_news();
                app.wait()
            }
        };
        if let Some(event) = event {
            app.handle(event);
        }
        app.take_answers();
        app.press_what_was_wanted();
        if app.next_look().is_some_and(|at| at <= time::uptime_ms()) {
            app.look_if_the_trial_is_over();
        }
    }
    app.take_news_back();
    // First it is told to stop, and then it is looked what it is at: a file that is being
    // fetched after that is not followed by an installation.
    app.stop();
    let patience = if app.is_fetching() { END_OF_FETCHING_MS } else { END_MS };
    if let Some(worker) = app.worker.take() {
        worker.end(patience);
    }
    // Whoever asks for the catalogue has nothing to put in order, and may be waiting for a
    // server that does not answer: that ends with the program.
    fetch::clear();
}

impl App {
    // --- The work ---------------------------------------------------------------------

    /// Has the thread do something. Without one there is a reason to show.
    pub fn begin(&mut self, job: Job) -> bool {
        self.stale = true;
        begin(&mut self.worker, &self.window, job).inspect_err(|error| self.seen = Seen::without_a_thread(*error)).is_ok()
    }

    /// Whether the work was told to stop: nothing more can be said to it.
    pub fn is_stopping(&self) -> bool {
        self.is_stopping
    }

    pub fn is_at_work(&self) -> bool {
        self.worker.as_ref().is_some_and(Worker::is_at_work)
    }

    pub fn worker(&self) -> Option<&Worker> {
        self.worker.as_ref()
    }

    /// Whether programs are being installed.
    pub fn installs_programs(&self) -> bool {
        matches!(self.programs.doing, Doing::Works(_))
    }

    /// Whether there is work under way on the page *Updates*.
    pub fn is_updating(&self) -> bool {
        !matches!(self.state, State::Rest | State::Asks(..) | State::Wrong(_))
    }

    /// Looks which versions there are.
    pub fn look(&mut self) {
        (self.look_again, self.looked, self.was_on_trial) = (None, time::uptime_ms(), is_on_trial());
        self.begin(Job::Look);
    }

    /// Looks again, now that an administrator has allowed it, and then does what the user has
    /// pressed on the page *Updates*.
    pub fn look_and_press(&mut self, act: Act) {
        self.wants = Some(act);
        self.look();
    }

    fn press_what_was_wanted(&mut self) {
        if self.is_glimpse || self.is_at_work() {
            return;
        }
        // It can be that somebody has done that already, and then there is another button.
        if let Some(act) = self.wants.take()
            && self.acts_of_updates().iter().any(|there| there == act)
        {
            self.press_on_updates(act);
        }
    }

    /// Has the work stop. `false` if it is too late for that.
    pub fn stop(&mut self) -> bool {
        let stops = self.worker.as_ref().is_some_and(Worker::stop);
        self.is_stopping |= stops;
        self.stale = true;
        stops
    }

    /// Whether the work is as good as done, so that it cannot be stopped any more.
    pub fn is_too_late(&self) -> bool {
        self.worker.as_ref().is_some_and(Worker::is_too_late)
    }

    /// Asks for the catalogue, if there is an address of one and nobody is asking.
    pub fn check(&mut self) {
        if catalogue::source().is_none() {
            self.stock = Stock::Nowhere;
        } else if !matches!(self.stock, Stock::Asking) {
            self.asked = time::uptime_ms();
            self.stock = match begin(&mut self.asker, &self.window, Job::Ask) {
                Ok(()) => Stock::Asking,
                Err(error) => {
                    let why = duffos_sdk::web::FetchError::Taker(duffos_sdk::lang::Said::of(&error));
                    Stock::Trouble(NoCatalogue::NotFetched(why))
                }
            };
        }
        self.stale = true;
    }

    /// Reads again what is installed, and lists the programs anew.
    pub fn read_installed(&mut self) {
        self.installed = packages::installed();
        self.list_programs();
    }

    pub fn catalogue(&self) -> Option<&Catalogue> {
        match &self.stock {
            Stock::Here(catalogue) => Some(catalogue),
            _ => None,
        }
    }

    /// The newer system that the catalogue has. Not the one that waits for the next start.
    pub fn newer_system(&self) -> Option<&SystemVersion> {
        let waiting = match &self.seen {
            Seen::Versions(versions) => versions.waiting.as_deref(),
            _ => None,
        };
        self.catalogue()?.newer_system(&self.runs).filter(|system| Some(system.version.as_str()) != waiting)
    }

    /// Whether the one in front of the computer may do that, and wants to. On a computer with
    /// accounts an administrator is asked, once: his yes holds until the window goes.
    pub fn is_allowed(&mut self, wish: &dyn Say) -> bool {
        let answer = rights::as_administrator(wish);
        self.stale = true;
        let Err(error) = answer else { return true };
        test_line!("update", "not as administrator: {}", error.message());
        // Whoever has left the question knows why nothing happens.
        if error != Error::Cancelled {
            let title = tr("No administrator could be asked");
            self.ask(&mut Dialog::message(title, &super::sentence(&error)).warning());
        }
        false
    }

    /// Lets the user answer a question in front of the page.
    pub fn ask(&mut self, dialog: &mut Dialog) -> usize {
        let window = self.window.clone();
        let answer = dialog.run(&window, &mut |canvas| self.paint_behind(canvas));
        self.stale = true;
        answer
    }

    pub fn paint_behind(&mut self, canvas: &mut Canvas<'_>) {
        self.resized();
        self.paint(canvas);
    }

    /// Shows a page.
    pub fn turn_to(&mut self, tab: Tab) {
        if self.tab != tab {
            (self.tab, self.hover, self.pressed, self.stale) = (tab, None, None, true);
            self.take_news_back();
            self.focus = self.first_focus();
            self.arrange();
        }
    }

    /// Where the keyboard is at first.
    pub fn first_focus(&mut self) -> Act {
        match self.tab {
            Tab::Updates => self.first_focus_of_updates(),
            Tab::Programs => self.first_focus_of_programs(),
        }
    }

    /// The buttons of a page are others now. The keyboard stays where it is while the other
    /// page shows.
    pub fn focus_again(&mut self, tab: Tab) {
        if self.tab == tab {
            self.focus = self.first_focus();
        }
    }

    /// The buttons there are.
    pub fn acts(&self) -> Acts {
        match self.tab {
            Tab::Updates => self.acts_of_updates(),
            Tab::Programs => self.acts_of_programs(),
        }
    }

    /// Does what whoever has started the program wants: shows a page, or takes a file, which
    /// is seen from `folder`.
    fn wants(&mut self, folder: &str, wish: &str) {
        match Tab::named(wish) {
            Some(tab) => self.turn_to(tab),
            None if !wish.is_empty() => {
                self.turn_to(Tab::Updates);
                self.open(path::normalize(folder, wish));
            }
            None => {}
        }
    }

    fn press(&mut self, act: Act) {
        test_line!("update", "pressed {}", act.label());
        self.stale = true;
        match act {
            Act::Check => self.check(),
            Act::Daily => self.set_daily(!self.daily),
            Act::Later => self.ended = true,
            Act::UpdateAll => {
                self.turn_to(Tab::Programs);
                self.update_all();
            }
            act => match self.tab {
                Tab::Updates => self.press_on_updates(act),
                Tab::Programs => self.press_on_programs(act),
            },
        }
        // What was pressed may have gone. "Check now" comes again with the answer.
        if act != Act::Check && !self.acts().iter().any(|there| there == self.focus) {
            self.focus = self.first_focus();
        }
    }

    /// Whether the computer is to look once a day by itself.
    fn set_daily(&mut self, daily: bool) {
        if !self.is_allowed(&said!("Change when the computer looks for new versions")) {
            return;
        }
        match registry::write(updates::CHECK, &Value::YesNo(daily)) {
            Ok(_) => self.daily = daily,
            Err(error) => {
                let title = tr("The setting could not be stored");
                self.ask(&mut Dialog::message(title, &super::sentence(&error)).warning());
            }
        }
    }

    /// Before the window goes: what is under way is not left alone without a question.
    fn close(&mut self) {
        let (title, text) = match (&self.state, &self.programs.doing) {
            _ if self.closes => return,
            (State::Writes(_, update), _) => (
                tf!("DuffOS {version} is being written", version = update.update.head.description.version),
                tf!("If you stop it, nothing of it stays, and DuffOS {runs} is used as before.", runs = self.runs),
            ),
            (State::Fetches(version), _) => (
                tf!("DuffOS {version} is being fetched", version = version),
                tf!("If you stop it, nothing of it stays, and DuffOS {runs} is used as before.", runs = self.runs),
            ),
            (_, Doing::Works(_)) => (
                tr("Programs are being installed").into(),
                tr("If you stop it, those that are installed by now stay, and the others are not installed.").into(),
            ),
            _ => {
                self.ended = true;
                return;
            }
        };
        self.window.close_prompting();
        if self.is_stopping || self.is_too_late() {
            // There is nothing left to be asked.
            self.leave();
            return;
        }
        let answer = self.ask(&mut Dialog::confirm(&title, &text, &[tr("Stop"), tr("Go on")]).for_closing());
        // It may have come to its end behind the question, or so far that it cannot be
        // stopped. Then the window stays, and says what the user has got.
        self.take_answers();
        if answer == 0 && self.is_worth_a_question() && self.stop() {
            self.leave();
        } else {
            self.window.close_declined();
        }
    }

    /// The window goes as soon as the work is over, which was told to stop or cannot be
    /// stopped any more. What was only being fetched need not be waited for: it can take long
    /// until a server is given up.
    fn leave(&mut self) {
        (self.closes, self.ended) = (true, self.is_stopping && self.is_fetching());
    }

    /// Whether the work is at a file that is being fetched, and has changed nothing yet.
    fn is_fetching(&self) -> bool {
        // Before the first server has answered there is no step.
        let step = self.worker.as_ref().and_then(|worker| worker.far().step);
        matches!(self.state, State::Fetches(_))
            || self.installs_programs() && matches!(step, None | Some(Step::Fetches))
    }

    /// Whether something is under way that the window does not leave alone when it goes.
    fn is_worth_a_question(&self) -> bool {
        matches!(self.state, State::Writes(..) | State::Fetches(_)) || self.installs_programs()
    }

    /// Tells the system whether closing the window now would leave work undone.
    pub fn say_whether_unsaved(&self) {
        self.window.set_unsaved(self.is_worth_a_question());
    }

    // --- What came of it -----------------------------------------------------------------

    fn take_answers(&mut self) {
        loop {
            let of = |worker: &mut Option<Worker>| worker.as_mut().and_then(Worker::answer);
            let Some(answer) = of(&mut self.worker).or_else(|| of(&mut self.asker)) else { break };
            self.stale = true;
            match answer {
                Answer::Looked(found) => self.found(found, false),
                Answer::Glimpsed(found) => self.found(found, true),
                Answer::Checked(checked) => self.checked(checked),
                Answer::NeedsAdministrator(version) => self.ask_for_the_check(&version),
                Answer::Taken(taken) => self.taken(taken),
                Answer::WentBack(went) => self.went_back(went),
                Answer::Brought(brought) => self.brought(brought),
                Answer::Installed(outcome) => self.programs_installed(outcome),
                Answer::Asked(catalogue) => {
                    self.stock = match catalogue {
                        Ok(catalogue) => Stock::Here(catalogue),
                        Err(NoCatalogue::NoSource) => Stock::Nowhere,
                        Err(why) => Stock::Trouble(why),
                    };
                    self.read_installed();
                    if !self.acts().iter().any(|act| act == self.focus) {
                        self.focus = self.first_focus();
                    }
                }
            }
        }
        if self.closes && !self.is_worth_a_question() {
            self.ended = true;
        }
        if !matches!(self.state, State::Reads(_))
            && let Some(file) = self.next_file.take()
        {
            self.open(file);
        }
    }

    /// The window was to go, but there is something the user has to read first.
    pub fn stay(&mut self) {
        if self.closes && !self.is_stopping {
            self.closes = false;
            self.window.close_declined();
        }
    }

    /// Whether the user sees a page.
    fn is_seen(&self, tab: Tab) -> bool {
        self.is_in_front && self.tab == tab
    }

    /// Tells the user in the corner of the screen what a page says that they do not see. A
    /// click on it brings them there.
    fn tell_news(&mut self) {
        let Some(news) = self.news.take().filter(|news| !self.is_seen(news.tab)) else { return };
        let (title, text, argument) = (&news.title, &news.text, Some(news.tab.word()));
        let shown = notify::show(&Notification { title, text, kind: news.kind, argument });
        if let Err(error) = shown {
            test_line!("update", "no notification: {}", error.message());
        }
        self.notified = shown.ok().map(|number| (number, news.tab));
    }

    /// If the user sees the page now, or is done with the window, the notification has nothing
    /// to say any more. They may have thrown it away before.
    fn take_news_back(&mut self) {
        let Some((number, tab)) = self.notified else { return };
        if self.ended || self.is_seen(tab) {
            self.notified = None;
            let _ = notify::withdraw(number);
        }
    }

    // --- What the user does -----------------------------------------------------------------

    /// When the versions are to be looked at again. Not while something is done: the thread
    /// would take that for the next thing to do, and forget that it was to stop.
    fn next_look(&self) -> Option<u64> {
        self.look_again.filter(|_| !self.is_at_work())
    }

    /// Waits for the next event, or until it is time to look again.
    fn wait(&self) -> Option<WindowEvent> {
        match self.next_look() {
            Some(at) => self.window.next_event_timeout(at.saturating_sub(time::uptime_ms()).max(1)),
            None => Some(self.window.next_event()),
        }
    }

    fn resized(&mut self) {
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        // The words and the colours may be others as well.
        self.programs.field.set_hint(tr(SEARCH));
        self.arrange();
        self.stale = true;
    }

    /// The file that is carried over the window, if it is one that is taken now.
    fn carried(&self) -> Option<String> {
        if self.is_worth_a_question() || matches!(self.state, State::GoesBack(_)) {
            return None;
        }
        match drag::carried()? {
            Carried::Files(files) => match files.as_slice() {
                [file] if types::ending(name_of(file)) == ENDING => Some(file.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// The window has come to the front: what is old on it is looked at again.
    fn came_to_the_front(&mut self) {
        self.take_news_back();
        if self.is_at_work() {
            return;
        }
        let now = time::uptime_ms();
        if matches!(self.state, State::Rest) && now.saturating_sub(self.looked) >= OLD_MS {
            self.look();
            // The Installer may have been at work.
            self.read_installed();
        }
        // Somebody may have set an address meanwhile.
        if matches!(self.stock, Stock::Nowhere) || now.saturating_sub(self.asked) >= OLD_CATALOGUE_MS {
            self.check();
        }
    }

    fn handle(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Close => self.ended = true,
            WindowEvent::CloseRequest => self.close(),
            WindowEvent::Resized => self.resized(),
            // How far the work is, or an answer: that is looked for in any case.
            WindowEvent::Posted(_) => self.stale = true,
            WindowEvent::Focus(is_in_front) => {
                self.is_in_front = is_in_front;
                self.programs.field.set_focused(is_in_front && self.programs.place == Place::Search);
                self.stale = true;
                if is_in_front {
                    self.came_to_the_front();
                }
            }
            WindowEvent::Key(key) if key.pressed => {
                if key.key == Key::Tab && key.modifiers.ctrl {
                    self.turn_to(self.tab.other());
                } else {
                    match self.tab {
                        Tab::Updates => self.key(key),
                        Tab::Programs => self.key_on_programs(key),
                    }
                }
            }
            WindowEvent::MouseMove { x, y } => {
                let (hover, tab) = (self.act_at(x, y), self.tab_at(x, y));
                self.stale |= (hover, tab) != (self.hover, self.hover_tab);
                (self.hover, self.hover_tab) = (hover, tab);
                self.mouse_moves_on_programs(x, y);
            }
            WindowEvent::MouseLeave => {
                (self.hover, self.hover_tab, self.stale) = (None, None, true);
                self.programs.hover = None;
            }
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, clicks, modifiers } => {
                if let Some(tab) = self.tab_at(x, y) {
                    self.turn_to(tab);
                    return;
                }
                self.pressed = self.act_at(x, y);
                if let Some(act) = self.pressed {
                    (self.focus, self.stale) = (act, true);
                    self.programs.leave_the_list();
                } else if self.tab == Tab::Programs {
                    self.mouse_down_on_programs(x, y, clicks, modifiers.shift);
                }
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                self.programs.let_go();
                if let Some(act) = self.pressed.take() {
                    self.stale = true;
                    if self.act_at(x, y) == Some(act) {
                        self.press(act);
                    }
                }
            }
            WindowEvent::Wheel { delta, .. } if self.tab == Tab::Programs => self.scroll_programs(delta),
            WindowEvent::DragOver { .. } => {
                let takes = match self.takes {
                    Some(takes) => takes,
                    None => self.carried().is_some(),
                };
                self.stale |= self.takes != Some(takes);
                self.takes = Some(takes);
                self.window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
            }
            WindowEvent::DragLeave => (self.takes, self.stale) = (None, true),
            WindowEvent::Drop { .. } => {
                (self.takes, self.stale) = (None, true);
                if let Some(file) = self.carried() {
                    self.turn_to(Tab::Updates);
                    self.open(file);
                }
            }
            WindowEvent::Again => {
                if let Some(wish) = self.window.asked() {
                    self.wants(path::ROOT, &wish);
                }
            }
            _ => {}
        }
    }

    /// The keys that go through the buttons and press them.
    pub fn key(&mut self, key: KeyEvent) {
        let acts: Vec<Act> = self.acts().iter().collect();
        let place = acts.iter().position(|act| *act == self.focus);
        let step = |by: usize| place.map_or(0, |place| (place + by) % acts.len());
        match key.key {
            Key::Character('o' | 'O') if key.modifiers.ctrl => {
                if acts.contains(&Act::FromFile) {
                    self.press(Act::FromFile);
                }
            }
            Key::Enter | Key::Character(' ') => {
                if let Some(place) = place {
                    self.press(acts[place]);
                }
            }
            Key::Escape => {
                // What changes nothing. Where there is nothing to be said no to, the key does
                // nothing.
                let no = acts.iter().find(|act| matches!(act, Act::Cancel | Act::Later | Act::Done));
                if let Some(act) = no {
                    self.press(*act);
                }
            }
            Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down if !acts.is_empty() => {
                let is_back = matches!(key.key, Key::Left | Key::Up) || (key.key == Key::Tab && key.modifiers.shift);
                self.focus = acts[step(if is_back { acts.len() - 1 } else { 1 })];
                self.stale = true;
            }
            _ => {}
        }
    }

    /// Presses a button from another part of the page.
    pub fn press_now(&mut self, act: Act) {
        self.press(act);
    }

    // --- What shows ---------------------------------------------------------------------------

    fn refresh(&mut self) {
        if core::mem::take(&mut self.stale) {
            let window = self.window.clone();
            window.draw(|canvas| {
                self.paint(canvas);
                canvas.bounds()
            });
            self.tell_tests();
        }
    }

    /// Says what the window shows, for the test scenarios: in English, whatever the language
    /// is.
    fn tell_tests(&mut self) {
        if !env::is_test() {
            return;
        }
        let buttons: Vec<&str> = self.acts().iter().map(Act::label).collect();
        let keyboard = self.told_keyboard();
        let catalogue = match &self.stock {
            Stock::Nowhere => String::new(),
            Stock::Asking => "catalogue: asked for".into(),
            Stock::Trouble(why) => alloc::format!("catalogue: {why}"),
            Stock::Here(catalogue) => {
                let system = self.newer_system().map_or("nothing newer", |system| &system.version);
                let count = catalogue.programs().len();
                alloc::format!("catalogue: of {}, DuffOS: {system}, programs: {count}", date_text(&catalogue.date))
            }
        };
        let shows = match self.tab {
            Tab::Updates => self.told_of_updates(),
            Tab::Programs => self.told_of_programs(),
        };
        let shows = alloc::format!("shows {shows} [{}], keyboard on {keyboard}", buttons.join(" | "));
        let versions = alloc::format!("versions: {}", self.told_versions());
        for (now, before) in [(versions, 0), (catalogue, 1), (shows, 2)] {
            if self.told[before] != now {
                if !now.is_empty() {
                    test_line!("update", "{now}");
                }
                self.told[before] = now;
            }
        }
    }

    fn told_keyboard(&self) -> &'static str {
        if self.tab == Tab::Programs
            && self.has_list()
            && let Some(told) = self.programs.told_keyboard()
        {
            return told;
        }
        self.acts().iter().find(|act| *act == self.focus).map_or("nothing", Act::label)
    }

    /// The installed programs with a newer version, by what the catalogue has.
    pub fn newer_programs<'a>(&'a self, installed: &'a [(String, String)]) -> Vec<Newer<'a>> {
        self.catalogue().map_or_else(Vec::new, |catalogue| catalogue.updates(installed))
    }
}

/// Has a thread do something, and starts it if there is none yet.
fn begin(worker: &mut Option<Worker>, window: &Window, job: Job) -> Result<(), Error> {
    let worker = match worker {
        Some(worker) => worker,
        None => worker.insert(Worker::start(window.poster())?),
    };
    worker.begin(job);
    Ok(())
}
