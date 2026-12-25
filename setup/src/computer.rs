//! What there is to choose from: the disks of the computer with what is on them,
//! and the system that runs, which is what gets installed. Nothing here writes
//! anything.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::block::BlockError;
use duffos_fs::fat32::{Repair, report_text};
use duffos_fs::{Access, FsError, Metadata};
use duffos_sdk::disk::{self, Bus, Disk, OpenDisk};
use duffos_sdk::lang::{Moment, Say, Speaker, locale, say, tr};
use duffos_sdk::volumes::{self, Volume};
use duffos_sdk::{Error, files, system};
use duffos_setup::{Closed, DiskView, Load, NoLoad, Run, Source, SystemVolumes, look, survey};

/// The volume of the system that runs, as the installation reads it.
pub struct ThisSystem;

impl Source for ThisSystem {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        files::list(folder)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        files::read_at(path, at, into)
    }

    /// Nothing on FAT32: the new system says itself then whose its folders are.
    fn access(&mut self, path: &str) -> Option<Access> {
        files::access(path).ok()
    }
}

/// The file systems the installation makes and opens.
pub fn volumes() -> SystemVolumes {
    SystemVolumes { clock: files::clock, report }
}

/// What a repair of a damaged FAT32 volume leaves there, in the language of whoever sits
/// here: a list of what has lost something.
fn report(repair: &Repair) -> String {
    let now = files::clock();
    let now = Moment { year: now.year, month: now.month, day: now.day, hour: now.hour, minute: now.minute };
    report_text(repair, &format!("{}, {}", locale().date_long(&now), locale().time(&now)), &|text| tr(text))
}

/// A disk, and what is on it.
pub struct Candidate {
    pub disk: Disk,
    pub view: Result<DiskView, BlockError>,
}

/// Why nothing is written to a disk, whatever the person would like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The volume of the system that runs is on it.
    Running,
    /// The computer was started from it. If the installation went wrong, nothing
    /// would be left that starts.
    StartedFrom,
    /// It is one of several that Windows uses together.
    Spread,
    Unread(BlockError),
}

impl Say for Refused {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Refused::Running => say!(to, "DuffOS is running from this disk."),
            Refused::StartedFrom => say!(to, "The computer was started from this disk."),
            Refused::Spread => say!(to, "Windows uses it together with other disks."),
            Refused::Unread(error) => say!(to, "The disk cannot be read: {error}.", error = error),
        }
    }
}

impl Candidate {
    pub fn refused(&self) -> Option<Refused> {
        match &self.view {
            _ if self.disk.holds_root => Some(Refused::Running),
            _ if self.disk.started_from => Some(Refused::StartedFrom),
            Err(error) => Some(Refused::Unread(*error)),
            Ok(view) if view.closed == Some(Closed::Spread) => Some(Refused::Spread),
            Ok(_) => None,
        }
    }

    /// How the disk is connected, and the number its maker has given it. Two disks
    /// of one kind are told apart by that.
    pub fn connection(&self) -> String {
        let bus = match self.disk.bus {
            Bus::Sata => "SATA",
            Bus::Usb => "USB",
            Bus::Nvme => "NVMe",
            Bus::Memory | Bus::Other => "",
        };
        let words: Vec<&str> = [bus, &self.disk.serial].into_iter().filter(|word| !word.is_empty()).collect();
        words.join(", ")
    }
}

/// The disks as the system lists them, without what is only in memory.
pub fn disks() -> Vec<Disk> {
    let disks = disk::list().unwrap_or_default();
    disks.into_iter().filter(|disk| disk.bus != Bus::Memory).collect()
}

/// Asks the system for the parts of a disk that are written to.
///
/// A volume that is open there is closed first. The system opens those of a stick by itself
/// when it is plugged in, and somebody who wants DuffOS on one has no use for that. It cannot
/// be asked of them to close it: a stick that is ejected is gone until it is plugged in
/// again, and that opens it once more. A volume in which a program has a file open stays
/// open, and nobody gets its place on the disk ([`Error::InUse`]).
pub fn claimed(disk: &Disk, view: &DiskView, writes: &[Run]) -> Result<OpenDisk, Error> {
    let claim = || {
        let mut open = OpenDisk::new(disk);
        writes.iter().try_for_each(|run| open.claim(run.first, run.sectors)).map(|()| open)
    };
    let result = claim();
    if !matches!(result, Err(Error::InUse)) {
        return result;
    }
    let is_in_the_way = |volume: &Volume| {
        // Without partitions all of the disk is the volume.
        let place = view.part(volume.partition).map_or(Run::between(0, view.sectors), |part| part.run);
        let is_written_to = writes.iter().any(|run| run.first < place.end() && place.first < run.end());
        volume.disk == disk.number && volume.path.is_some() && !volume.is_root && is_written_to
    };
    for volume in volumes::list()?.iter().filter(|volume| is_in_the_way(volume)) {
        volumes::close(volume.id)?;
    }
    claim()
}

/// Everything the program knows of the computer.
pub struct Computer {
    /// What the system listed when this was found out.
    pub listed: Vec<Disk>,
    /// Those that can be used first, each group in the order of their numbers.
    pub disks: Vec<Candidate>,
    /// What there is to copy, without anybody's files and settings and with them.
    pub bare: Result<Load, NoLoad>,
    pub along: Result<Load, NoLoad>,
}

impl Computer {
    /// Looks at every disk and at the system. That takes as long as the slowest disk
    /// does.
    pub fn look() -> Self {
        let listed = disks();
        let mut disks: Vec<Candidate> = listed
            .iter()
            .map(|disk| Candidate { disk: disk.clone(), view: look(&mut OpenDisk::new(disk), &mut volumes()) })
            .collect();
        disks.sort_by_key(|candidate| candidate.refused().is_some());
        let version = system::version();
        let bare = survey(&mut ThisSystem, &version, false);
        let along = survey(&mut ThisSystem, &version, true);
        Self { listed, disks, bare, along }
    }

    pub fn load(&self, along: bool) -> &Result<Load, NoLoad> {
        if along { &self.along } else { &self.bare }
    }

    /// What is on all disks but the one with this place in the list.
    pub fn others(&self, chosen: usize) -> Vec<DiskView> {
        let others = self.disks.iter().enumerate().filter(|(place, _)| *place != chosen);
        others.filter_map(|(_, candidate)| candidate.view.clone().ok()).collect()
    }
}
