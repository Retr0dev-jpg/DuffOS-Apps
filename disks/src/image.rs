//! The files that images are in.

use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_disks::{Image, Missing, Target};
use duffos_sdk::files::{self, FsError, WriteMode, path};
use duffos_sdk::fs::Options;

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
    /// Whoever has stopped it wants what there is.
    keep: Arc<AtomicBool>,
}

impl NewImage {
    pub fn at(path: &str) -> Self {
        Self { path: path.into(), unfinished: free(&alloc::format!("{path}.part")), keep: Arc::default() }
    }

    /// Where the window says that what there is of it is to be kept.
    pub fn keep(&self) -> Arc<AtomicBool> {
        self.keep.clone()
    }

    /// Where the list is of what is missing in it.
    pub fn list_of(path: &str) -> String {
        alloc::format!("{path}.missing.txt")
    }
}

/// This name, with a number behind it if somebody has it already: programs that fetch files
/// call them so until they are whole.
fn free(name: &str) -> String {
    let names = (1..).map(|number| match number {
        1 => name.into(),
        number => alloc::format!("{name}{number}"),
    });
    names.into_iter().find(|name: &String| files::metadata(name).is_err()).unwrap_or_default()
}

impl Target for NewImage {
    fn write(&mut self, data: &[u8]) -> Result<(), FsError> {
        files::write(&self.unfinished, data, WriteMode::Append)
    }

    fn overwrite(&mut self, at: u64, data: &[u8]) -> Result<(), FsError> {
        let file = Options::new().write().open(&self.unfinished);
        file.and_then(|file| file.write_all_at(at, data)).map_err(files::error)
    }

    fn finish(&mut self, missing: &Missing) -> Result<(), FsError> {
        files::sync(&self.unfinished)?;
        // The list first: an image that is not whole is not there without one. One that is
        // there from the last time is about another image.
        let list = Self::list_of(&self.path);
        if !missing.is_nothing() || files::metadata(&list).is_ok() {
            let name = path::file_name(&self.path).unwrap_or(&self.path);
            if files::write(&list, missing.list(name).as_bytes(), WriteMode::Replace).is_err() {
                // What was read for hours is worth more than its list. The window says how much
                // is missing, and looks whether there is a list.
                let _ = files::remove(&list);
            }
        }
        files::replace(&self.unfinished, &self.path).inspect_err(|_| {
            // Nor is there a list without its image.
            let _ = files::remove(&list);
        })
    }

    fn give_up(&mut self) {
        // If its disk is gone the file is as well.
        let _ = files::remove(&self.unfinished);
    }

    fn keeps_part(&self) -> bool {
        self.keep.load(Ordering::Acquire)
    }
}
