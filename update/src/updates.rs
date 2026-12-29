//! The page *Updates*: which versions there are, what the next start comes to, and what can
//! be done about it. A new version is fetched from the network or taken from a file, and the
//! version before is used again.
//!
//! What the page shows hangs on three things: on the versions there are ([`Seen`]), on what
//! the catalogue has ([`Stock`]), and on what is going on ([`State`]). The panel and the
//! buttons are put into words whenever the page is drawn, for the user may choose another
//! language meanwhile.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use alloc::{format, vec};

use duffos_sdk::files::path;
use duffos_sdk::gui::widgets::{Dialog, pick_file};
use duffos_sdk::lang::{Locale, Moment, Plain, Say, locale, said, shown, t, tf, tr, tr_name};
use duffos_sdk::notify::Kind;
use duffos_sdk::packages::{Maker, PackError};
use duffos_sdk::time::Date;
use duffos_sdk::update::{NotEntered, NotTaken, Refusal, Stage, Update, Versions};
use duffos_sdk::{Error, boot, catalogue, system, test_line, time};

use super::app::{Act, Acts, App, Fact, News, Panel, Stock, Tab};
use super::fetch::{self, NotFetched};
use super::secure_boot;
use super::sentence;
use super::work::{Job, Step, Worker};

/// Where the panel that asks for a file begins.
const FIRST_FOLDER: &str = "/Home";
/// How often the page asks whether a version whose first start this is has shown that it works,
/// which it does some ten seconds after the desktop was there.
const TRIAL_MS: u64 = 2000;
/// The same if somebody else was at the partition the computer starts from.
const IN_USE_MS: u64 = 3000;

/// What is known of the versions.
pub enum Seen {
    /// Nobody has looked yet.
    Nothing,
    Versions(Versions),
    /// The system runs from an image: there is one version, and no update.
    Image,
    /// They cannot be looked at, for this reason.
    Trouble(NotEntered),
}

impl Seen {
    /// There is no thread that could look.
    pub fn without_a_thread(error: Error) -> Self {
        Seen::Trouble(NotEntered::System(error))
    }
}

/// What is going on.
pub enum State {
    /// Nothing: there is something to say about the versions.
    Rest,
    /// This version is being fetched.
    Fetches(String),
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
pub struct Wrong {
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

/// What did not go well, with the reason.
enum Why {
    Fetch(NotFetched),
    Take(NotTaken),
    Enter(NotEntered),
}

impl Why {
    fn words(&self) -> &dyn Say {
        match self {
            Why::Fetch(why) => why,
            Why::Take(why) => why,
            Why::Enter(why) => why,
        }
    }
}

/// A line at the top.
pub struct Row {
    /// What it is about.
    pub name: &'static str,
    pub value: String,
    /// The button beside it.
    pub act: Option<Act>,
}

/// Whether this is the first start of a version, which has not shown yet that it works.
pub fn is_on_trial() -> bool {
    boot::info().is_ok_and(|info| info.on_trial)
}

/// The last name of a path.
pub fn name_of(path: &str) -> &str {
    path::file_name(path).unwrap_or(path)
}

/// A day that is written like `2027-01-15`, in the language in use.
pub fn day(date: &str, locale: &Locale) -> String {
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

/// The day of a catalogue, in the language in use.
pub fn day_of(date: &Date) -> String {
    let Date { year, month, day, .. } = *date;
    locale().date_long(&Moment { year, month, day, hour: 0, minute: 0 })
}

impl App {
    // --- What is done ------------------------------------------------------------------

    /// Reads the update in a file. While one is being fetched or written, or the version
    /// before is entered, no other one is read, and neither while programs are installed.
    pub fn open(&mut self, file: String) {
        match self.state {
            _ if self.installs_programs() => test_line!("update", "is at work, and leaves {file} alone"),
            State::Fetches(_) | State::Writes(..) | State::GoesBack(_) => {
                test_line!("update", "is at work, and leaves {file} alone");
            }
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
        self.say_whether_unsaved();
        // A file that was fetched is of use only as long as something is done with it.
        let used = match &self.state {
            State::Reads(file) | State::Asks(file, _) | State::Writes(file, _) => Some(file),
            State::Wrong(wrong) => wrong.file.as_ref(),
            State::Rest | State::Fetches(_) | State::GoesBack(_) => None,
        };
        if let Some(file) = self.fetched.take() {
            if used == Some(&file) {
                self.fetched = Some(file);
            } else {
                fetch::forget(&file);
            }
        }
        self.focus_again(Tab::Updates);
    }

    /// Where the keyboard is at first.
    pub fn first_focus_of_updates(&self) -> Act {
        let acts = self.acts_of_updates();
        let careful = match &self.state {
            State::Asks(_, update) => update.gives_up.is_some() || update.doubt.is_some(),
            // A key that is pressed a moment too late is not to restart the computer.
            State::Rest => true,
            _ => false,
        };
        let on_the_right = if careful { acts.right.last() } else { acts.right.first() };
        // While the versions are not known there is no button at all. The catalogue can be there
        // before them, and then the keyboard waits where it was at first.
        on_the_right.copied().or(acts.left).or(acts.rows.first().copied()).unwrap_or(Act::Check)
    }

    /// Fetches the newer system that the catalogue has. The user has seen what it is; an
    /// administrator is asked now, and not when the last byte has come.
    fn bring(&mut self) {
        let Some(system) = self.newer_system().cloned() else { return };
        if !self.is_allowed(&said!("Update to DuffOS {version}", version = Plain(&system.version))) {
            return;
        }
        if self.is_glimpse {
            // It may be waiting for the next start already.
            return self.look_and_press(Act::InstallSystem);
        }
        let version = system.version.clone();
        if self.begin(Job::Bring(system)) {
            self.change(State::Fetches(version));
        }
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
                self.look_and_press(Act::GoBack);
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
        if self.ask(&mut Dialog::confirm(&title, &text, &[tr("Go back"), tr("Cancel")])) == 0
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

    pub fn press_on_updates(&mut self, act: Act) {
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
                    let title = tr("The computer cannot be restarted");
                    self.ask(&mut Dialog::message(title, &sentence(&error)).warning());
                }
            }
            Act::Install => self.install(),
            Act::InstallSystem => self.bring(),
            Act::Cancel if matches!(self.state, State::Asks(..)) => self.change(State::Rest),
            Act::Cancel => {
                self.stop();
            }
            Act::TryAgain => match &self.state {
                State::Wrong(Wrong { file: Some(file), .. }) => {
                    let file = file.clone();
                    self.open(file);
                }
                State::Wrong(Wrong { why: Why::Fetch(_), .. }) => self.bring(),
                _ => {
                    self.seen = Seen::Nothing;
                    self.look();
                }
            },
            Act::Done => self.change(State::Rest),
            // These are for both pages, or for the other one.
            Act::Check | Act::Daily | Act::Later | Act::UpdateAll | Act::InstallProgram | Act::UpdateProgram => {}
        }
    }

    // --- What came of it -----------------------------------------------------------------

    /// It is time to look at the versions again. As long as the first start of a version has not shown that it works
    /// nothing is new, and the system says whether that is so. To look means to claim the partition the
    /// computer starts from, and that stands in the log each time.
    pub fn look_if_the_trial_is_over(&mut self) {
        if matches!(self.seen, Seen::Versions(_)) && is_on_trial() {
            self.look_again = Some(time::uptime_ms() + TRIAL_MS);
        } else {
            self.look();
        }
    }

    pub fn found(&mut self, found: Result<Versions, NotEntered>, is_glimpse: bool) {
        self.is_glimpse = is_glimpse;
        self.seen = match found {
            Ok(versions) => {
                // It may have been over by the time they were read; then the next look says so.
                if versions.on_trial.is_some() && self.was_on_trial {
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
    pub fn ask_for_the_check(&mut self, version: &str) {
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

    /// The newer system has come, or not. The user has said yes to it already, so it is taken
    /// at once, unless that costs what they have not been told of.
    pub fn brought(&mut self, brought: Result<(String, Result<Update, NotTaken>), NotFetched>) {
        let State::Fetches(version) = &self.state else { return };
        let version = version.clone();
        let wrong = match brought {
            Err(why) if why.is_stopped() => return self.change(State::Rest),
            Err(why) => Wrong { what: What::NotInstalled(version), why: Why::Fetch(why), file: None },
            Ok((file, checked)) => {
                self.fetched = Some(file.clone());
                match checked {
                    Err(NotTaken::Stopped) => return self.change(State::Rest),
                    Ok(_) if self.is_stopping => return self.change(State::Rest),
                    Ok(update) => {
                        let update = Arc::new(update);
                        if update.gives_up.is_some() {
                            self.change(State::Asks(file, update));
                        } else if self.begin(Job::Take(file.clone(), update.clone())) {
                            self.change(State::Writes(file, update));
                        }
                        return;
                    }
                    Err(why) => Wrong { what: What::NotInstalled(version), why: Why::Take(why), file: Some(file) },
                }
            }
        };
        self.report(&wrong);
        self.stay();
        self.change(State::Wrong(wrong));
    }

    pub fn checked(&mut self, checked: Result<Update, NotTaken>) {
        let State::Reads(file) = &self.state else { return };
        let file = file.clone();
        let state = match checked {
            Ok(update) => State::Asks(file, Arc::new(update)),
            Err(NotTaken::Stopped) => State::Rest,
            Err(why) => {
                let name = String::from(name_of(&file));
                let wrong = Wrong { what: What::Refused(name), why: Why::Take(why), file: Some(file) };
                self.report(&wrong);
                State::Wrong(wrong)
            }
        };
        self.change(state);
    }

    pub fn taken(&mut self, taken: Result<(), NotTaken>) {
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
                    tab: Tab::Updates,
                    title: tf!("DuffOS {version} is ready", version = version),
                    text: tr("It is used from the next start.").into(),
                    kind: Kind::Info,
                });
                State::Rest
            }
            Err(NotTaken::Stopped) => State::Rest,
            Err(why) => {
                let wrong = Wrong { what: What::NotInstalled(version), why: Why::Take(why), file: Some(file) };
                self.report(&wrong);
                // The window was to go because the update was as good as taken.
                self.stay();
                State::Wrong(wrong)
            }
        };
        self.change(state);
        self.look();
    }

    pub fn went_back(&mut self, went: Result<(), NotEntered>) {
        let State::GoesBack(version) = &self.state else { return };
        if let Err(why) = went {
            let wrong = Wrong { what: What::NotBack(version.clone()), why: Why::Enter(why), file: None };
            self.report(&wrong);
            self.change(State::Wrong(wrong));
        }
        // Until that is done the page says that it is at it.
        self.look();
    }

    /// What went wrong is told also to somebody who is at work in another window.
    fn report(&mut self, wrong: &Wrong) {
        let (title, text) = (wrong.heading(), self.wrong_words(wrong));
        self.news = Some(News { tab: Tab::Updates, title, text, kind: Kind::Warning });
    }

    // --- What there is to say --------------------------------------------------------------

    /// The buttons there are.
    pub fn acts_of_updates(&self) -> Acts {
        match &self.state {
            State::Rest if self.installs_programs() => Acts::default(),
            State::Rest => self.acts_at_rest(),
            State::Writes(..) if self.is_too_late() => Acts::default(),
            State::Fetches(_) | State::Reads(_) | State::Writes(..) => Acts::right(vec![Act::Cancel]),
            State::Asks(..) => Acts::right(vec![Act::Install, Act::Cancel]),
            State::GoesBack(_) => Acts::default(),
            State::Wrong(wrong) => {
                let again = wrong.may_go_away().then_some(Act::TryAgain);
                let other = matches!((&wrong.what, &self.seen), (What::Refused(_), Seen::Versions(_)));
                Acts {
                    left: other.then_some(Act::FromFile),
                    ..Acts::right(again.into_iter().chain([Act::Done]).collect())
                }
            }
        }
    }

    fn acts_at_rest(&self) -> Acts {
        let rows = self.rows().iter().filter_map(|row| row.act).collect();
        // Without an address there is nothing that could be asked.
        let has_source = !matches!(self.stock, Stock::Nowhere);
        let tick = has_source.then_some(Act::Daily);
        let check = has_source.then_some(Act::Check);
        let versions = match &self.seen {
            Seen::Nothing => return Acts::default(),
            Seen::Image => return Acts { rows, tick, ..Acts::right(check.into_iter().collect()) },
            Seen::Trouble(_) => return Acts { rows, ..Acts::right(vec![Act::TryAgain]) },
            Seen::Versions(versions) => versions,
        };
        let right = if self.leaves_for(versions).is_some() || versions.waiting.is_some() {
            vec![Act::Restart, Act::Later]
        } else {
            let install = self.newer_system().map(|_| Act::InstallSystem);
            install.into_iter().chain(check).collect()
        };
        Acts { rows, tick, left: Some(Act::FromFile), right }
    }

    /// The version that is used from the next start on because the user has gone back, if
    /// that is so.
    fn leaves_for<'a>(&self, versions: &'a Versions) -> Option<&'a str> {
        let next = versions.next.as_deref()?;
        (versions.waiting.is_none() && !next.eq_ignore_ascii_case(&self.runs)).then_some(next)
    }

    /// The lines at the top. The second one has the button for the way back.
    pub fn rows(&self) -> Vec<Row> {
        let duffos = |version: &str| format!("DuffOS {version}");
        let mut rows = vec![Row { name: tr("Version now"), value: duffos(&self.runs), act: None }];
        let is_at_rest = matches!(self.state, State::Rest) && !self.installs_programs();
        if let Seen::Versions(versions) = &self.seen {
            // The version before can be the one that runs: somebody has started it for once, or
            // the one that is used cannot be started. Then there is nothing to go back to.
            let is_before = versions.before.as_ref() == Some(&self.runs);
            let is_left = self.leaves_for(versions).is_some();
            let next = self.leaves_for(versions).or(versions.next.as_deref().filter(|_| is_before));
            let (name, value) = match (next, &versions.before) {
                (Some(next), _) => (tr("Next start"), duffos(next)),
                (None, Some(before)) => (tr("Version before"), duffos(before)),
                (None, None) => (tr("Version before"), tr("there is none to go back to").into()),
            };
            let act = match &versions.before {
                // It runs, and is not the one that is used from the next start on.
                Some(_) if is_before => Some(Act::Keep),
                Some(_) if !is_left => Some(Act::GoBack),
                _ => None,
            };
            rows.push(Row { name, value, act: act.filter(|_| is_at_rest) });
            // While something else is going on, that has the room.
            if let Some(failed) = versions.failed.as_ref().filter(|_| is_at_rest) {
                let value = tf!("DuffOS {version} did not get to the desktop", version = failed);
                rows.push(Row { name: tr("Last update"), value, act: None });
            }
        }
        if is_at_rest {
            let installed = catalogue::installed(&self.installed);
            let newer = self.newer_programs(&installed);
            if !newer.is_empty() {
                let names: Vec<String> =
                    newer.iter().map(|update| format!("{} {}", tr_name(&update.program.name), update.program.version)).collect();
                rows.push(Row { name: tr("New for programs"), value: names.join(", "), act: Some(Act::UpdateAll) });
            }
        }
        rows
    }

    /// What stands below them.
    pub fn panel_of_updates(&self) -> Panel {
        let version_of = |update: &Update| update.update.head.description.version.clone();
        match &self.state {
            State::Rest if self.installs_programs() => {
                Panel { status: tr("Programs are being installed just now.").into(), ..Panel::default() }
            }
            State::Rest => self.panel_at_rest(),
            State::Fetches(version) => {
                let (done, all, status) = self.far();
                Panel {
                    heading: tf!("Fetching DuffOS {version}", version = version),
                    bar: Some((done, all)),
                    status: self.status(status),
                    ..Panel::default()
                }
            }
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
                let text = secure_boot::with_doubt(update, text);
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
                let mut text = sentence(&NotEntered::NotInstalled);
                // Its programs can be: whoever has asked for them hears of the answer here too.
                let programs = match &self.stock {
                    Stock::Nowhere => None,
                    Stock::Asking => Some(tr("Looking for new versions...").into()),
                    Stock::Trouble(why) => Some(shown(why).to_string()),
                    Stock::Here(catalogue) => {
                        Some(tf!("The catalogue with the programs is of {date}.", date = day_of(&catalogue.date)))
                    }
                };
                if let Some(programs) = programs {
                    text = format!("{text} {programs}");
                }
                return Panel { heading: tr("This system cannot be updated").into(), text, ..Panel::default() };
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
            return self.panel_about_the_catalogue();
        };
        Panel { heading, text, ..Panel::default() }
    }

    /// What there is to say when nothing waits for the next start: whether the catalogue has
    /// something newer.
    fn panel_about_the_catalogue(&self) -> Panel {
        match &self.stock {
            Stock::Nowhere => {
                let how = tr("A new version of DuffOS comes in a file whose name ends with .dsu. Choose it here, or let go of it over this window.");
                let why = tr("DuffOS has no address yet where it could look for new versions by itself.");
                Panel { text: format!("{how} {why}"), ..Panel::default() }
            }
            Stock::Asking => Panel { status: tr("Looking for new versions...").into(), ..Panel::default() },
            Stock::Trouble(why) => Panel {
                heading: tr("It cannot be seen whether there is something new").into(),
                is_warning: true,
                text: shown(why).to_string(),
                ..Panel::default()
            },
            Stock::Here(catalogue) => match self.newer_system() {
                Some(system) => {
                    let fact = |name, value| Fact { name: tr(name), value, is_sure: false };
                    Panel {
                        heading: tf!("DuffOS {version} is available", version = system.version),
                        facts: vec![
                            fact(t!("To be fetched"), locale().size(system.file.bytes)),
                            fact(t!("Listed on"), day_of(&catalogue.date)),
                        ],
                        text: tr("You can go on working while it is fetched and written.").into(),
                        ..Panel::default()
                    }
                }
                None => Panel {
                    heading: tr("DuffOS is up to date").into(),
                    text: tf!("The catalogue of {date} has no later version.", date = day_of(&catalogue.date)),
                    ..Panel::default()
                },
            },
        }
    }

    /// Why something did not work, and what that means.
    fn wrong_words(&self, wrong: &Wrong) -> String {
        let why = sentence(wrong.why.words());
        let then = match (&wrong.what, &wrong.why) {
            // It says so itself.
            (_, Why::Take(NotTaken::NotWritten(_))) => return why,
            (What::Refused(_), _) => tr("Nothing was changed.").into(),
            _ => tf!("DuffOS {runs} is used as before.", runs = self.runs),
        };
        format!("{why} {then}")
    }

    /// How much is done, of how much, and with what.
    fn far(&self) -> (u64, u64, String) {
        let far = self.worker().map(Worker::far).unwrap_or_default();
        let status = match far.step {
            None => tr("It begins...").into(),
            Some(Step::Fetches) => {
                tf!("{done} of {all}", done = locale().size(far.done), all = locale().size(far.all))
            }
            Some(Step::Takes(Stage::Writing)) => tf!("Writing {file}", file = far.what),
            Some(Step::Takes(Stage::Checking)) => tf!("Reading {file} again", file = far.what),
            Some(Step::Takes(Stage::Entering)) => tr("Making it ready for the next start...").into(),
            Some(Step::Installs) => String::new(),
        };
        (far.done, far.all, status)
    }

    pub fn status(&self, status: String) -> String {
        if self.is_stopping { tr("Stopping...").into() } else { status }
    }

    // --- What the test scenarios are told ----------------------------------------------------

    pub fn told_versions(&self) -> String {
        match &self.seen {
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
        }
    }

    pub fn told_of_updates(&self) -> String {
        match &self.state {
            State::Rest if self.installs_programs() => "that programs are being installed".into(),
            State::Rest => "the versions".into(),
            State::Fetches(version) => format!("fetching {version}"),
            State::Reads(file) => format!("reading {file}"),
            State::Asks(_, update) => {
                let price = update.gives_up.as_ref().map(|before| format!(", which costs {before}")).unwrap_or_default();
                let doubt = secure_boot::told(&update.doubt);
                format!("the question about {}{doubt}{price}", update.update.head.description.version)
            }
            State::Writes(_, update) => format!("taking {}", update.update.head.description.version),
            State::GoesBack(version) => format!("going back to {version}"),
            State::Wrong(wrong) => match &wrong.why {
                Why::Fetch(why) => format!("what went wrong: {why}"),
                Why::Take(why) => format!("what went wrong: {why}"),
                Why::Enter(why) => format!("what went wrong: {why}"),
            },
        }
    }
}

impl Wrong {
    /// Whether it can be something else the next time, so that the same file may be taken
    /// then: room can be made, and a disk may work again. What a file is it stays.
    fn may_go_away(&self) -> bool {
        let has_file = self.file.is_some();
        match &self.why {
            // What is on a server can be another one any time.
            Why::Fetch(_) => true,
            Why::Take(NotTaken::Refused(why)) => {
                has_file && matches!(why, Refusal::NoRoom { .. } | Refusal::System(_) | Refusal::File(PackError::Unreadable))
            }
            Why::Take(NotTaken::NotEntered(why)) | Why::Enter(why) => has_file && *why != NotEntered::NotInstalled,
            Why::Take(NotTaken::NotWritten(_) | NotTaken::Stopped) => has_file,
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
        tf!("{size} on the volume ({files} files)", size = locale().size_needed(update.needs_bytes), files = head.files.len())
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
