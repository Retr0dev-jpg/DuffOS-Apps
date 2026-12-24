//! What there is to choose from: the disks of the computer with what is on them,
//! and the system that runs, which is what gets installed. Nothing here writes
//! anything.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::block::BlockError;
use duffos_fs::{FsError, Metadata};
use duffos_sdk::disk::{self, Bus, Disk, OpenDisk};
use duffos_sdk::lang::{Say, Speaker, say};
use duffos_sdk::{files, system};
use duffos_setup::{Closed, DiskView, FatVolumes, Load, NoLoad, Source, look, survey};

/// The volume of the system that runs, as the installation reads it.
///
/// Whose a file is and who may read it goes unsaid (`Source::access`): the volumes
/// this system runs from do not know.
pub struct ThisSystem;

impl Source for ThisSystem {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        files::list(folder)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        files::read_at(path, at, into)
    }
}

/// The file systems the installation makes and opens.
pub fn volumes() -> FatVolumes {
    FatVolumes { clock: files::clock }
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
