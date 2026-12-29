//! The disks, the way every program reaches them: through the file system
//! service.

use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_explorer::{Files, is_private};
use duffos_sdk::files::{self as fs, Access, FsError, Listing, Metadata, WriteMode};
use duffos_sdk::lang::{Said, Say, Speaker, shown};
use duffos_sdk::{Error, rights, users, volumes};

/// All volumes that are open, for the code that copies, moves and deletes.
pub struct Disk;

impl Files for Disk {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.list_readable(path)?.all()
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        let mut listing = fs::list_readable(path)?;
        // What is on the other volumes is not on that of the system, though its
        // paths lead there.
        volumes::hide_their_folder(path, &mut listing.entries);
        Ok(listing)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        fs::metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        fs::read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        fs::write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        fs::create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        fs::remove(path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        fs::rename(from, to)
    }

    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        fs::sync(path)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        fs::replace(from, to)
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        fs::access(path)
    }

    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        fs::set_access(path, owner, mode).map(drop)
    }
}

/// What an administrator is asked for. He reads all of it. The log, which everybody can read,
/// has the names in it only if they are nobody's own affair.
struct Wish {
    reason: Said,
    is_private: bool,
}

impl Say for Wish {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        if self.is_private {
            to.either("Work with files of a user", &alloc::format!("{}", shown(&self.reason)))
        } else {
            self.reason.say(to)
        }
    }
}

/// An administrator is being asked for some work of this program.
static IS_ASKING: AtomicBool = AtomicBool::new(false);

/// Whether the work of this program waits for an administrator, who is being asked. Nothing is to
/// come up on the screen meanwhile.
pub fn is_asking() -> bool {
    IS_ASKING.load(Ordering::Acquire)
}

/// Asks one, for `wish`.
fn ask(wish: &Wish) -> Result<(), Error> {
    IS_ASKING.store(true, Ordering::Release);
    let answer = rights::as_administrator(wish);
    IS_ASKING.store(false, Ordering::Release);
    answer
}

/// The volume, for something the user does there: where only an administrator may do it, one is
/// asked, with what it is for. That is once at most, and a yes holds for the program until it
/// ends. The question comes at the first thing that is refused, and that is where the work begins:
/// nothing of a copy is done before it.
pub struct Asking {
    /// What the user does: "Delete letter.txt". `None` if nobody is to be asked, because the
    /// program looks at something by itself.
    wish: Option<Wish>,
    left: bool,
}

impl Asking {
    /// `reason` is what the user does, and `places` are the files and folders it is about, by
    /// their paths as they are shown.
    pub fn to<P: AsRef<str>>(reason: Said, places: impl IntoIterator<Item = P>) -> Self {
        let is_private = users::has_accounts() && places.into_iter().any(|place| is_private(place.as_ref()));
        Self { wish: Some(Wish { reason, is_private }), left: false }
    }

    pub fn nobody() -> Self {
        Self { wish: None, left: false }
    }

    /// Whether the question was asked and nobody has said yes. What was refused is refused then,
    /// and the user knows why.
    pub fn was_left(&self) -> bool {
        self.left
    }

    fn allowed<T>(&mut self, mut what: impl FnMut() -> Result<T, FsError>) -> Result<T, FsError> {
        let done = what();
        let Some(wish) = self.wish.as_ref().filter(|_| !self.left) else {
            return done;
        };
        match done {
            Err(error) if fs::needs_administrator(error) => match ask(wish) {
                Ok(()) => what(),
                Err(why) => {
                    // If nobody could be asked, what was refused is told like any other error.
                    self.left = why == Error::Cancelled;
                    Err(error)
                }
            },
            done => done,
        }
    }
}

impl Files for Asking {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.allowed(|| Disk.list(path))
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.allowed(|| Disk.list_readable(path))
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.allowed(|| Disk.metadata(path))
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.allowed(|| Disk.read_at(path, offset, buffer))
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.allowed(|| Disk.write(path, data, mode))
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.allowed(|| Disk.create_dir(path))
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.allowed(|| Disk.remove(path))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.allowed(|| Disk.rename(from, to))
    }

    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        self.allowed(|| Disk.sync(path))
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.allowed(|| Disk.replace(from, to))
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        self.allowed(|| Disk.access(path))
    }

    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        self.allowed(|| Disk.set_access(path, owner, mode))
    }
}
