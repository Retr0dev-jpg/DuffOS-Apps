//! The files that images are in.

use alloc::string::String;

use duffos_disks::{Image, Target};
use duffos_sdk::files::{self, FsError, WriteMode};

/// A file with an image.
pub struct ImageFile {
    path: String,
    bytes: u64,
}

impl ImageFile {
    pub fn open(path: &str) -> Result<Self, FsError> {
        let found = files::metadata(path)?;
        if found.is_dir { Err(FsError::IsAFolder) } else { Ok(Self { path: path.into(), bytes: found.size }) }
    }
}

impl Image for ImageFile {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn read(&mut self, mut at: u64, mut into: &mut [u8]) -> Result<(), FsError> {
        while !into.is_empty() {
            match files::read_at(&self.path, at, into)? {
                // Somebody has made it shorter meanwhile.
                0 => return Err(FsError::BeyondEnd),
                read => {
                    at += read as u64;
                    into = &mut into[read..];
                }
            }
        }
        Ok(())
    }
}

/// The file that an image is made in. Until all of it is there it has another name, so that
/// nobody takes a part of a disk for the whole.
pub struct NewImage {
    path: String,
    /// What it is called meanwhile.
    unfinished: String,
}

impl NewImage {
    pub fn at(path: &str) -> Self {
        // Whatever has that name already is somebody else's: programs that fetch files call
        // them so until they are whole.
        let names = (1..).map(|number| match number {
            1 => alloc::format!("{path}.part"),
            number => alloc::format!("{path}.part{number}"),
        });
        let mut free = names.filter(|name| files::metadata(name).is_err());
        Self { path: path.into(), unfinished: free.next().unwrap_or_default() }
    }
}

impl Target for NewImage {
    fn write(&mut self, data: &[u8]) -> Result<(), FsError> {
        files::write(&self.unfinished, data, WriteMode::Append)
    }

    fn finish(&mut self) -> Result<(), FsError> {
        files::sync(&self.unfinished)?;
        files::replace(&self.unfinished, &self.path)
    }

    fn give_up(&mut self) {
        // If its disk is gone the file is as well.
        let _ = files::remove(&self.unfinished);
    }
}
