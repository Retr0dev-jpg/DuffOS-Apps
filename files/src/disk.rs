//! The volume, the way every program reaches it: through the file system
//! service.

use alloc::vec::Vec;

use duffos_explorer::Files;
use duffos_sdk::files::{self as fs, FsError, Metadata, WriteMode};
use duffos_sdk::lang::Said;
use duffos_sdk::rights;

/// The volume of the system, for the code that copies, moves and deletes.
pub struct Disk;

impl Files for Disk {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        fs::list(path)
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
}

/// The volume, for something the user does there: where only an administrator may do it, one is
/// asked, with what it is for. That is once at most, and a yes holds for the program until it
/// ends. The question comes at the first thing that is refused, and that is where the work begins:
/// nothing of a copy is done before it.
pub struct Asking {
    /// What the user does: "Delete letter.txt". `None` if nobody is to be asked, because the
    /// program looks at something by itself.
    reason: Option<Said>,
    left: bool,
}

impl Asking {
    pub fn to(reason: Said) -> Self {
        Self { reason: Some(reason), left: false }
    }

    pub fn nobody() -> Self {
        Self { reason: None, left: false }
    }

    /// Whether the question was asked and nobody has said yes. What was refused is refused then,
    /// and the user knows why.
    pub fn was_left(&self) -> bool {
        self.left
    }

    fn allowed<T>(&mut self, mut what: impl FnMut() -> Result<T, FsError>) -> Result<T, FsError> {
        let done = what();
        let Some(reason) = self.reason.as_ref().filter(|_| !self.left) else {
            return done;
        };
        match done {
            Err(error) if fs::needs_administrator(error) => {
                if rights::as_administrator(reason).is_ok() {
                    what()
                } else {
                    self.left = true;
                    Err(error)
                }
            }
            done => done,
        }
    }
}

impl Files for Asking {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        self.allowed(|| Disk.list(path))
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

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.allowed(|| Disk.replace(from, to))
    }
}
