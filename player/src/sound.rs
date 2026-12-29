//! The thread that plays: it opens the files, is a second ahead with reading them, and
//! hands the sound to the system.
//!
//! The window says what the user wants ([`Order`]) and never waits for it. What there is to
//! show lies ready for it ([`Seen`]), and an event says when that is something else.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_explorer::row::Row;
use duffos_fs::block::BlockError;
use duffos_player::deck::{Count, Sink};
use duffos_player::list::{List, Repeat};
use duffos_player::player::{Files, Player, Shown};
use duffos_player::{Bytes, MediaError, Source, Stop};
use duffos_sdk::files::{self as fs, FsError, Metadata, path};
use duffos_sdk::follow::Follower;
use duffos_sdk::gui::window::Poster;
use duffos_sdk::programs::types;
use duffos_sdk::sound::{Frame, Output, RATE};
use duffos_sdk::sync::{Mutex, NoValue, Receiver, Sender, channel};
use duffos_sdk::{Error, thread, time, volumes};

use super::cover::{self, Cover, Wrapped};

/// The endings of the files that are played one after the other.
pub const ENDINGS: &str = "wav, flac, mp3, ogg, oga";
/// The tables of a decoder lie on the stack while a file is opened.
const STACK_BYTES: u64 = 256 * 1024;
/// How often the window hears how far the song is while a lot has to be read at once.
const LEAVE_MS: u64 = 200;

/// What the window wants.
pub enum Order {
    /// This file, and behind it the others of its folder.
    Open(String),
    /// These files, and those that are in these folders.
    Take(Vec<String>),
    /// This file of the list.
    Play(String),
    /// Stop for a while, or go on.
    Toggle,
    Next,
    Previous,
    Stop,
    /// This place, in milliseconds, in this song. If another one is heard by now, that was
    /// not the one that was meant.
    Seek(String, u64),
    Repeat(Repeat),
    /// So loud, 0 to 100.
    Level(u8),
    /// The files of the folder may be others by now.
    Look,
}

impl Order {
    /// Whether another song is wanted: then nobody waits any more for the one that is
    /// being opened.
    pub fn calls_off(&self) -> bool {
        matches!(self, Self::Open(_) | Self::Take(_) | Self::Play(_) | Self::Next | Self::Previous | Self::Stop)
    }
}

/// Why a file cannot be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Disk(FsError),
    Media(MediaError),
}

/// What there is to be seen.
#[derive(Clone)]
pub struct Seen {
    pub list: Arc<List>,
    pub shown: Shown<Why, Error>,
    /// There is a device that plays.
    pub is_heard: bool,
    /// A folder that was opened, and nothing in it can be played.
    pub nothing_in: Option<String>,
    /// The file that is being opened just now, be it because the user wants it or ahead of
    /// time.
    pub opening: Option<String>,
    /// The covers of the last songs that have one.
    pub covers: Vec<Arc<Cover>>,
    /// How many orders were followed.
    pub orders: u64,
}

/// The orders that call off the opening of a file: how many were given, and how many of
/// them the thread has read.
#[derive(Default)]
struct Calls {
    given: AtomicU64,
    read: AtomicU64,
    /// A file is being opened.
    is_opening: AtomicBool,
}

/// The way to the thread.
pub struct Sound {
    orders: Sender<Order>,
    seen: Arc<Mutex<Seen>>,
    calls: Arc<Calls>,
}

impl Sound {
    /// Starts the thread. It tells `window` when there is something else to be seen.
    pub fn start(window: Poster, level: u8, repeat: Repeat) -> Result<Self, Error> {
        let (orders, to_do) = channel();
        let nothing = Seen {
            list: Arc::default(),
            shown: Shown::default(),
            is_heard: true,
            nothing_in: None,
            opening: None,
            covers: Vec::new(),
            orders: 0,
        };
        let (seen, calls) = (Arc::new(Mutex::new(nothing)), Arc::new(Calls::default()));
        // Without it there is no cover, and that is all.
        let covers = cover::start(window, seen.clone()).ok();
        let disk = Disk { calls: calls.clone(), trouble: Arc::default(), seen: seen.clone(), covers };
        let mut player = Player::new(Stream { output: None, level }, disk);
        player.set_repeat(repeat);
        let work = Work { player, seen: seen.clone(), calls: calls.clone(), window, folder: None };
        thread::Builder::new("player: sound").stack_bytes(STACK_BYTES).spawn(move || work.run(&to_do))?;
        Ok(Self { orders, seen, calls })
    }

    pub fn tell(&self, order: Order) {
        if order.calls_off() {
            self.calls.given.fetch_add(1, Ordering::AcqRel);
        }
        // The thread is there as long as this end of the channel is.
        let _ = self.orders.send(order);
    }

    pub fn seen(&self) -> Seen {
        self.seen.lock().clone()
    }
}

/// What the thread has.
struct Work {
    player: Player<Stream, Disk>,
    seen: Arc<Mutex<Seen>>,
    calls: Arc<Calls>,
    window: Poster,
    /// The folder that the list is of, and what says that there may be other files in it by now.
    folder: Option<(String, Follower)>,
}

impl Work {
    fn run(mut self, orders: &Receiver<Order>) {
        let mut rest = None;
        let mut told = time::uptime_ms();
        loop {
            let order = match rest {
                Some(milliseconds) => orders.recv_for(milliseconds),
                None => orders.recv().ok_or(NoValue::Ever),
            };
            match order {
                Ok(order) => {
                    self.follow(order);
                    self.leave(1);
                }
                Err(NoValue::Yet) => {}
                Err(NoValue::Ever) => return,
            }
            rest = self.player.work();
            // On a slow computer it may be long before there is enough to rest.
            if rest != Some(0) || time::uptime_ms() >= told + LEAVE_MS {
                self.leave(0);
                told = time::uptime_ms();
            }
        }
    }

    /// Leaves for the window what there is to be seen, after so many more orders.
    fn leave(&mut self, orders: u64) {
        let shown = self.player.shown();
        let is_heard = self.player.sink().is_heard();
        let mut seen = self.seen.lock();
        let is_other = orders > 0 || is_heard != seen.is_heard || !shown.is_same_but_time(&seen.shown) || *seen.list != *self.player.list();
        (seen.shown, seen.is_heard) = (shown, is_heard);
        seen.orders += orders;
        if *seen.list != *self.player.list() {
            seen.list = Arc::new(self.player.list().clone());
        }
        drop(seen);
        if is_other {
            // If the window has not even looked at what was said before, it finds this too.
            let _ = self.window.post(0);
        }
    }

    fn follow(&mut self, order: Order) {
        if order.calls_off() {
            self.calls.read.fetch_add(1, Ordering::AcqRel);
            self.seen.lock().nothing_in = None;
        }
        match order {
            Order::Open(file) => self.open(&file),
            Order::Take(paths) => self.take(&paths),
            Order::Play(file) => {
                if let Some(at) = self.player.list().find(&file) {
                    self.player.play(at);
                }
            }
            Order::Toggle => self.player.toggle(),
            Order::Next => self.player.next(),
            Order::Previous => self.player.previous(),
            Order::Stop => self.player.stop(),
            Order::Seek(file, ms) => {
                if self.player.shown().path.as_ref() == Some(&file) {
                    self.player.seek(ms);
                }
            }
            Order::Repeat(repeat) => self.player.set_repeat(repeat),
            Order::Level(level) => self.player.sink_mut().set_level(level),
            Order::Look => self.look(),
        }
    }

    /// Plays a file. The others of its folder come before and behind it.
    fn open(&mut self, file: &str) {
        // As the folder calls it, whatever letters it was asked for in.
        let found = fs::metadata(file);
        if found.as_ref().is_ok_and(|found| found.is_dir) {
            return self.take(&[String::from(file)]);
        }
        let folder = path::parent(file);
        let file = found.map_or_else(|_| String::from(file), |found| path::join(folder, &found.name));
        let mut follower = Follower::new();
        follower.look_at([folder]);
        let others = songs_in(folder, &mut follower).unwrap_or_default();
        self.folder = Some((folder.into(), follower));
        // It was opened by name, whatever that ends with; or it is not there, and he is told.
        self.player.set_list(with(&file, others));
        self.player.play(self.player.list().find(&file).unwrap_or(0));
    }

    /// Plays what was let go over the window, from the first one on.
    fn take(&mut self, paths: &[String]) {
        let mut files = Vec::new();
        for one in paths {
            match fs::metadata(one) {
                Ok(found) if found.is_dir => files.extend(songs_of(one)),
                _ => files.push(one.clone()),
            }
        }
        // What there is goes on if there is nothing in its place.
        if files.is_empty() {
            self.seen.lock().nothing_in = paths.first().map(|one| path::file_name(one).unwrap_or(one).into());
            return;
        }
        self.folder = None;
        self.player.set_list(files);
        self.player.play(0);
    }

    /// Somebody may have put something into the folder, or have deleted it.
    fn look(&mut self) {
        let Some((folder, follower)) = &mut self.folder else { return };
        if !follower.has_news() {
            return;
        }
        let mut now = Follower::new();
        now.look_at([folder.as_str()]);
        let mut files = match songs_in(folder, &mut now) {
            Ok(files) => files,
            // The folder was deleted.
            Err(FsError::NotFound) if volumes::of(folder).is_ok() => Vec::new(),
            // Its disk was taken out, is being checked or does not answer. That says nothing
            // about the files: the list stays, and they can be played when the disk is back.
            Err(_) => return,
        };
        *follower = now;
        // The one that is played may have a name that ends otherwise than those of songs.
        let list = self.player.list();
        if let Some(file) = list.current().and_then(|at| list.path(at)).filter(|file| fs::metadata(file).is_ok()) {
            files = with(file, files);
        }
        self.player.set_list(files);
    }
}

/// The songs of a folder, as far as it can be read. `follower`, which looks at that folder, hears of what cannot.
fn songs_in(folder: &str, follower: &mut Follower) -> Result<Vec<String>, FsError> {
    let listing = fs::list_readable(folder).inspect_err(|error| follower.was_refused(*error))?;
    if let Some(why) = listing.missing {
        follower.was_refused(why);
    }
    Ok(songs_among(folder, listing.entries))
}

/// The files with this one, in front if it is not among them.
fn with(file: &str, mut files: Vec<String>) -> Vec<String> {
    if !files.iter().any(|other| other == file) {
        files.insert(0, file.into());
    }
    files
}

/// The files of a folder that are played, in the order in which the File Explorer has them.
fn songs_of(folder: &str) -> Vec<String> {
    songs_among(folder, fs::list_readable(folder).map(|listing| listing.entries).unwrap_or_default())
}

fn songs_among(folder: &str, entries: Vec<Metadata>) -> Vec<String> {
    let row = Row::of(entries, |name| types::claims(ENDINGS, &types::ending(name)));
    row.names().map(|name| path::join(folder, name)).collect()
}

/// The sound of this program. It is opened when something is played for the first time.
struct Stream {
    output: Option<Output>,
    level: u8,
}

impl Stream {
    fn output(&mut self) -> Result<&mut Output, Error> {
        if self.output.is_none() {
            let output = Output::open(RATE, 2)?;
            output.set_level(self.level)?;
            self.output = Some(output);
        }
        self.output.as_mut().ok_or(Error::BadHandle)
    }

    fn set_level(&mut self, level: u8) {
        self.level = level;
        if let Some(output) = &self.output {
            // It only fails if there is no such sound any more, and then so does the rest.
            let _ = output.set_level(level);
        }
    }

    fn is_heard(&self) -> bool {
        let state = self.output.as_ref().and_then(|output| output.state().ok());
        state.is_none_or(|state| state.is_heard)
    }
}

impl Sink for Stream {
    type Error = Error;

    fn count(&self) -> Result<Count, Error> {
        let Some(output) = &self.output else { return Ok(Count::default()) };
        output.state().map(|state| Count { heard: state.heard, waiting: state.waiting })
    }

    fn write(&mut self, frames: &[Frame]) -> Result<(), Error> {
        self.output()?.write_frames(frames)
    }

    fn throw_away(&mut self) -> Result<(), Error> {
        self.output.as_mut().map_or(Ok(()), Output::throw_away)
    }

    fn pause(&mut self) -> Result<(), Error> {
        self.output()?.pause()
    }

    fn go_on(&mut self) -> Result<(), Error> {
        self.output()?.go_on()
    }
}

/// The files, as the thread opens them.
struct Disk {
    calls: Arc<Calls>,
    /// Why the last file could not be read any further.
    trouble: Arc<Mutex<Option<FsError>>>,
    /// Where the window looks for what is being opened.
    seen: Arc<Mutex<Seen>>,
    /// Whoever unwraps the covers.
    covers: Option<Sender<Wrapped>>,
}

impl Files for Disk {
    type Why = Why;

    fn open(&mut self, path: &str) -> Result<Box<dyn Source>, Option<Why>> {
        let found = fs::metadata(path).map_err(|error| Some(Why::Disk(with_the_disk(path, error))))?;
        if found.is_dir {
            return Err(Some(Why::Disk(FsError::IsAFolder)));
        }
        *self.trouble.lock() = None;
        let file = File { path: path.into(), size: found.size, calls: self.calls.clone(), trouble: self.trouble.clone() };
        self.seen.lock().opening = Some(path.into());
        self.calls.is_opening.store(true, Ordering::Release);
        let result = duffos_player::open(Box::new(file));
        self.calls.is_opening.store(false, Ordering::Release);
        self.seen.lock().opening = None;
        match result {
            Ok(mut source) => {
                if let Some(covers) = &self.covers
                    && let Ok(Some(bytes)) = source.cover(cover::MAX_BYTES)
                {
                    let _ = covers.send(Wrapped { path: path.into(), bytes });
                }
                Ok(source)
            }
            // The disk has said nothing, so it was called off.
            Err(MediaError::Stopped) if self.trouble.lock().is_none() => Err(None),
            Err(error) => Err(Some(self.why(error))),
        }
    }

    fn why(&mut self, error: MediaError) -> Why {
        match (error, self.trouble.lock().take()) {
            (MediaError::Stopped, Some(trouble)) => Why::Disk(trouble),
            _ => Why::Media(error),
        }
    }

    fn may_be_over(why: &Why) -> bool {
        matches!(why, Why::Disk(_))
    }

    fn is_gone(why: &Why) -> bool {
        matches!(why, Why::Disk(FsError::NotMounted | FsError::Disk(BlockError::Removed)))
    }
}

/// What went wrong with a file, or with its disk: a few seconds after that was taken out the system
/// only says that there is no such file.
fn with_the_disk(path: &str, error: FsError) -> FsError {
    match volumes::of(path) {
        Err(Error::NotFound | Error::DiskRemoved) => FsError::Disk(BlockError::Removed),
        _ => error,
    }
}

/// A file, read where it is needed.
struct File {
    path: String,
    size: u64,
    calls: Arc<Calls>,
    trouble: Arc<Mutex<Option<FsError>>>,
}

impl Bytes for File {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&mut self, at: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        let is_called_off = self.calls.given.load(Ordering::Acquire) != self.calls.read.load(Ordering::Acquire);
        if is_called_off && self.calls.is_opening.load(Ordering::Acquire) {
            return Err(Stop);
        }
        fs::read_at(&self.path, at, buffer).map_err(|error| {
            *self.trouble.lock() = Some(with_the_disk(&self.path, error));
            Stop
        })
    }
}
