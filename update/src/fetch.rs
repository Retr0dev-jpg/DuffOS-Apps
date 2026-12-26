//! Bringing a file that the catalogue names, an update or a package, to the folder for
//! downloads.
//!
//! The catalogue is signed and says how long the file is and which sum it has, so it does
//! not matter who it comes from, and over what: what is not that file to the last byte goes
//! again. A file that came in part stays, and the next attempt goes on where that one ended.
//! Nothing outlasts the program ([`clear`]); if the power goes, the next start of the system
//! takes it away.

use alloc::format;
use alloc::string::String;
use core::fmt;

use duffos_sdk::catalogue::{self, Download};
use duffos_sdk::lang::{Plain, Said, Say, Speaker, say, t};
use duffos_sdk::packages::{DOWNLOAD, Sha256, WORK};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::web::{self, FetchError, Options, Trouble};
use duffos_sdk::{Error, fs, test_line};

/// Bytes that are read at a time to make the sum.
const PIECE_BYTES: usize = 64 * 1024;
/// How a file is called that came in part, and the note beside it, behind its own name
/// ([`web::to_file`]).
const PART: &str = ".part";
const NOTE: &str = ".part.txt";

/// Why a file is not there. The text reads on after a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotFetched {
    /// The registry has no address any more.
    NoSource,
    /// The volume has not enough room for it.
    NoRoom { needs: u64, free: u64 },
    /// It cannot be kept, for this reason.
    Volume(Said),
    /// It did not come, or not to its end.
    Fetch(FetchError),
    /// This server sent something else.
    Other(String),
}

impl Say for NotFetched {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NotFetched::NoSource => say!(to, "there is no address any more to fetch it from"),
            NotFetched::NoRoom { needs, free } => say!(
                to,
                "it needs {needs} KB on the volume, and {free} KB are free",
                needs = Plain(needs.div_ceil(1024)),
                free = Plain(free / 1024)
            ),
            NotFetched::Volume(why) => why.say(to),
            NotFetched::Fetch(why) => why.say(to),
            NotFetched::Other(server) => {
                say!(to, "{server} sent something else than what the catalogue names", server = Plain(server))
            }
        }
    }
}

impl fmt::Display for NotFetched {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl NotFetched {
    /// Whether it is only that somebody wanted no more of it.
    pub fn is_stopped(&self) -> bool {
        *self == NotFetched::Fetch(FetchError::Stopped)
    }

    /// Whether the next file would not come either: it is not about this one.
    pub fn is_general(&self) -> bool {
        match self {
            NotFetched::Other(_) => false,
            NotFetched::Fetch(FetchError::Server { trouble, .. }) => {
                !matches!(trouble, Trouble::Status { .. } | Trouble::TooLong(_))
            }
            _ => true,
        }
    }
}

/// What became of a file that was to be fetched, for the log.
pub fn log_failure(name: &str, why: &NotFetched) {
    let level = if why.is_stopped() { LogLevel::Info } else { LogLevel::Warn };
    let _ = system::write_log(level, &format!("Update — {name} was not fetched: {why}"));
}

fn volume(what: &'static str, error: Error) -> NotFetched {
    NotFetched::Volume(Said::new(what, &[("path", &Plain(DOWNLOAD)), ("error", &fs::describe(error))]))
}

/// Where a file is that is called `name` in the folder for downloads.
fn path_of(name: &str) -> String {
    format!("{DOWNLOAD}/{name}")
}

/// How many bytes of a file are still to come: less than all of it if an earlier attempt has
/// left something.
pub fn missing(file: &Download, name: &str) -> u64 {
    let path = path_of(name);
    let size = |path: &str| fs::metadata(path).map_or(0, |found| found.size);
    file.bytes.saturating_sub(size(&path).max(size(&format!("{path}{PART}"))))
}

/// Whether the volume has room for so many bytes.
pub fn has_room(needs: u64) -> Result<(), NotFetched> {
    let room = fs::volume().map_err(|error| volume(t!("{path} cannot be looked at: {error}"), error))?;
    match needs > room.free_bytes {
        true => Err(NotFetched::NoRoom { needs, free: room.free_bytes }),
        false => Ok(()),
    }
}

/// Fetches a file and holds it against its sum. It is called `name` in the folder for
/// downloads. `progress` is told how many bytes are there, of how many, and says whether to
/// go on. Returns the path.
pub fn fetch(file: &Download, name: &str, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<String, NotFetched> {
    let address = catalogue::address(file).ok_or(NotFetched::NoSource)?;
    let path = path_of(name);
    // An earlier attempt may have brought it, and ended with the next one.
    if fs::metadata(&path).is_ok() {
        match is_right(&path, file, &mut || progress(file.bytes, file.bytes)) {
            Some(true) => {
                test_line!("update", "has {name} already");
                return Ok(path);
            }
            Some(false) => forget(&path),
            None => return Err(NotFetched::Fetch(FetchError::Stopped)),
        }
    }
    for folder in [WORK, DOWNLOAD] {
        match fs::create_dir(folder) {
            Ok(()) | Err(Error::AlreadyExists) => {}
            Err(error) => return Err(volume(t!("{path} cannot be made: {error}"), error)),
        }
    }
    has_room(missing(file, name))?;
    test_line!("update", "fetches {address}");
    // Before the window closes, the user is asked whether the fetching is to end.
    let options = Options { beside: true, ..Options::up_to(file.bytes) };
    let mut watch = |now: &web::Progress| progress(now.done, file.bytes);
    let other = |address: &str| NotFetched::Other(catalogue::server_of(address));
    let done = match web::to_file(&address, &path, &options, &mut watch) {
        Ok(done) => done,
        // Longer than it is to be: it goes on for ever, or it is something else.
        Err(FetchError::Server { trouble: Trouble::TooLong(_), .. }) => {
            forget(&path);
            return Err(other(&address));
        }
        Err(why) => return Err(NotFetched::Fetch(why)),
    };
    match is_right(&path, file, &mut || progress(file.bytes, file.bytes)) {
        Some(true) => Ok(path),
        Some(false) => {
            // There is nothing in it that could be gone on with.
            forget(&path);
            Err(other(&done.url))
        }
        None => Err(NotFetched::Fetch(FetchError::Stopped)),
    }
}

/// Whether the file at `path` is the one that the catalogue names; `None` if it was to be
/// left. One that cannot be read is none.
fn is_right(path: &str, file: &Download, goes_on: &mut dyn FnMut() -> bool) -> Option<bool> {
    let mut sum = Sha256::new();
    let mut room = alloc::vec![0; PIECE_BYTES];
    let mut done = 0;
    loop {
        if !goes_on() {
            return None;
        }
        match fs::read_at(path, done, &mut room) {
            Ok(0) => return Some(done == file.bytes && sum.finish() == file.sum),
            Ok(count) => {
                sum.update(&room[..count]);
                done += count as u64;
            }
            Err(_) => return Some(false),
        }
    }
}

/// Removes a file that was fetched, and what there is of it if it came in part.
pub fn forget(path: &str) {
    for ending in ["", PART, NOTE] {
        // What is not there need not go.
        let _ = fs::remove(&format!("{path}{ending}"));
    }
}

/// Removes everything that was fetched. What cannot be removed now the next start of the
/// system takes away.
pub fn clear() {
    for entry in fs::list(DOWNLOAD).unwrap_or_default() {
        let _ = fs::remove(&format!("{DOWNLOAD}/{}", entry.name));
    }
    let _ = fs::remove(DOWNLOAD);
}
