//! What there is to choose from: the disks of the computer with what is on them,
//! and the system that runs, which is what gets installed. Nothing here writes
//! anything.

use alloc::vec::Vec;

use drives::disks;
use duffos_fs::block::BlockError;
use duffos_fs::{Access, FsError, Metadata};
use duffos_sdk::disk::Disk;
use duffos_sdk::{files, system};
use duffos_setup::{DiskView, Load, NoLoad, Refused, Source, survey};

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

/// A disk, and what is on it.
pub struct Candidate {
    pub disk: Disk,
    pub view: Result<DiskView, BlockError>,
}

impl Candidate {
    pub fn refused(&self) -> Option<Refused> {
        let disk = &self.disk;
        Refused::of(disk.holds_root, disk.started_from, disk.is_write_protected, Some(&self.view))
    }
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
        let listed = disks::all();
        let mut disks: Vec<Candidate> =
            listed.iter().map(|disk| Candidate { disk: disk.clone(), view: disks::look_at(disk) }).collect();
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
