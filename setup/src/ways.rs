//! What this system wishes for when it installs itself. What can be done with a disk,
//! and what is chosen already, is decided in `duffos_setup` ([`Ways`]), where it is
//! tested.

use duffos_fs::VolumeKind;
use duffos_sdk::boot::{self, SecureBoot};
use duffos_setup::{DiskView, Plan, Reason, Way, Ways, Wish};

use crate::computer::{Computer, volumes};

/// The wish as the crate wants it. Nothing is named in `in_use`: the disk with the volume
/// that the system runs from is not offered ([`Refused`](crate::computer::Refused)), and
/// another volume that is open where something is written is closed for that
/// ([`claimed`](crate::computer::claimed)). If it cannot be, the system refuses the claims.
///
/// No partition for memory is made: this system does not move memory to a disk yet,
/// and the plan would promise something that is not so. It is `swap` here.
fn wish(way: Way, others: &[DiskView]) -> Wish<'_> {
    let secure_boot = boot::info().map_or(SecureBoot::NotOffered, |start| start.secure_boot);
    Wish { way, kind: VolumeKind::Fat32, swap: None, others, in_use: &[], secure_boot }
}

/// The choices there are for a disk. They count with a system without anybody's files,
/// which is the least there is to copy.
pub fn of(computer: &Computer, view: &DiskView, others: &[DiskView]) -> Ways {
    Ways::of(view, &wish(Way::Erase, others), computer.bare.as_ref(), &volumes())
}

/// The plan for doing something with a disk, with the files and settings of this
/// system or without them.
pub fn planned(computer: &Computer, view: &DiskView, others: &[DiskView], way: Way, along: bool) -> Result<Plan, Reason> {
    duffos_setup::planned(view, &wish(way, others), computer.load(along).as_ref(), &volumes())
}
