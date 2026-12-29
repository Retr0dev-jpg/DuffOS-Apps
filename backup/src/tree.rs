//! The files of the computer the way `duffos_backup` wants to see a volume: through the file
//! system service, on every volume that is open.
//!
//! The system keeps the time of the last change by itself: a file that is put back has the time
//! at which that is done. The library hears that it cannot be done ([`FsError::Unsupported`]) and
//! says so in what has come of the work.
//!
//! Who may do what with a file goes into a backup with its owner, on whatever volume that is, and
//! comes back where the system keeps it. The owner does not: a number is that of a user of one
//! computer, and on another one, or after DuffOS was installed anew, that of somebody else. What is
//! put back belongs to whom the folder belongs to, also if an administrator does it, and so what
//! is put into a home folder is that user's.

use alloc::string::String;

use duffos_fs::{FileSystem, Health, VolumeKind, path};
use duffos_sdk::files::{self, Access, FsError, Listing, Metadata, VolumeInfo, WriteMode};
use duffos_sdk::lang::Said;
use duffos_sdk::rights;
use duffos_sdk::volumes::{self, Content};

/// So much is written with one call. The system has a copy of it meanwhile, and nobody else gets
/// at the volume.
const AT_ONCE: usize = 1024 * 1024;

/// All files, with one volume that is asked for its room and is written to its end.
pub struct Tree {
    /// The top of that volume, and the number it had when the work began.
    top: String,
    id: Option<u32>,
    /// What an administrator is asked for when something is refused, once.
    wish: Option<Said>,
}

impl Tree {
    /// The files, and among them the volume that `path` is on.
    pub fn at(path: &str) -> Self {
        let volume = volumes::of(path).ok();
        let top = volume.as_ref().and_then(|volume| volume.path.clone());
        Self { top: top.unwrap_or_else(|| path::ROOT.into()), id: volume.map(|volume| volume.id), wish: None }
    }

    /// The top of the volume.
    pub fn top(&self) -> &str {
        &self.top
    }

    /// Where only an administrator may do something, one is asked, with what it is for.
    pub fn asking(mut self, wish: Said) -> Self {
        self.wish = Some(wish);
        self
    }

    /// Something is not there. If that is because its disk was taken out, or its volume closed,
    /// that is another matter: a backup without the files of a whole disk would look like a
    /// good one.
    fn why<T>(&self, path: &str, done: Result<T, FsError>) -> Result<T, FsError> {
        let is_gone = |path: &str| match volumes::of(path) {
            // With no other volume open, the system takes the path for one on its own.
            Ok(volume) => volume.is_root || path::on_one_volume(path, &self.top) && Some(volume.id) != self.id,
            Err(_) => true,
        };
        match done {
            Err(FsError::NotFound | FsError::NotAFolder) if path::volume_of(path).is_some() && is_gone(path) => {
                Err(FsError::NotMounted)
            }
            done => done,
        }
    }

    fn change(&mut self, path: &str, mut what: impl FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        let mut done = what();
        if done.is_err_and(files::needs_administrator)
            && let Some(wish) = self.wish.take()
            && rights::as_administrator(&wish).is_ok()
        {
            done = what();
        }
        self.why(path, done)
    }
}

impl FileSystem for Tree {
    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        self.why(path, files::list_readable(path))
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.why(path, files::metadata(path))
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.why(path, files::read_at(path, offset, buffer))
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        let (first, rest) = data.split_at(data.len().min(AT_ONCE));
        self.change(path, || files::write(path, first, mode))?;
        rest.chunks(AT_ONCE).try_for_each(|piece| self.why(path, files::write(path, piece, WriteMode::Append)))
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.change(path, || files::create_dir(path))
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.change(path, || files::remove(path))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.change(from, || files::rename(from, to))
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.change(from, || files::replace(from, to))
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        self.why(path, files::access(path))
    }

    /// The owner stays the one the file has here (see the head of this module).
    fn set_access(&mut self, path: &str, access: Access) -> Result<(), FsError> {
        if self.access(path)?.mode == access.mode {
            return Ok(());
        }
        self.change(path, || files::set_access(path, None, Some(access.mode)).map(drop))
    }

    fn sync(&mut self) -> Result<(), FsError> {
        self.why(&self.top, files::sync(&self.top))
    }

    fn unmount(&mut self) -> Result<(), FsError> {
        self.sync()
    }

    fn info(&mut self) -> Result<VolumeInfo, FsError> {
        let volume = volumes::of(&self.top).map_err(files::error)?;
        Ok(VolumeInfo {
            label: volume.name,
            total_bytes: volume.total_bytes,
            free_bytes: volume.free_bytes,
            cluster_bytes: volume.cluster_bytes,
            files: volume.files,
        })
    }

    fn kind(&self) -> VolumeKind {
        match volumes::of(&self.top) {
            Ok(volume) if volume.content != Content::Fat32 => VolumeKind::Duff,
            _ => VolumeKind::Fat32,
        }
    }

    fn health(&self) -> Health {
        Health { read_only: None, marked: false, unsynced: false }
    }
}
