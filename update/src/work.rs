//! The thread that does what takes its time: it looks at the versions, checks the file of
//! an update, takes it, and goes back; it asks for the catalogue, brings an update that is
//! in it ([`fetch`]), and installs programs (`install.rs`).
//!
//! The window has two of them: one asks for the catalogue and does nothing else, so that a
//! server that does not answer is in nobody's way.
//!
//! The window says what it wants ([`Job`]) and goes on. An event
//! tells it when there is something new to be seen: how far the work is ([`Worker::far`]),
//! or what came of it ([`Worker::answer`]). It can stop the work ([`Worker::stop`]).

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU8, Ordering};

use duffos_sdk::catalogue::{self, Catalogue, NoCatalogue, SystemVersion};
use duffos_sdk::gui::window::Poster;
use duffos_sdk::sync::{Mutex, Receiver, Sender, channel};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::update::{self, NotEntered, NotTaken, Stage, Update, Versions};
use duffos_sdk::{Error, boot, files, rights, test_line, thread, time};

use super::fetch::{self, NotFetched};
use super::install::{Order, Outcome};
use super::{log_prepared, log_refusal, what_it_does};

/// A signature is checked on it, which takes more than a thread has of itself.
const STACK_BYTES: u64 = 256 * 1024;
/// How often the window hears how far the work is.
const EVERY_MS: u64 = 100;
/// How often it is tried again to get the partition the computer starts from, and how long it
/// waits in between.
const TRIES: usize = 4;
const PAUSE_MS: u64 = 500;
/// What is handed to the window with the event. It says nothing: the window looks.
const LOOK: u64 = 0;
/// How long the program waits at its end for the work to stop, which it does within the
/// writing of a file. And how long if only a file is being fetched, which nobody needs any
/// more: a server that does not answer is not waited for.
pub const END_MS: u64 = 5000;
pub const END_OF_FETCHING_MS: u64 = 500;

/// What the window wants.
pub enum Job {
    /// Which versions there are.
    Look,
    /// Whether the update in this file can be taken.
    Check(String),
    /// It is to be taken.
    Take(String, Arc<Update>),
    /// This version, the one before, is to be used again.
    GoBack(String),
    /// What the catalogue has.
    Ask,
    /// This newer system is to be fetched, and to be looked at.
    Bring(SystemVersion),
    /// These programs are to be fetched and installed.
    Install(Arc<Order>),
}

/// What came of it.
pub enum Answer {
    Looked(Result<Versions, NotEntered>),
    /// The same as far as everybody may know it: an administrator has not allowed more yet.
    Glimpsed(Result<Versions, NotEntered>),
    Checked(Result<Update, NotTaken>),
    /// The file is an update to this version, from the makers of DuffOS, and an administrator
    /// has to allow what comes next.
    NeedsAdministrator(String),
    Taken(Result<(), NotTaken>),
    WentBack(Result<(), NotEntered>),
    Asked(Result<Catalogue, NoCatalogue>),
    /// The file it is in, and what came of the look at it.
    Brought(Result<(String, Result<Update, NotTaken>), NotFetched>),
    Installed(Outcome),
}

/// What is done with something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// It is fetched from the network.
    Fetches,
    /// It is a program, and is installed.
    Installs,
    /// It is a file of a new version of the system.
    Takes(Stage),
}

/// How far the work is.
#[derive(Clone, Default)]
pub struct Far {
    /// The bytes that are done, of `all`. What is fetched counts twice, and so does an update
    /// that is taken: there it is written, and then read again.
    pub done: u64,
    pub all: u64,
    /// What it is at: a file of the version, or a program. Empty while the file of an update
    /// is checked.
    pub what: String,
    pub step: Option<Step>,
}

/// What [`Shared::stops`] can say. The two threads settle it with one exchange, so that
/// whoever wants to stop the work knows whether it does.
const GOES_ON: u8 = 0;
const STOPS: u8 = 1;
/// The new version is being entered, or the last program installed. From there on there is
/// no stopping.
const TOO_LATE: u8 = 2;

/// What both threads look at.
#[derive(Default)]
struct Shared {
    stops: AtomicU8,
    far: Mutex<Far>,
}

impl Shared {
    /// Settles that the work stops, or that it is too late for that. `false` if the other
    /// thread has settled the opposite before.
    fn settle(&self, what: u8) -> bool {
        match self.stops.compare_exchange(GOES_ON, what, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => true,
            Err(settled) => settled == what,
        }
    }
}

/// The way to the thread.
pub struct Worker {
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
    shared: Arc<Shared>,
    /// So many jobs have no answer yet.
    open: usize,
}

impl Worker {
    /// Starts the thread. It tells `window` when there is something new.
    pub fn start(window: Poster) -> Result<Self, Error> {
        let (jobs, to_do) = channel();
        let (done, answers) = channel();
        let shared = Arc::new(Shared::default());
        let work = Work { shared: shared.clone(), window, told: 0 };
        thread::Builder::new("update: work").stack_bytes(STACK_BYTES).spawn(move || work.run(&to_do, &done))?;
        Ok(Self { jobs, answers, shared, open: 0 })
    }

    /// Whether it has something to do.
    pub fn is_at_work(&self) -> bool {
        self.open > 0
    }

    /// Has it do this, behind what it is at. Work that was stopped has to have its answer
    /// before: it would go on.
    pub fn begin(&mut self, job: Job) {
        self.shared.stops.store(GOES_ON, Ordering::Release);
        *self.shared.far.lock() = Far::default();
        // The thread is there as long as this end of the channel is.
        self.open += usize::from(self.jobs.send(job).is_ok());
    }

    /// Has it stop at the next place where nothing is left behind. An answer comes all the
    /// same. `false` if all of it is as good as done: then it is too late.
    pub fn stop(&self) -> bool {
        self.shared.settle(STOPS)
    }

    pub fn far(&self) -> Far {
        self.shared.far.lock().clone()
    }

    /// Whether all of it is as good as done, so that nothing can stop it any more.
    pub fn is_too_late(&self) -> bool {
        self.shared.stops.load(Ordering::Acquire) == TOO_LATE
    }

    /// What came of a job, each once.
    pub fn answer(&mut self) -> Option<Answer> {
        self.answer_within(0)
    }

    fn answer_within(&mut self, milliseconds: u64) -> Option<Answer> {
        let answer = self.answers.recv_for(milliseconds).ok()?;
        self.open = self.open.saturating_sub(1);
        Some(answer)
    }

    /// Before the program ends, when the work was told to stop: what was begun on the disk is
    /// put in order, for which it has so many milliseconds.
    pub fn end(mut self, milliseconds: u64) {
        while self.is_at_work() && self.answer_within(milliseconds).is_some() {}
    }
}

/// What the thread has at hand.
pub struct Work {
    shared: Arc<Shared>,
    window: Poster,
    /// When the window last heard how far it is.
    told: u64,
}

impl Work {
    fn run(mut self, jobs: &Receiver<Job>, answers: &Sender<Answer>) {
        for job in jobs.iter() {
            let answer = match job {
                Job::Look => look(),
                Job::Check(file) => self.check(&file),
                Job::Take(file, update) => Answer::Taken(self.take(&file, &update)),
                Job::GoBack(version) => Answer::WentBack(go_back(&version)),
                Job::Ask => Answer::Asked(catalogue::fetch(&mut || !self.is_to_stop())),
                Job::Bring(system) => Answer::Brought(self.bring(&system)),
                Job::Install(order) => Answer::Installed(self.install(order)),
            };
            if answers.send(answer).is_err() {
                return;
            }
            // Whoever does not hear of it finds it with the next event.
            let _ = self.window.post(LOOK);
        }
    }

    /// Reads the update in a file, and looks whether it can be taken.
    fn read(&mut self, file: &str) -> Result<Update, NotTaken> {
        // What is before the files in it is a few kilobytes.
        let all = files::metadata(file).map_or(0, |found| found.size);
        patiently(|| update::check_file(file, |_, done| self.goes_on(Far { done, all, ..Far::default() })))
    }

    fn check(&mut self, file: &str) -> Answer {
        let mut checked = self.read(file);
        if let Err(NotTaken::NotEntered(NotEntered::System(error))) = &checked
            && rights::needs_administrator(*error)
        {
            // The one who is asked reads which version it is about.
            match update::known(file) {
                Ok(known) => return Answer::NeedsAdministrator(known.head.description.version),
                Err(why) => checked = Err(why),
            }
        }
        if let Err(why) = &checked {
            log_refusal(file, why);
        }
        Answer::Checked(checked)
    }

    fn take(&mut self, file: &str, update: &Update) -> Result<(), NotTaken> {
        let head = &update.update.head;
        let mut last = (Stage::Checking, String::new());
        let mut progress = |stage, name: &str, done| {
            if last.0 != stage || last.1 != name {
                test_line!("update", "{} {name}", what_it_does(stage));
                last = (stage, name.into());
            }
            let before = if stage == Stage::Writing { 0 } else { head.bytes };
            self.goes_on(Far { done: before + done, all: 2 * head.bytes, what: name.into(), step: Some(Step::Takes(stage)) })
        };
        // The partition is asked for before anything is written.
        let taken = patiently(|| update::take_file(file, update, &mut progress));
        match &taken {
            Ok(()) => log_prepared(&head.description.version, head.files.len(), head.bytes),
            Err(why) => log_refusal(file, why),
        }
        taken
    }

    /// Fetches the update that the catalogue names, and looks whether it can be taken. An
    /// administrator has allowed that before.
    fn bring(&mut self, system: &SystemVersion) -> Result<(String, Result<Update, NotTaken>), NotFetched> {
        let name = format!("DuffOS {}", system.version);
        let mut progress =
            |done, all| self.goes_on(Far { done, all, what: name.clone(), step: Some(Step::Fetches) });
        let file = fetch::fetch(&system.file, &format!("DuffOS-{}.{}", system.version, update::ENDING), &mut progress)
            .inspect_err(|why| fetch::log_failure(&name, why))?;
        let checked = self.read(&file).inspect_err(|why| log_refusal(&file, why));
        Ok((file, checked))
    }

    pub fn is_to_stop(&self) -> bool {
        self.shared.stops.load(Ordering::Acquire) == STOPS
    }

    /// Writes down how far it is, and says whether it is to go on. Before the last part of an
    /// update that is asked for the last time.
    pub fn goes_on(&mut self, far: Far) -> bool {
        if far.step == Some(Step::Takes(Stage::Entering)) {
            return self.begin_the_last(far);
        }
        self.tell(far);
        !self.is_to_stop()
    }

    /// Begins with what cannot be stopped any more, if it was not stopped before. The window
    /// is told in any case: it has a button less.
    pub fn begin_the_last(&mut self, far: Far) -> bool {
        let goes_on = self.shared.settle(TOO_LATE);
        self.told = 0;
        self.tell(far);
        goes_on
    }

    /// Writes down how far it is, and has the window look at it now and then.
    pub fn tell(&mut self, far: Far) {
        *self.shared.far.lock() = far;
        let now = time::uptime_ms();
        if now.saturating_sub(self.told) >= EVERY_MS {
            self.told = now;
            let _ = self.window.post(LOOK);
        }
    }
}

/// Looks which versions there are. That stands on the partition the computer starts from,
/// which is everybody's: on a computer with accounts an administrator has to allow it. Until
/// one is asked for something, what the system tells everybody is enough.
fn look() -> Answer {
    match patiently(update::versions) {
        Err(NotEntered::System(error)) if rights::needs_administrator(error) => Answer::Glimpsed(glimpse()),
        looked => Answer::Looked(looked),
    }
}

/// What the system has read itself when it started.
fn glimpse() -> Result<Versions, NotEntered> {
    let info = boot::info().map_err(NotEntered::System)?;
    Ok(Versions { next: None, before: info.before, waiting: None, used: None, on_trial: None, failed: info.failed })
}

/// Does something with the partition the computer starts from, and does it again if somebody
/// else is there: the system is, for a moment, when it writes down that the start was a good
/// one.
fn patiently<T, E: IsInUse>(mut work: impl FnMut() -> Result<T, E>) -> Result<T, E> {
    for _ in 0..TRIES {
        match work() {
            Err(why) if why.is_in_use() => {
                let _ = time::sleep_ms(PAUSE_MS);
            }
            done => return done,
        }
    }
    work()
}

/// Whether it is only that somebody else is at the partition the computer starts from.
trait IsInUse {
    fn is_in_use(&self) -> bool;
}

impl IsInUse for NotEntered {
    fn is_in_use(&self) -> bool {
        *self == NotEntered::InUse
    }
}

impl IsInUse for NotTaken {
    fn is_in_use(&self) -> bool {
        *self == NotTaken::NotEntered(NotEntered::InUse)
    }
}

fn go_back(to: &str) -> Result<(), NotEntered> {
    let went = patiently(|| update::go_back(to));
    let runs = system::version();
    let _ = match &went {
        Ok(()) if to == runs => {
            system::write_log(LogLevel::Ok, &format!("DuffOS {to} is used from the next start on as well"))
        }
        Ok(()) => {
            // One that was only tried has taken nobody's place, and there is no way back to it.
            let stays = patiently(update::versions).is_ok_and(|now| now.before.as_ref() == Some(&runs));
            let what = if stays { "stays for going back" } else { "is not tried again" };
            system::write_log(LogLevel::Ok, &format!("DuffOS {to} is used again from the next start on; {runs} {what}"))
        }
        Err(why) => system::write_log(LogLevel::Warn, &format!("Update — no going back to DuffOS {to}: {why}")),
    };
    went
}
