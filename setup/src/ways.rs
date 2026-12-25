//! What this system wishes for when it installs itself. What can be done with a disk,
//! and what is chosen already, is decided in `duffos_setup` ([`Ways`]), where it is
//! tested.

use drives::disks::volumes;
use duffos_fs::VolumeKind;
use duffos_sdk::boot::{self, SecureBoot};
use duffos_setup::{DiskView, Plan, Reason, Way, Ways, Wish};

use crate::computer::Computer;

/// The wish as the crate wants it. Nothing is named in `in_use`: the disk with the volume
/// that the system runs from is not offered ([`Refused`](duffos_setup::Refused)), and
/// another volume that is open where something is written is closed for that
/// ([`OpenDisk::take`](duffos_sdk::disk::OpenDisk::take)). If it cannot be, the system
/// refuses the claims.
///
/// No partition for memory is made: this system does not move memory to a disk yet,
/// and the plan would promise something that is not so. It is `swap` here.
///
/// The volume of a new system has DuffFS unless the person wants FAT32. A system that is
/// repaired keeps what it has.
fn wish(way: Way, others: &[DiskView], kind: VolumeKind) -> Wish<'_> {
    let secure_boot = boot::info().map_or(SecureBoot::NotOffered, |start| start.secure_boot);
    Wish { way, kind, swap: None, others, in_use: &[], secure_boot }
}

/// The choices there are for a disk. They count with a system without anybody's files,
/// which is the least there is to copy, and with the usual file system.
pub fn of(computer: &Computer, view: &DiskView, others: &[DiskView]) -> Ways {
    Ways::of(view, &wish(Way::Erase, others, VolumeKind::Duff), computer.bare.as_ref(), &volumes())
}

/// What the person has ticked beside the plan.
#[derive(Clone, Copy)]
pub struct Boxes {
    /// The files and settings of this system come along.
    pub along: bool,
    /// The volume gets FAT32.
    pub fat32: bool,
}

/// The plan for doing something with a disk.
pub fn planned(computer: &Computer, view: &DiskView, others: &[DiskView], way: Way, boxes: Boxes) -> Result<Plan, Reason> {
    let kind = if boxes.fat32 { VolumeKind::Fat32 } else { VolumeKind::Duff };
    duffos_setup::planned(view, &wish(way, others, kind), computer.load(boxes.along).as_ref(), &volumes())
}
