//! The page *Updates*: which versions there are, what the next start comes to, and what can
//! be done about it. A new version is taken from a file, and the version before is used
//! again.
//!
//! What the page shows hangs on two things: on the versions there are ([`Seen`]), and on
//! what is going on ([`State`]). [`Page::panel`] and [`Page::acts`] put it into words and
//! buttons whenever it is drawn, for the user may choose another language meanwhile.

use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use alloc::{format, vec};

use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::files::path;
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::widgets::{Dialog, pick_file};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Locale, Moment, Plain, Say, locale, said, shown, t, tf, tr};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::packages::{Maker, PackError};
use duffos_sdk::programs::types;
use duffos_sdk::update::{ENDING, NotEntered, NotTaken, Refusal, Stage, Update, Versions};
use duffos_sdk::{Error, env, rights, system, test_line, time};

use super::work::{Answer, Job, Worker};

/// Where the panel that asks for a file begins.
const FIRST_FOLDER: &str = "/Home";
/// How soon the page looks again at a version whose first start this is: it proves itself
/// some ten seconds after the desktop was there.
const TRIAL_MS: u64 = 2000;
/// The same if somebody else was at the partition the computer starts from.
const IN_USE_MS: u64 = 3000;
/// When the window comes to the front, it looks again if the last time was so long ago:
/// the Command Prompt can take an update as well.
const OLD_MS: u64 = 3000;

/// What can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Has the version before used again.
    GoBack,
    /// Does not go back after all.
    Keep,
    /// Takes an update from a file.
    FromFile,
    Restart,
    /// Closes the window: the next start comes sooner or later.
    Later,
    Install,
    Cancel,
    TryAgain,
    /// The user has read what went wrong.
    Done,
}

impl Act {
    /// The words on the button, in English.
    pub fn label(self) -> &'static str {
        match self {
            Act::GoBack => t!("Go back..."),
            Act::Keep => t!("Keep this version"),
            Act::FromFile => t!("From a file..."),
            Act::Restart => t!("Restart now"),
            Act::Later => t!("Later"),
            Act::Install => t!("Install"),
            Act::Cancel => t!("Cancel"),
            Act::TryAgain => t!("Try again"),
            Act::Done => t!("OK"),
        }
    }
}

/// The buttons there are, in the order in which the keyboard goes through them.
#[derive(Default)]
pub struct Acts {
    /// Beside the line about the version before.
    pub row: Option<Act>,
    /// At the bottom, on the left.
    pub left: Option<Act>,
    /// At the bottom, on the right. The first one is what one has come for.
    pub right: Vec<Act>,
}

impl Acts {
    fn iter(&self) -> impl Iterator<Item = Act> + '_ {
        self.row.into_iter().chain(self.left).chain(self.right.iter().copied())
    }
}

/// What is known of the versions.
enum Seen {
    /// Nobody has looked yet.
    Nothing,
    Versions(Versions),
    /// The system runs from an image: there is one version, and no update.
    Image,
    /// They cannot be looked at, for this reason.
    Trouble(NotEntered),
}

/// What is going on.
enum State {
    /// Nothing: there is something to say about the versions.
    Rest,
    /// The file is being read.
    Reads(String),
    /// The update in the file can be taken, if the user wants it.
    Asks(String, Arc<Update>),
    /// It is being taken.
    Writes(String, Arc<Update>),
    /// The version before is entered as the one that is used.
    GoesBack(String),
    Wrong(Wrong),
}

/// Something that did not work.
struct Wrong {
    what: What,
    why: Why,
    /// The file to try again with.
    file: Option<String>,
}

enum What {
    /// The file with this name was not taken.
    Refused(String),
    /// This version was not installed.
    NotInstalled(String),
    /// This version is not used again.
    NotBack(String),
}

enum Why {
    NotTaken(NotTaken),
    NotEntered(NotEntered),
}

impl Why {
    fn words(&self) -> &dyn Say {
        match self {
            Why::NotTaken(why) => why,
            Why::NotEntered(why) => why,
        }
    }
}

/// What stands below the versions.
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

/// What came of the work, for somebody who does not see the window.
struct News {
    title: String,
    text: String,
    kind: Kind,
}

pub struct Page {
    window: Rc<Window>,
    /// The size of the window.
    pub size: (i32, i32),
    /// The thread that does the work. There is none if it could not be started.
    worker: Option<Worker>,
    /// The version that runs.
    runs: String,
    seen: Seen,
    /// It is only what everybody may know. Whether an update waits is not among that, nor
    /// whether somebody has gone back: an administrator has to allow a look at it.
    is_glimpse: bool,
    /// The user wants to go back, and is asked as soon as all is known.
    wants_back: bool,
    state: State,
    /// The work was to stop, and has not yet.
    is_stopping: bool,
    /// A file that is to be read as soon as the one before has let go.
    next_file: Option<String>,
    /// When the versions were looked at, and when that is to be done again.
    looked: u64,
    look_again: Option<u64>,
    /// The button the keyboard is on, the one under the pointer, and the one the mouse went
    /// down on.
    pub focus: Act,
    pub hover: Option<Act>,
    pub pressed: Option<Act>,
    is_in_front: bool,
    /// Whether what is carried over the window would be taken.
    pub takes: Option<bool>,
    news: Option<News>,
    /// The number of the notification that said so.
    notified: Option<u32>,
    /// The window goes as soon as the work has stopped.
    closes: bool,
    ended: bool,
    stale: bool,
    /// What the test scenarios were told last.
    told: [String; 2],
}

/// Shows the page in `window` until the user closes it. `file` is an update that is to be
/// taken.
pub fn run(window: Rc<Window>, file: Option<String>) {
    let (width, height) = window.size();
    let mut page = Page {
        window,
        size: (width as i32, height as i32),
        worker: None,
        runs: system::version(),
        seen: Seen::Nothing,
        is_glimpse: false,
        wants_back: false,
        state: State::Rest,
        is_stopping: false,
        next_file: None,
        looked: 0,
        look_again: None,
        focus: Act::FromFile,
        hover: None,
        pressed: None,
        is_in_front: true,
        takes: None,
        news: None,
        notified: None,
        closes: false,
        ended: false,
        stale: true,
        told: Default::default(),
    };
    page.look();
    if let Some(file) = file {
        page.open(file);
    }
    while !page.ended {
        page.refresh();
        // What has happened to the window up to now is read first: then it is known whether
        // the user sees it.
        let event = match page.window.poll_event() {
            Some(event) => Some(event),
            None => {
                page.tell_news();
                page.wait()
            }
        };
        if let Some(event) = event {
            page.handle(event);
        }
        page.take_answers();
        if !page.is_glimpse && !page.is_at_work() && core::mem::take(&mut page.wants_back) {
            // It can be that somebody has gone back already, and then there is another button.
            if page.acts().row == Some(Act::GoBack) {
                page.go_back();
            }
        }
        if page.next_look().is_some_and(|at| at <= time::uptime_ms()) {
            page.look();
        }
    }
    page.take_news_back();
    if let Some(worker) = page.worker.take() {
        worker.end();
    }
}

/// A reason as a sentence of its own: with a capital letter in front and a full stop behind.
fn sentence(why: &dyn Say) -> String {
    let words = shown(why).to_string();
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), letters.as_str()),
        None => String::new(),
    }
}

/// The last name of a path.
fn name_of(path: &str) -> &str {
    path::file_name(path).unwrap_or(path)
}

/// A day that is written like `2027-01-15`, in the language in use.
fn day(date: &str, locale: &Locale) -> String {
    let mut parts = date.split('-').map(str::parse::<u16>);
    let mut part = || parts.next()?.ok();
    match (part(), part(), part()) {
        (Some(year), Some(month), Some(day)) => {
            locale.date_long(&Moment { year, month: month as u8, day: day as u8, hour: 0, minute: 0 })
        }
        // It was looked at when the file was read.
        _ => date.into(),
    }
}

impl Page {
    // --- What is done ------------------------------------------------------------------

    /// Has the thread do something. Without one there is a reason to show.
    fn begin(&mut self, job: Job) -> bool {
        if self.worker.is_none() {
            match Worker::start(self.window.poster()) {
                Ok(worker) => self.worker = Some(worker),
                Err(error) => {
                    (self.seen, self.state) = (Seen::Trouble(NotEntered::System(error)), State::Rest);
                    self.stale = true;
                    return false;
                }
            }
        }
        if let Some(worker) = &mut self.worker {
            worker.begin(job);
        }
        self.stale = true;
        true
    }

    /// Whether the work was told to stop: nothing more can be said to it.
    pub fn is_stopping(&self) -> bool {
        self.is_stopping
    }

    fn is_at_work(&self) -> bool {
        self.worker.as_ref().is_some_and(Worker::is_at_work)
    }

    /// Looks which versions there are.
    fn look(&mut self) {
        (self.look_again, self.looked) = (None, time::uptime_ms());
        self.begin(Job::Look);
    }

    /// Reads the update in a file. While one is being written, or the version before is
    /// entered, no other one is read.
    fn open(&mut self, file: String) {
        match self.state {
            State::Writes(..) | State::GoesBack(_) => test_line!("update", "is at work, and leaves {file} alone"),
            State::Reads(_) => {
                self.next_file = Some(file);
                self.stop();
            }
            State::Rest | State::Asks(..) | State::Wrong(_) => {
                test_line!("update", "opens {file}");
                if self.begin(Job::Check(file.clone())) {
                    self.change(State::Reads(file));
                }
            }
        }
    }

    /// Goes on to something else, with the keyboard where most will want it.
    fn change(&mut self, state: State) {
        (self.state, self.is_stopping, self.stale) = (state, false, true);
        // A window that is closed now would leave the work undone.
        self.window.set_unsaved(matches!(self.state, State::Writes(..)));
        self.focus = self.first_focus();
    }

    /// Where the keyboard is at first.
    fn first_focus(&self) -> Act {
        let acts = self.acts();
        let careful = match &self.state {
            State::Asks(_, update) => update.gives_up.is_some(),
            // A key that is pressed a moment too late is not to restart the computer.
            State::Rest => true,
            _ => false,
        };
        let on_the_right = if careful { acts.right.last() } else { acts.right.first() };
        on_the_right.copied().or(acts.left).or(acts.row).unwrap_or(Act::FromFile)
    }

    /// Has the work stop. `false` if it is too late for that.
    fn stop(&mut self) -> bool {
        self.is_stopping = self.worker.as_ref().is_some_and(Worker::stop);
        self.stale = true;
        self.is_stopping
    }

    /// Whether the update is as good as taken: nothing can stop it any more.
    fn is_too_late(&self) -> bool {
        self.worker.as_ref().is_some_and(Worker::is_too_late)
    }

    /// Takes the update the user has said yes to.
    fn install(&mut self) {
        let State::Asks(file, update) = &self.state else { return };
        let (file, update) = (file.clone(), update.clone());
        let version = &update.update.head.description.version;
        if !self.is_allowed(&said!("Update to DuffOS {version}", version = Plain(version))) {
            return;
        }
        if self.begin(Job::Take(file.clone(), update.clone())) {
            self.change(State::Writes(file, update));
        }
    }

    /// Asks whether this version, the one before, is to be used again, and has it done.
    fn go_back(&mut self) {
        let Seen::Versions(Versions { before: Some(before), waiting, on_trial, .. }) = &self.seen else { return };
        let (before, runs) = (before.clone(), &self.runs);
        if self.is_glimpse {
            // What the question has to say is not known yet.
            if self.is_allowed(&said!("Go back to DuffOS {version}", version = Plain(&before))) {
                self.wants_back = true;
                self.look();
            }
            return;
        }
        let mut text = if on_trial.is_none() {
            tf!(
                "From the next start on DuffOS {before} is used, with the programs that came with it. DuffOS {runs} stays on the disk, and you can go back to it the same way. Your files, your settings and the programs you have installed stay as they are.",
                before = before,
                runs = runs
            )
        } else {
            // It has taken nobody's place yet, so nothing leads back to it.
            tf!(
                "From the next start on DuffOS {before} is used again, with the programs that came with it. DuffOS {runs} is not tried again. Your files, your settings and the programs you have installed stay as they are.",
                before = before,
                runs = runs
            )
        };
        if let Some(waiting) = waiting {
            text = format!("{text} {}", tf!("DuffOS {version} is not tried then.", version = waiting));
        }
        let title = tf!("Go back to DuffOS {version}?", version = before);
        if self.ask(Dialog::confirm(&title, &text, &[tr("Go back"), tr("Cancel")])) == 0
            && self.is_allowed(&said!("Go back to DuffOS {version}", version = Plain(&before)))
        {
            self.use_again(before);
        }
    }

    /// The user has gone back and thinks better of it before the restart.
    fn keep(&mut self) {
        let runs = self.runs.clone();
        if self.is_allowed(&said!("Go back to DuffOS {version}", version = Plain(&runs))) {
            self.use_again(runs);
        }
    }

    fn use_again(&mut self, version: String) {
        if self.begin(Job::GoBack(version.clone())) {
            self.change(State::GoesBack(version));
        }
    }

    /// Whether the one in front of the computer may do that, and wants to. On a computer with
    /// accounts an administrator is asked, once: his yes holds until the window goes.
    fn is_allowed(&mut self, wish: &dyn Say) -> bool {
        let answer = rights::as_administrator(wish);
        self.stale = true;
        let Err(error) = answer else { return true };
        test_line!("update", "not as administrator: {}", error.message());
        // Whoever has left the question knows why nothing happens.
        if error != Error::Cancelled {
            self.ask(Dialog::message(tr("No administrator could be asked"), &sentence(&error)).warning());
        }
        false
    }

    /// Lets the user answer a question in front of the page.
    fn ask(&mut self, mut dialog: Dialog) -> usize {
        let window = self.window.clone();
        let answer = dialog.run(&window, &mut |canvas| self.paint_behind(canvas));
        self.stale = true;
        answer
    }

    fn paint_behind(&mut self, canvas: &mut Canvas<'_>) {
        self.resized();
        self.paint(canvas);
    }

    fn press(&mut self, act: Act) {
        test_line!("update", "pressed {}", act.label());
        match act {
            Act::GoBack => self.go_back(),
            Act::Keep => self.keep(),
            Act::FromFile => {
                let window = self.window.clone();
                let file = pick_file(&window, &mut |canvas| self.paint_behind(canvas), false, FIRST_FOLDER, "");
                self.stale = true;
                if let Some(file) = file {
                    self.open(file);
                }
            }
            Act::Restart => {
                // The programs are told to end, as with "Restart" of the Menu; this one
                // hears of it like the others.
                if let Err(error) = system::restart() {
                    self.ask(Dialog::message(tr("The computer cannot be restarted"), &sentence(&error)).warning());
                }
            }
            Act::Later => self.ended = true,
            Act::Install => self.install(),
            Act::Cancel if matches!(self.state, State::Asks(..)) => self.change(State::Rest),
            Act::Cancel => {
                self.stop();
            }
            Act::TryAgain => match &self.state {
                State::Wrong(Wrong { file: Some(file), .. }) => {
                    let file = file.clone();
                    self.open(file);
                }
                _ => {
                    self.seen = Seen::Nothing;
                    self.look();
                }
            },
            Act::Done => self.change(State::Rest),
        }
    }

    /// Before the window goes: what is being written is not left alone without a question.
    fn close(&mut self) {
        let State::Writes(_, update) = &self.state else {
            self.ended = true;
            return;
        };
        if self.closes {
            return;
        }
        self.window.close_prompting();
        if self.is_stopping || self.is_too_late() {
            // There is nothing left to be asked. The window goes as soon as it is over.
            self.closes = true;
            return;
        }
        let title = tf!("DuffOS {version} is being written", version = update.update.head.description.version);
        let text = tf!(
            "If you stop it, nothing of it stays, and DuffOS {runs} is used as before.",
            runs = self.runs
        );
        let answer = self.ask(Dialog::confirm(&title, &text, &[tr("Stop"), tr("Go on")]).for_closing());
        // It may have come to its end behind the question, or so far that it cannot be
        // stopped. Then the window stays, and says what the user has got.
        self.take_answers();
        if answer == 0 && matches!(self.state, State::Writes(..)) && self.stop() {
            self.closes = true;
        } else {
            self.window.close_declined();
        }
    }

    // --- What came of it -----------------------------------------------------------------

    fn take_answers(&mut self) {
        while let Some(answer) = self.worker.as_mut().and_then(Worker::answer) {
            self.stale = true;
            match answer {
                Answer::Looked(found) => self.found(found, false),
                Answer::Glimpsed(found) => self.found(found, true),
                Answer::Checked(checked) => self.checked(checked),
                Answer::NeedsAdministrator(version) => self.ask_for_the_check(&version),
                Answer::Taken(taken) => self.taken(taken),
                Answer::WentBack(went) => self.went_back(went),
            }
        }
        if self.closes && !matches!(self.state, State::Writes(..)) {
            self.ended = true;
        }
        if !matches!(self.state, State::Reads(_))
            && let Some(file) = self.next_file.take()
        {
            self.open(file);
        }
    }

    fn found(&mut self, found: Result<Versions, NotEntered>, is_glimpse: bool) {
        self.is_glimpse = is_glimpse;
        self.seen = match found {
            Ok(versions) => {
                if versions.on_trial.is_some() {
                    self.look_again = Some(time::uptime_ms() + TRIAL_MS);
                }
                Seen::Versions(versions)
            }
            Err(NotEntered::NotInstalled) => Seen::Image,
            Err(why) => {
                if why == NotEntered::InUse {
                    self.look_again = Some(time::uptime_ms() + IN_USE_MS);
                }
                Seen::Trouble(why)
            }
        };
        let is_back = matches!(self.state, State::GoesBack(_)) && !self.is_at_work();
        if is_back {
            self.change(State::Rest);
        } else if !self.acts().iter().any(|act| act == self.focus) {
            self.focus = self.first_focus();
        }
    }

    /// The file is an update that DuffOS takes. Everything behind that is looked at on the
    /// disk, so an administrator is asked now, and for all of it.
    fn ask_for_the_check(&mut self, version: &str) {
        let State::Reads(file) = &self.state else { return };
        let file = file.clone();
        if !self.is_stopping
            && self.is_allowed(&said!("Update to DuffOS {version}", version = Plain(version)))
            && self.begin(Job::Look)
            && self.begin(Job::Check(file))
        {
            return;
        }
        self.change(State::Rest);
    }

    fn checked(&mut self, checked: Result<Update, NotTaken>) {
        let State::Reads(file) = &self.state else { return };
        let file = file.clone();
        let state = match checked {
            Ok(update) => State::Asks(file, Arc::new(update)),
            Err(NotTaken::Stopped) => State::Rest,
            Err(why) => {
                let name = String::from(name_of(&file));
                let wrong = Wrong { what: What::Refused(name), why: Why::NotTaken(why), file: Some(file) };
                self.report(&wrong);
                State::Wrong(wrong)
            }
        };
        self.change(state);
    }

    fn taken(&mut self, taken: Result<(), NotTaken>) {
        let State::Writes(file, update) = &self.state else { return };
        let (file, version) = (file.clone(), update.update.head.description.version.clone());
        let gives_up = update.gives_up.is_some();
        let state = match taken {
            Ok(()) => {
                // It is looked at again, but this much is known.
                if let Seen::Versions(versions) = &mut self.seen {
                    (versions.next, versions.waiting) = (Some(version.clone()), Some(version.clone()));
                    versions.failed = None;
                    if gives_up {
                        versions.before = None;
                    }
                }
                self.news = Some(News {
                    title: tf!("DuffOS {version} is ready", version = version),
                    text: tr("It is used from the next start.").into(),
                    kind: Kind::Info,
                });
                State::Rest
            }
            Err(NotTaken::Stopped) => State::Rest,
            Err(why) => {
                let wrong = Wrong { what: What::NotInstalled(version), why: Why::NotTaken(why), file: Some(file) };
                self.report(&wrong);
                if self.closes && !self.is_stopping {
                    // The window was to go because the update was as good as taken.
                    self.closes = false;
                    self.window.close_declined();
                }
                State::Wrong(wrong)
            }
        };
        self.change(state);
        self.look();
    }

    fn went_back(&mut self, went: Result<(), NotEntered>) {
        let State::GoesBack(version) = &self.state else { return };
        if let Err(why) = went {
            let wrong = Wrong { what: What::NotBack(version.clone()), why: Why::NotEntered(why), file: None };
            self.report(&wrong);
            self.change(State::Wrong(wrong));
        }
        // Until that is done the page says that it is at it.
        self.look();
    }

    /// What went wrong is told also to somebody who is at work in another window.
    fn report(&mut self, wrong: &Wrong) {
        self.news = Some(News { title: wrong.heading(), text: self.wrong_words(wrong), kind: Kind::Warning });
    }

    /// Tells the user in the corner of the screen what the window says, unless it is in
    /// front.
    fn tell_news(&mut self) {
        let Some(news) = self.news.take().filter(|_| !self.is_in_front) else { return };
        let shown = notify::show(&Notification { title: &news.title, text: &news.text, kind: news.kind, argument: None });
        if let Err(error) = shown {
            test_line!("update", "no notification: {}", error.message());
        }
        self.notified = shown.ok();
    }

    /// The user sees the window, or is done with it: the notification has nothing to say any
    /// more. They may have thrown it away before.
    fn take_news_back(&mut self) {
        if let Some(number) = self.notified.take() {
            let _ = notify::withdraw(number);
        }
    }

    // --- What there is to say --------------------------------------------------------------

    /// The buttons there are.
    pub fn acts(&self) -> Acts {
        match &self.state {
            State::Rest => self.acts_at_rest(),
            State::Writes(..) if self.is_too_late() => Acts::default(),
            State::Reads(_) | State::Writes(..) => Acts { right: vec![Act::Cancel], ..Acts::default() },
            State::Asks(..) => Acts { right: vec![Act::Install, Act::Cancel], ..Acts::default() },
            State::GoesBack(_) => Acts::default(),
            State::Wrong(wrong) => {
                let again = wrong.may_go_away().then_some(Act::TryAgain);
                let other = matches!((&wrong.what, &self.seen), (What::Refused(_), Seen::Versions(_)));
                Acts {
                    left: other.then_some(Act::FromFile),
                    right: again.into_iter().chain([Act::Done]).collect(),
                    ..Acts::default()
                }
            }
        }
    }

    fn acts_at_rest(&self) -> Acts {
        let versions = match &self.seen {
            Seen::Nothing | Seen::Image => return Acts::default(),
            Seen::Trouble(_) => return Acts { right: vec![Act::TryAgain], ..Acts::default() },
            Seen::Versions(versions) => versions,
        };
        let is_left = self.leaves_for(versions).is_some();
        let row = match &versions.before {
            // It runs, and is not the one that is used from the next start on.
            Some(before) if *before == self.runs => Some(Act::Keep),
            Some(_) if !is_left => Some(Act::GoBack),
            _ => None,
        };
        let restarts = is_left || versions.waiting.is_some();
        let right = if restarts { vec![Act::Restart, Act::Later] } else { Vec::new() };
        Acts { row, left: Some(Act::FromFile), right }
    }

    /// The version that is used from the next start on because the user has gone back, if
    /// that is so.
    fn leaves_for<'a>(&self, versions: &'a Versions) -> Option<&'a str> {
        let next = versions.next.as_deref()?;
        (versions.waiting.is_none() && !next.eq_ignore_ascii_case(&self.runs)).then_some(next)
    }

    /// The lines at the top: what each is called, and what it says. The second one is the one
    /// with a button.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let duffos = |version: &str| format!("DuffOS {version}");
        let mut rows = vec![(tr("Version now"), duffos(&self.runs))];
        let Seen::Versions(versions) = &self.seen else { return rows };
        // The version before can be the one that runs: somebody has started it for once, or
        // the one that is used cannot be started. Then there is nothing to go back to.
        let is_before = versions.before.as_ref() == Some(&self.runs);
        let next = self.leaves_for(versions).or(versions.next.as_deref().filter(|_| is_before));
        rows.push(match (next, &versions.before) {
            (Some(next), _) => (tr("Next start"), duffos(next)),
            (None, Some(before)) => (tr("Version before"), duffos(before)),
            (None, None) => (tr("Version before"), tr("there is none to go back to").into()),
        });
        // While something else is going on, that has the room.
        if let (State::Rest, Some(failed)) = (&self.state, &versions.failed) {
            rows.push((tr("Last update"), tf!("DuffOS {version} did not get to the desktop", version = failed)));
        }
        rows
    }

    /// What stands below them.
    pub fn panel(&self) -> Panel {
        let version_of = |update: &Update| update.update.head.description.version.clone();
        match &self.state {
            State::Rest => self.panel_at_rest(),
            State::Reads(file) => {
                let far = self.far();
                Panel {
                    heading: tf!("Reading {file}...", file = name_of(file)),
                    bar: Some((far.0, far.1)),
                    status: self.status(tr("Checking who has made it, and whether it is whole").into()),
                    ..Panel::default()
                }
            }
            State::Asks(_, update) => {
                let gives_up = update.gives_up.as_ref();
                let text = gives_up.map(|before| {
                    tf!("DuffOS {before} has to make room for it, and one cannot go back to it any more.", before = before)
                });
                Panel {
                    heading: tf!("Install DuffOS {version}?", version = version_of(update)),
                    facts: facts(update),
                    text_warns: text.is_some(),
                    text: text.unwrap_or_else(|| tr("You can go on working while it is written.").into()),
                    ..Panel::default()
                }
            }
            State::Writes(_, update) => {
                let (done, all, status) = self.far();
                Panel {
                    heading: tf!("Installing DuffOS {version}", version = version_of(update)),
                    bar: Some((done, all)),
                    status: self.status(status),
                    ..Panel::default()
                }
            }
            State::GoesBack(version) => {
                Panel { heading: tf!("Going back to DuffOS {version}...", version = version), ..Panel::default() }
            }
            State::Wrong(wrong) => {
                Panel { heading: wrong.heading(), is_warning: true, text: self.wrong_words(wrong), ..Panel::default() }
            }
        }
    }

    fn panel_at_rest(&self) -> Panel {
        let versions = match &self.seen {
            Seen::Nothing => return Panel { status: tr("Looking which versions there are...").into(), ..Panel::default() },
            Seen::Image => {
                return Panel {
                    heading: tr("This system cannot be updated").into(),
                    text: sentence(&NotEntered::NotInstalled),
                    ..Panel::default()
                };
            }
            Seen::Trouble(why) => {
                return Panel {
                    heading: tr("It cannot be seen which versions there are").into(),
                    is_warning: true,
                    text: sentence(why),
                    ..Panel::default()
                };
            }
            Seen::Versions(versions) => versions,
        };
        let runs = &self.runs;
        let (heading, text) = if let Some(waiting) = &versions.waiting {
            (
                tf!("DuffOS {version} is ready", version = waiting),
                tf!(
                    "It is used from the next start. If it does not get to the desktop then, the computer goes back to DuffOS {used} by itself.",
                    used = versions.used.as_ref().unwrap_or(runs)
                ),
            )
        } else if let Some(next) = self.leaves_for(versions) {
            (
                tf!("DuffOS {version} is used from the next start", version = next),
                if versions.before.as_ref() == Some(runs) {
                    tf!("DuffOS {runs} stays on the disk, and you can go back to it the same way.", runs = runs)
                } else {
                    tf!("DuffOS {runs} is not tried again.", runs = runs)
                },
            )
        } else if versions.on_trial.is_some() {
            (
                tf!("DuffOS {version} runs for the first time", version = runs),
                tr("In a few seconds it has shown that it works, and is used from then on.").into(),
            )
        } else {
            let how = tr("A new version of DuffOS comes in a file whose name ends with .dsu. Choose it here, or let go of it over this window.");
            (String::new(), how.into())
        };
        Panel { heading, text, ..Panel::default() }
    }

    /// Why something did not work, and what that means.
    fn wrong_words(&self, wrong: &Wrong) -> String {
        let why = sentence(wrong.why.words());
        let then = match (&wrong.what, &wrong.why) {
            // It says so itself.
            (_, Why::NotTaken(NotTaken::NotWritten(_))) => return why,
            (What::Refused(_), _) => tr("Nothing was changed.").into(),
            _ => tf!("DuffOS {runs} is used as before.", runs = self.runs),
        };
        format!("{why} {then}")
    }

    /// How much is done, of how much, and with what.
    fn far(&self) -> (u64, u64, String) {
        let far = self.worker.as_ref().map(Worker::far).unwrap_or_default();
        let status = match far.stage {
            None => tr("It begins...").into(),
            Some(Stage::Writing) => tf!("Writing {file}", file = far.file),
            Some(Stage::Checking) => tf!("Reading {file} again", file = far.file),
            Some(Stage::Entering) => tr("Making it ready for the next start...").into(),
        };
        (far.done, far.all, status)
    }

    fn status(&self, status: String) -> String {
        if self.is_stopping { tr("Stopping...").into() } else { status }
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
        self.stale = true;
    }

    /// The file that is carried over the window, if it is one that is taken now.
    fn carried(&self) -> Option<String> {
        if matches!(self.state, State::Writes(..) | State::GoesBack(_)) {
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

    fn handle(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Close => self.ended = true,
            WindowEvent::CloseRequest => self.close(),
            WindowEvent::Resized => self.resized(),
            // How far the work is, or an answer: that is looked for in any case.
            WindowEvent::Posted(_) => self.stale = true,
            WindowEvent::Focus(is_in_front) => {
                self.is_in_front = is_in_front;
                if is_in_front {
                    self.take_news_back();
                    let is_old = time::uptime_ms().saturating_sub(self.looked) >= OLD_MS;
                    if is_old && matches!(self.state, State::Rest) && !self.is_at_work() {
                        self.look();
                    }
                }
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseMove { x, y } => {
                let hover = self.act_at(x, y);
                self.stale |= hover != self.hover;
                self.hover = hover;
            }
            WindowEvent::MouseLeave => self.stale |= self.hover.take().is_some(),
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, .. } => {
                self.pressed = self.act_at(x, y);
                if let Some(act) = self.pressed {
                    (self.focus, self.stale) = (act, true);
                }
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                if let Some(act) = self.pressed.take() {
                    self.stale = true;
                    if self.act_at(x, y) == Some(act) {
                        self.press(act);
                    }
                }
            }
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
                    self.open(file);
                }
            }
            WindowEvent::Again => {
                if let Some(file) = self.window.asked().filter(|file| !file.is_empty()) {
                    self.open(path::normalize(path::ROOT, &file));
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, key: KeyEvent) {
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

    /// Says what the page shows, for the test scenarios: in English, whatever the language is.
    fn tell_tests(&mut self) {
        if !env::is_test() {
            return;
        }
        let versions = match &self.seen {
            Seen::Nothing => "not looked at yet".into(),
            Seen::Image => format!("runs {}, from an image", self.runs),
            Seen::Trouble(why) => format!("cannot be seen: {why}"),
            Seen::Versions(versions) => {
                let or_none = |version: &Option<String>| version.clone().unwrap_or_else(|| "none".into());
                let mut told = format!(
                    "runs {}, before {}, next {}",
                    self.runs,
                    or_none(&versions.before),
                    or_none(&versions.next)
                );
                for (version, what) in
                    [(&versions.waiting, "waits"), (&versions.on_trial, "on trial"), (&versions.failed, "failed")]
                {
                    told.extend(version.as_ref().map(|version| format!(", {what} {version}")));
                }
                told
            }
        };
        let state = match &self.state {
            State::Rest => "the versions".into(),
            State::Reads(file) => format!("reading {file}"),
            State::Asks(_, update) => {
                let price = update.gives_up.as_ref().map(|before| format!(", which costs {before}")).unwrap_or_default();
                format!("the question about {}{price}", update.update.head.description.version)
            }
            State::Writes(_, update) => format!("taking {}", update.update.head.description.version),
            State::GoesBack(version) => format!("going back to {version}"),
            State::Wrong(wrong) => match &wrong.why {
                Why::NotTaken(why) => format!("what went wrong: {why}"),
                Why::NotEntered(why) => format!("what went wrong: {why}"),
            },
        };
        let buttons: Vec<&str> = self.acts().iter().map(Act::label).collect();
        let keyboard = self.acts().iter().find(|act| *act == self.focus).map_or("nothing", Act::label);
        let shows = format!("shows {state} [{}], keyboard on {keyboard}", buttons.join(" | "));
        for (now, before, what) in [(versions, 0, "versions: "), (shows, 1, "")] {
            if self.told[before] != now {
                test_line!("update", "{what}{now}");
                self.told[before] = now;
            }
        }
    }
}

impl Wrong {
    /// Whether it can be something else the next time, so that the same file may be taken
    /// then: room can be made, and a disk may work again. What a file is it stays.
    fn may_go_away(&self) -> bool {
        self.file.is_some()
            && match &self.why {
                Why::NotTaken(NotTaken::Refused(why)) => {
                    matches!(why, Refusal::NoRoom { .. } | Refusal::System(_) | Refusal::File(PackError::Unreadable))
                }
                Why::NotTaken(NotTaken::NotEntered(why)) | Why::NotEntered(why) => *why != NotEntered::NotInstalled,
                Why::NotTaken(NotTaken::NotWritten(_) | NotTaken::Stopped) => true,
            }
    }

    fn heading(&self) -> String {
        match &self.what {
            What::Refused(file) => tf!("{file} cannot be taken", file = file),
            What::NotInstalled(version) => tf!("DuffOS {version} was not installed", version = version),
            What::NotBack(version) => tf!("DuffOS {version} is not used again", version = version),
        }
    }
}

/// What there is to know about an update before one says yes to it.
fn facts(update: &Update) -> Vec<Fact> {
    let (update, head) = (&update.update, &update.update.head);
    let fact = |name, value| Fact { name: tr(name), value, is_sure: false };
    let needs = if update.is_there {
        tr("nothing: it is on the disk already").into()
    } else {
        tf!("{size} on the volume ({files} files)", size = locale().size(update.needs_bytes), files = head.files.len())
    };
    let mut facts = Vec::new();
    if !head.description.about.is_empty() {
        facts.push(fact(t!("What it is"), head.description.about.clone()));
    }
    facts.extend([
        fact(t!("Made on"), day(&head.description.date, locale())),
        Fact {
            is_sure: matches!(update.maker, Maker::Known { .. }),
            ..fact(t!("Signed by"), shown(&update.maker).to_string())
        },
        fact(t!("Needs"), needs),
    ]);
    facts
}
