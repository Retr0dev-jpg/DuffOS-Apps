//! What this system wishes for when it installs itself. What can be done with a disk,
//! and what is chosen already, is decided in `duffos_setup` ([`Ways`]), where it is
//! tested.

use drives::disks::volumes;
use duffos_fs::VolumeKind;
use duffos_sdk::boot::{self, SecureBoot};
use duffos_sdk::system;
use duffos_setup::{DiskView, Plan, Reason, Way, Ways, Wish};

use crate::computer::Computer;
use crate::people::Whose;

/// The wish as the crate wants it. Nothing is named in `in_use`: the disk with the volume
/// that the system runs from is not offered ([`Refused`](duffos_setup::Refused)), and
/// another volume that is open where something is written is closed for that
/// ([`OpenDisk::take`](duffos_sdk::disk::OpenDisk::take)). If it cannot be, the system
/// refuses the claims.
///
/// The volume of a new system has DuffFS unless the person wants FAT32. A system that is
/// repaired keeps what it has. `swap` is the memory of this computer: the size of the
/// partition that memory is moved to goes by it.
fn wish(way: Way, others: &[DiskView], kind: VolumeKind) -> Wish<'_> {
    let secure_boot = boot::info().map_or(SecureBoot::NotOffered, |start| start.secure_boot);
    Wish { way, kind, swap: Some(system::memory().total), others, in_use: &[], secure_boot, is_encrypted: false }
}

/// The choices there are for a disk. They count with a system without anybody's files,
/// which is the least there is to copy, and with the usual file system.
pub fn of(computer: &Computer, view: &DiskView, others: &[DiskView]) -> Ways {
    Ways::of(view, &wish(Way::Erase, others, VolumeKind::Duff), computer.bare.as_ref(), &volumes())
}

/// What the person has ticked beside the plan.
#[derive(Clone, Copy)]
pub struct Boxes {
    /// The files and settings of the one who installs come along.
    pub along: bool,
    /// And those of all other users, with their accounts.
    pub others: bool,
    /// The volume gets FAT32.
    pub fat32: bool,
    /// The volume is encrypted.
    pub encrypted: bool,
}

impl Boxes {
    /// Whose files and settings come along, if any do.
    pub fn whose(self) -> Whose {
        if self.along && self.others { Whose::All } else { Whose::Own }
    }
}

/// The plan for doing something with a disk, as the boxes say it.
pub fn planned(computer: &Computer, view: &DiskView, others: &[DiskView], way: Way, boxes: Boxes) -> Result<Plan, Reason> {
    let kind = if boxes.fat32 { VolumeKind::Fat32 } else { VolumeKind::Duff };
    let load = computer.load(boxes.along, boxes.whose());
    let wish = Wish { is_encrypted: boxes.encrypted, ..wish(way, others, kind) };
    duffos_setup::planned(view, &wish, load.as_ref(), &volumes())
}
