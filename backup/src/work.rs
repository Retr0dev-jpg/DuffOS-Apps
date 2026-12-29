//! What is done with the backups: made, checked, taken away, read and put back. Each is one
//! function that waits for its disks, so it is called on a thread of its own by the window
//! ([`Running`]), and just like that where there is no window.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_backup::{
    Answer, BackupError, Checked, Done, Name, Place, Progress, Removed, Restored, Snapshot, Step, Store, Taken, Trouble, Wanted,
    What, extras, plan,
};
use duffos_fs::path;
use duffos_sdk::files::{self, FsError, Timestamp};
use duffos_sdk::gui::window::Poster;
use duffos_sdk::lang::said;
use duffos_sdk::registry::{self, key};
use duffos_sdk::sync::{Condvar, Mutex};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::{Error, packages, time, users, volumes};

use crate::lock;
use crate::place::{Here, Opening, is_in, open_volumes_of, values};
use crate::tree::Tree;

/// The window hears of it no more often than this. With many small files each step has something
/// new to show, and drawing it would take longer than the work.
const TELL_MS: u64 = 250;
/// The top of the volume of the system, for work with files that can be anywhere.
const ANYWHERE: &str = path::ROOT;

/// Something that somebody wants done.
pub enum Job {
    BackUp,
    /// The same, if it is still due when nobody else is at work any more.
    BackUpIfDue,
    /// The pieces that are damaged no longer count, and what they were in is copied anew.
    MendAndBackUp(Checked),
    Check,
    Delete(Vec<Name>),
    Read(Name),
    /// The list of the programs that were installed.
    Programs(Arc<Snapshot>),
    Restore {
        snapshot: Arc<Snapshot>,
        wish: Wish,
        /// The folder it goes into, or where it was.
        folder: Option<String>,
    },
}

/// What is put back of a backup.
#[derive(Clone, PartialEq, Eq)]
pub enum Wish {
    /// All files, and the settings if they are wanted too.
    Everything { settings: bool },
    /// A file, or a folder with all that is in it.
    Thing(String),
    Settings,
}

/// What came of it.
pub enum Outcome {
    /// Nothing was begun, because another Backup is at work or has just done it.
    NotBegun,
    BackedUp(Result<BackedUp, BackupError>),
    Checked(Result<Checked, BackupError>),
    Deleted(Result<Removed, BackupError>),
    Read(Result<Snapshot, BackupError>),
    Programs(Result<Vec<extras::Program>, Trouble>),
    Restored {
        restored: Restored,
        end: Result<(), BackupError>,
        settings: Option<Result<Settings, Trouble>>,
    },
}

/// A backup that was made.
pub struct BackedUp {
    pub done: Done,
    /// The volumes with the files that are damaged. A folder there names what can still be found
    /// of it, and nobody can say what is missing.
    pub damaged: Vec<String>,
}

/// How many settings were put back, and how many the system did not take.
#[derive(Clone, Copy, Default)]
pub struct Settings {
    pub written: usize,
    pub refused: usize,
}

/// Everybody can read the log. It has numbers, and no names: neither those of files nor those
/// that somebody gives to a disk.
pub fn log(level: LogLevel, text: &str) {
    let _ = system::write_log(level, text);
}

type Say<'a> = &'a mut dyn FnMut(Progress<'_>) -> bool;
type Ask<'a> = &'a mut dyn FnMut(&Taken<'_>) -> Answer;

/// What goes into a backup beside the files.
fn beside(here: &Here) -> [(&'static str, String); 2] {
    let settings = extras::settings_text(&values(here.scope.branches()));
    let programs = packages::installed().into_iter();
    let programs: Vec<extras::Program> =
        programs.map(|program| extras::Program { title: format!("{} {}", program.name, program.version), id: program.id }).collect();
    [(extras::SETTINGS, settings), (extras::PROGRAMS, extras::programs_text(&programs))]
}

/// The volumes with any of `paths` that are known to be damaged, or on which something was damaged
/// or could not be read by the disk.
fn damaged_among(paths: &[String], done: &Done) -> Vec<String> {
    let mut names = Vec::new();
    let known = paths.iter().filter_map(|path| volumes::of(path).ok()).filter(|volume| volume.is_damaged);
    let unread = done.unread.iter().chain(&done.cut).filter(|(_, why)| why.is_of_one_place());
    for volume in known.chain(unread.filter_map(|(path, _)| volumes::of(path).ok())) {
        let name = String::from(volume.title());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn back_up(here: &mut Here, store: &str, opening: Opening, say: Say<'_>) -> Result<BackedUp, BackupError> {
    let begun = time::uptime_ms();
    let mut target = Tree::at(store);
    let paths = here.scope.paths(&here.choice.folders);
    let without = here.scope.without(target.top(), &paths);
    open_volumes_of(paths.iter().map(String::as_str), opening);
    let mut source = Tree::at(ANYWHERE);
    let plan = plan(&mut source, &What { paths: &paths, without: &without })?;
    log(LogLevel::Info, &format!("Backing up {} files, {} KB", plan.files, plan.bytes.div_ceil(1024)));
    let beside = beside(here);
    let extras: Vec<(&str, &[u8])> = beside.iter().map(|(name, text)| (*name, text.as_bytes())).collect();
    let now = files::clock();
    let mut store = Store::open(&mut target, store);
    let done = store.back_up(&mut source, &plan, &extras, now, say)?;
    // That a disk is damaged is often found when it is read.
    let damaged = damaged_among(&paths, &done);
    // What cannot be tidied up this time is tidied up the next time. Nor is it when files are
    // missing from the new backup: the old ones may be all there is of them.
    let removed = if damaged.is_empty() { store.thin(now).unwrap_or_default() } else { Removed::default() };
    let Done { files, unchanged, written, torn, unread, cut, untidy, .. } = &done;
    log(
        if damaged.is_empty() { LogLevel::Ok } else { LogLevel::Warn },
        &format!(
            "Backed up {files} files in {} ms: {unchanged} were known, {} KB are new; {} were being changed, {} could not be read; \
             {} old backups removed{}{}",
            time::uptime_ms() - begun,
            written.div_ceil(1024),
            torn.len(),
            unread.len() + cut.len(),
            removed.names.len(),
            if untidy.is_some() { "; what is not needed any more is still there" } else { "" },
            if damaged.is_empty() { "" } else { "; the disk with the files is damaged, and more of them can be missing" }
        ),
    );
    let mut choice = here.choice.clone();
    (choice.last, choice.told) = (Some(now), None);
    if let Err(error) = here.save(choice) {
        log(LogLevel::Warn, &format!("When the last backup was made could not be noted — {error}"));
    }
    Ok(BackedUp { done, damaged })
}

fn check(store: &str, say: Say<'_>) -> Result<Checked, BackupError> {
    let checked = Store::open(&mut Tree::at(store), store).check(say)?;
    let damaged: usize = checked.snapshots.iter().map(|snapshot| snapshot.damaged.len()).sum();
    log(
        if checked.is_good() { LogLevel::Ok } else { LogLevel::Warn },
        &format!(
            "Checked {} backups, {} pieces: {} pieces are damaged, and {damaged} files with them",
            checked.snapshots.len(),
            checked.pieces,
            checked.bad_pieces()
        ),
    );
    Ok(checked)
}

/// The text of something in a backup that is no file.
fn extra(store: &str, snapshot: &Snapshot, name: &str) -> Result<String, Trouble> {
    let thing = snapshot.get(name).ok_or(Trouble::Missing)?;
    let text = Store::open(&mut Tree::at(store), store).contents(thing)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// Puts the settings of a backup in the place of those there are now. What the backup does not
/// name stays as it is.
fn put_back_settings(store: &str, snapshot: &Snapshot) -> Result<Settings, Trouble> {
    let settings = extras::read_settings(&extra(store, snapshot, extras::SETTINGS)?);
    let is_everybodys = |(key, _): &(String, _)| key::place(key).is_ok_and(|(branch, _)| branch == key::SYSTEM);
    let mut result = Settings::default();
    // The question comes before the first of them, and once.
    if users::has_accounts()
        && settings.iter().any(is_everybodys)
        && duffos_sdk::rights::as_administrator(&said!("Put back the settings of the computer")).is_err()
    {
        result.refused = settings.len();
        return Ok(result);
    }
    for (key, value) in &settings {
        match registry::write(key, value) {
            Ok(_) => result.written += 1,
            Err(_) => result.refused += 1,
        }
    }
    log(LogLevel::Ok, &format!("Put back {} settings, {} were refused", result.written, result.refused));
    Ok(result)
}

fn restore(
    store: &str,
    snapshot: &Snapshot,
    paths: &[String],
    folder: Option<&str>,
    restored: &mut Restored,
    ask: Ask<'_>,
    say: Say<'_>,
) -> Result<(), BackupError> {
    let place = folder.map_or(Place::Back, Place::Folder);
    if folder.is_none() {
        let is_wanted = |path: &str| paths.is_empty() || paths.iter().any(|wanted| is_in(path, wanted));
        let files = snapshot.things.iter().map(|thing| thing.path.as_str());
        open_volumes_of(files.filter(|path| is_wanted(path)), Opening::Asking);
    }
    let mut target = Tree::at(folder.unwrap_or(ANYWHERE)).asking(said!("Restore files from a backup"));
    let end = Store::open(&mut Tree::at(store), store).restore(snapshot, &Wanted { paths, place }, &mut target, ask, say, restored);
    let Restored { files, folders, same, skipped, damaged, failed, .. } = &*restored;
    log(
        if end.is_ok() && damaged.is_empty() && failed.is_empty() { LogLevel::Ok } else { LogLevel::Warn },
        &format!(
            "Restored {files} files and {folders} folders: {same} were there already, {skipped} were left as they are, {} are damaged \
             in the backup, {} could not be written{}",
            damaged.len(),
            failed.len(),
            if end.is_ok() { "" } else { "; not finished" }
        ),
    );
    end
}

/// Does it, and comes back when it is done. `store` is the folder with the backups.
pub fn run(job: &Job, here: &mut Here, store: &str, ask: Ask<'_>, say: Say<'_>) -> Outcome {
    // Whoever only looks into a backup is in nobody's way.
    let only_reads = matches!(job, Job::Read(_) | Job::Programs(_));
    let at_work = if only_reads { None } else { lock::take() };
    if at_work.is_none() && !only_reads {
        log(LogLevel::Warn, "Nothing was done with the backups: another program is at work with them");
        return Outcome::NotBegun;
    }
    let result = match job {
        Job::BackUpIfDue if !Here::read(false).choice.is_due(files::clock()) => return Outcome::NotBegun,
        Job::BackUpIfDue => Outcome::BackedUp(back_up(here, store, Opening::Quietly, say)),
        Job::BackUp => Outcome::BackedUp(back_up(here, store, Opening::Asking, say)),
        Job::MendAndBackUp(checked) => {
            let mended = Store::open(&mut Tree::at(store), store).set_aside(checked);
            Outcome::BackedUp(mended.and_then(|()| back_up(here, store, Opening::Asking, say)))
        }
        Job::Check => Outcome::Checked(check(store, say)),
        Job::Delete(names) => {
            let removed = Store::open(&mut Tree::at(store), store).remove(names);
            if let Ok(removed) = &removed {
                log(LogLevel::Ok, &format!("Removed {} backups, {} KB", removed.names.len(), removed.bytes.div_ceil(1024)));
            }
            Outcome::Deleted(removed)
        }
        Job::Read(name) => Outcome::Read(Store::open(&mut Tree::at(store), store).read(*name)),
        Job::Programs(snapshot) => {
            Outcome::Programs(extra(store, snapshot, extras::PROGRAMS).map(|text| extras::read_programs(&text)))
        }
        Job::Restore { snapshot, wish, folder } => {
            let mut restored = Restored::default();
            let mut files = |paths: &[String]| restore(store, snapshot, paths, folder.as_deref(), &mut restored, ask, say);
            let end = match wish {
                Wish::Everything { .. } => files(&[]),
                Wish::Thing(path) => files(core::slice::from_ref(path)),
                Wish::Settings => Ok(()),
            };
            let has_settings = matches!(wish, Wish::Settings | Wish::Everything { settings: true });
            let settings = (has_settings && end.is_ok()).then(|| put_back_settings(store, snapshot));
            Outcome::Restored { restored, end, settings }
        }
    };
    let error = match &result {
        Outcome::BackedUp(Err(error)) | Outcome::Checked(Err(error)) | Outcome::Deleted(Err(error)) => Some(error),
        Outcome::Read(Err(error)) | Outcome::Restored { end: Err(error), .. } => Some(error),
        _ => None,
    };
    if let Some(error) = error {
        log(LogLevel::Warn, &format!("The work with the backups came to nothing — {}", without_names(error)));
    }
    result
}

/// What went wrong, for the log.
fn without_names(error: &BackupError) -> String {
    match error {
        BackupError::NotThere(_) => "a folder that was chosen is not there".into(),
        BackupError::Source(_, error) => format!("the files cannot be read: {error}"),
        BackupError::Store(_, error) => format!("the disk with the backups fails: {error}"),
        BackupError::Target(_, error) => format!("the files cannot be written: {error}"),
        other => format!("{other}"),
    }
}

// --- For the window ------------------------------------------------------------------

/// How far something is.
#[derive(Clone, Default)]
pub struct At {
    /// What is being done; nothing as long as the folders are looked through.
    pub step: Option<Step>,
    pub done: u64,
    pub total: u64,
    pub path: String,
}

/// A file has the name of one that is to be put back.
#[derive(Clone)]
pub struct Question {
    pub path: String,
    /// Length and time of the one that is there, and of the one in the backup.
    pub there: (u64, Option<Timestamp>),
    pub kept: (u64, Option<Timestamp>),
}

#[derive(Default)]
struct Talk {
    question: Option<Question>,
    /// What was answered, and whether that is for all that follow.
    answer: Option<(Answer, bool)>,
}

/// What the window and the thread tell each other.
struct Shared {
    at: Mutex<At>,
    stop: AtomicBool,
    talk: Mutex<Talk>,
    answered: Condvar,
    poster: Poster,
}

impl Shared {
    /// The window has something to show. If it has no room for another word, it finds all of it
    /// when it looks by itself.
    fn tell(&self) {
        let _ = self.poster.post(0);
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// Has the window ask, and waits for the answer.
    fn ask(&self, question: Question) -> (Answer, bool) {
        let mut talk = self.talk.lock();
        (talk.question, talk.answer) = (Some(question), None);
        self.tell();
        let mut talk = self.answered.wait_while(talk, |talk| talk.answer.is_none() && !self.is_stopped());
        talk.question = None;
        talk.answer.take().unwrap_or((Answer::Stop, true))
    }
}

/// Work that is under way.
pub struct Running {
    shared: Arc<Shared>,
    /// The folder with the backups that it is about.
    store: String,
    thread: JoinHandle<(Outcome, Here)>,
}

impl Running {
    /// Begins. The window of `poster` hears of every step and of the end.
    pub fn start(job: Job, mut here: Here, store: String, poster: Poster) -> Result<Self, Error> {
        let shared = Arc::new(Shared {
            at: Mutex::new(At::default()),
            stop: AtomicBool::new(false),
            talk: Mutex::new(Talk::default()),
            answered: Condvar::new(),
            poster,
        });
        let theirs = shared.clone();
        let folder = store.clone();
        let thread = thread::spawn("working on the backups", move || {
            let mut told = 0;
            let mut for_all = None;
            let outcome = run(
                &job,
                &mut here,
                &folder,
                &mut |taken| {
                    let (answer, is_for_all) = for_all.unwrap_or_else(|| {
                        theirs.ask(Question {
                            path: taken.path.into(),
                            there: (taken.there.size, taken.there.modified),
                            kept: (taken.kept.bytes, taken.kept.modified),
                        })
                    });
                    for_all = is_for_all.then_some((answer, true));
                    answer
                },
                &mut |progress| {
                    let now = time::uptime_ms();
                    if now >= told + TELL_MS {
                        told = now;
                        let Progress { step, done, total, path } = progress;
                        *theirs.at.lock() = At { step: Some(step), done, total, path: path.into() };
                        theirs.tell();
                    }
                    !theirs.is_stopped()
                },
            );
            theirs.tell();
            (outcome, here)
        })?;
        Ok(Self { shared, store, thread })
    }

    pub fn store(&self) -> &str {
        &self.store
    }

    pub fn at(&self) -> At {
        self.shared.at.lock().clone()
    }

    /// What the thread waits for an answer to.
    pub fn question(&self) -> Option<Question> {
        let talk = self.shared.talk.lock();
        talk.question.clone().filter(|_| talk.answer.is_none())
    }

    pub fn answer(&self, answer: Answer, is_for_all: bool) {
        self.shared.talk.lock().answer = Some((answer, is_for_all));
        self.shared.answered.notify_all();
    }

    pub fn stop(&self) {
        // Behind the lock, so that it does not come between the look and the waiting of the
        // other side.
        let _talk = self.shared.talk.lock();
        self.shared.stop.store(true, Ordering::Release);
        self.shared.answered.notify_all();
    }

    pub fn is_stopping(&self) -> bool {
        self.shared.is_stopped()
    }

    pub fn is_over(&self) -> bool {
        self.thread.is_finished()
    }

    /// Waits for the end, and says what came of it and what is chosen since.
    pub fn end(self) -> (Outcome, Here) {
        self.thread.join()
    }
}

/// Why nothing came of something, if it is that the disk with the backups was taken out.
pub fn is_gone(error: &BackupError) -> bool {
    use duffos_fs::block::BlockError;
    matches!(error, BackupError::Store(_, FsError::NotMounted | FsError::Disk(BlockError::Removed)))
}
