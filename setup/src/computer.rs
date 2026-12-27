//! What there is to choose from: the disks of the computer with what is on them,
//! and the system that runs, which is what gets installed. Nothing here writes
//! anything.

use alloc::vec::Vec;

use drives::disks;
use duffos_fs::block::BlockError;
use duffos_fs::{Access, FsError, Metadata};
use duffos_sdk::disk::Disk;
use duffos_sdk::{files, system};
use duffos_setup::{DiskView, Load, NoLoad, People, Refused, Source, survey};

use crate::people::{self, Whose};

/// The volume of the system that runs, as the installation reads it.
pub struct ThisSystem {
    /// Who has worked with it.
    pub people: People,
}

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

    fn people(&self) -> People {
        self.people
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
    /// What there is to copy, without anybody's files and settings and with those of the
    /// one who installs.
    pub bare: Result<Load, NoLoad>,
    pub along: Result<Load, NoLoad>,
    /// The same with those of all users, if there are others.
    pub all: Option<Result<Load, NoLoad>>,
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
        let load = |whose: Whose, along| whose.of_this_system(|system| survey(system, &version, along));
        let (bare, along) = (load(Whose::Own, false), load(Whose::Own, true));
        let all = people::are_others().then(|| load(Whose::All, true));
        Self { listed, disks, bare, along, all }
    }

    /// What is copied: `along` says whether files and settings go with it, and `whose` which.
    pub fn load(&self, along: bool, whose: Whose) -> &Result<Load, NoLoad> {
        match (along, whose, &self.all) {
            (false, ..) => &self.bare,
            (true, Whose::All, Some(all)) => all,
            _ => &self.along,
        }
    }

    /// What is on all disks but the one with this place in the list.
    pub fn others(&self, chosen: usize) -> Vec<DiskView> {
        let others = self.disks.iter().enumerate().filter(|(place, _)| *place != chosen);
        others.filter_map(|(_, candidate)| candidate.view.clone().ok()).collect()
    }
}
