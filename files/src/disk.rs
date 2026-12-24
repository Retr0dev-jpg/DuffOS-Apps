//! The volume, the way every program reaches it: through the file system
//! service.

use alloc::vec::Vec;

use duffos_explorer::Files;
use duffos_sdk::files::{self as fs, FsError, Metadata, WriteMode};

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
