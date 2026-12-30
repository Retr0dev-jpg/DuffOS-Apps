//! Repairing the start: finding the partition that the computer starts from, and having
//! `duffos_setup` compare what is on it with what this system keeps.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use drives::disks;
use duffos_fs::block::{BlockError, Partition};
use duffos_fs::gpt::{self, GptError, Guid};
use duffos_fs::probe::{self, Content};
use duffos_fs::{FsError, Metadata, VolumeKind};
use duffos_sdk::boot::{self, Firmware, Info, SecureBoot, Variables};
use duffos_sdk::disk::{self, Disk, OpenDisk};
use duffos_sdk::lang::{Said, Say, Speaker, say};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::{Error, files};
use duffos_setup::{Mended, NotMended, Running, Source, is_only_for_this_duffos, mend_start};

/// The volume of the system that runs, which keeps the files that every version is started
/// with.
struct ThisSystem;

impl Source for ThisSystem {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        files::list(folder)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        files::read_at(path, at, into)
    }
}

/// Why the start was not repaired, in a sentence.
pub enum Trouble {
    /// What the computer was started from is on none of the disks.
    NotKnown,
    /// Somebody else is using the partition.
    InUse,
    System(Error),
    /// The disk has no partition table, or a damaged one.
    Table,
    Disk(BlockError),
    Mend(NotMended),
}

impl Say for Trouble {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Trouble::NotKnown => say!(to, "The partition the computer was started from is on none of the disks."),
            Trouble::InUse => say!(to, "Another program is using the partition the computer starts from. Try again in a moment."),
            Trouble::System(error) => say!(to, "The system does not allow it: {error}.", error = error),
            Trouble::Table => say!(to, "The partition table of the disk is damaged."),
            Trouble::Disk(error) => say!(to, "The disk cannot be read: {error}.", error = error),
            Trouble::Mend(why) => why.say(to),
        }
    }
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        match error {
            Error::InUse => Trouble::InUse,
            error => Trouble::System(error),
        }
    }
}

impl From<GptError> for Trouble {
    fn from(error: GptError) -> Self {
        match error {
            GptError::Disk(error) => Trouble::Disk(error),
            GptError::NoTable | GptError::Corrupt(_) => Trouble::Table,
            GptError::NoMemory => Trouble::System(Error::NoMemory),
        }
    }
}

impl From<BlockError> for Trouble {
    fn from(error: BlockError) -> Self {
        Trouble::Disk(error)
    }
}

/// Puts in order what the computer starts this system with, and says so in the log. That
/// reads all of it, twice where something had to be written.
pub fn repair(info: &Info) -> Result<Mended, Trouble> {
    let _ = system::write_log(LogLevel::Info, "Repairing what the computer starts DuffOS with");
    let result = put_in_order(info);
    let _ = match &result {
        Ok(mended) => {
            let sentences: Vec<String> = mended.in_words().iter().map(ToString::to_string).collect();
            system::write_log(LogLevel::Ok, &format!("Repaired the start. {}", sentences.join(" ")))
        }
        Err(why) => system::write_log(LogLevel::Warn, &format!("The start was not repaired. {}", Said::of(why))),
    };
    result
}

/// Whether nobody but this DuffOS can have files on the partition that the computer starts from,
/// by what is on all of the disks. Of one that cannot be read nobody knows.
fn is_alone_on(disk: &Disk) -> bool {
    let (mut view, mut others) = (None, Vec::new());
    for other in disks::all() {
        let Ok(found) = disks::look_at(&other) else {
            return false;
        };
        if other.number == disk.number {
            view = Some(found);
        } else {
            others.push(found);
        }
    }
    view.is_some_and(|view| is_only_for_this_duffos(&view, &others))
}

fn put_in_order(info: &Info) -> Result<Mended, Trouble> {
    let (place, root) = info.partition.zip(info.root).ok_or(Trouble::NotKnown)?;
    let disks = disk::list()?;
    let numbered = |number: u32| disks.iter().find(|disk| disk.number == number).ok_or(Trouble::NotKnown);

    let mut disk = OpenDisk::new(numbered(root.disk)?);
    let table = gpt::read(&mut disk)?;
    let volume = table.partitions.iter().find(|partition| partition.unique_guid == root.guid).ok_or(Trouble::NotKnown)?;
    let declared = if volume.type_guid == Guid::DUFFOS_DATA { VolumeKind::Duff } else { VolumeKind::Fat32 };
    let mut volume = Partition::new(disk, volume.first_lba, volume.sectors())?;
    // What is in an encrypted one cannot be seen here, and makes no difference: only a system
    // that can open it may be named beside this one.
    let is_encrypted = probe::look(&mut volume)? == Content::Encrypted;
    let kind = probe::kind_to_open(&mut volume, declared);

    let started_from = numbered(info.disk.ok_or(Trouble::NotKnown)?)?;
    let is_alone = is_alone_on(started_from);
    let mut disk = OpenDisk::new(started_from);
    let table = gpt::read(&mut disk)?;
    let is_the_one = |first: u64, sectors: u64| first == place.first && sectors == place.sectors;
    let partition = table.partitions.iter().find(|partition| is_the_one(partition.first_lba, partition.sectors()));
    let partition = partition.ok_or(Trouble::NotKnown)?;
    // Nobody else writes there from here on, and this program cannot write anywhere else.
    disk.claim(place.first, place.sectors)?;
    let device = Partition::new(disk, place.first, place.sectors)?;

    let version = system::version();
    let running = Running {
        version: &version,
        root: root.guid,
        kind,
        is_encrypted,
        signed_only: info.secure_boot == SecureBoot::On,
        is_alone,
    };
    // Some computers have no variables to use while a system runs. Then the boot manager
    // makes the entry.
    let is_offered = !matches!(boot::if_offered(boot::read("BootOrder")), Ok(None));
    let mut firmware = is_offered.then_some(Firmware);
    let firmware = firmware.as_mut().map(|firmware| firmware as &mut dyn Variables);
    mend_start(device, partition, table.sector_bytes, files::clock, &mut ThisSystem, &running, firmware).map_err(Trouble::Mend)
}
