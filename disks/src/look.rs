//! What there is: the disks of the computer, what is on each, and how its volumes are doing.
//!
//! The system tells everybody which disks and which volumes there are. Reading a disk itself,
//! with its table and whatever lies between the partitions, is for an administrator where the
//! computer has accounts: before one has allowed it the window shows what everybody knows.

use alloc::string::String;
use alloc::vec::Vec;

use drives::disks;
use duffos_disks::{Known, Piece, pieces};
use duffos_fs::block::BlockError;
use duffos_sdk::disk::Disk;
use duffos_sdk::lang::said;
use duffos_sdk::volumes::{self, Volume};
use duffos_setup::{DiskView, Refused, Run};

/// A disk, with everything that is known about it.
#[derive(Clone, PartialEq)]
pub struct Found {
    pub disk: Disk,
    /// What was found on it; `None` as long as nobody has allowed to read it.
    pub view: Option<Result<DiskView, BlockError>>,
    pub volumes: Vec<Volume>,
    pub pieces: Vec<Piece>,
}

impl Found {
    fn new(disk: Disk, view: Option<Result<DiskView, BlockError>>, volumes: Vec<Volume>) -> Self {
        let known: Vec<Known> = volumes.iter().map(known).collect();
        let pieces = pieces(disk.sectors, view.as_ref().and_then(|view| view.as_ref().ok()), &known);
        Self { disk, view, volumes, pieces }
    }

    /// Why nothing is written to it, whatever somebody would like.
    pub fn refused(&self) -> Option<Refused> {
        let disk = &self.disk;
        Refused::of(disk.holds_root, disk.started_from, disk.is_write_protected, self.view.as_ref())
    }

    pub fn view(&self) -> Option<&DiskView> {
        self.view.as_ref()?.as_ref().ok()
    }

    /// The volume on a partition, if there is one, open or not.
    pub fn volume(&self, partition: u32) -> Option<&Volume> {
        self.volumes.iter().find(|volume| volume.partition == partition)
    }

    /// Whether this is what `other` was, however full its volumes are by now.
    pub fn is(&self, other: &Found) -> bool {
        self.disk == other.disk
    }

    /// Whether what was read from the disk holds for these volumes as well: nobody has divided
    /// it anew since.
    fn still_holds(&self, disk: &Disk, volumes: &[Volume]) -> bool {
        let places = |volumes: &[Volume]| -> Vec<(u32, u64, u64)> {
            volumes.iter().map(|volume| (volume.id, volume.first_sector, volume.sectors)).collect()
        };
        self.disk == *disk && places(&self.volumes) == places(volumes)
    }
}

/// What the system tells everybody about a volume, for the pieces of its disk.
fn known(volume: &Volume) -> Known {
    let is_open = volume.path.is_some();
    let state = match volume.remark() {
        _ if volume.is_root => Some(said!("Runs DuffOS")),
        // Nobody opens it, and nobody is to.
        _ if volume.is_system => None,
        // The column beside it has the format already.
        Some(_) if !is_open && volume.content.is_foreign() => Some(said!("Cannot be read")),
        None => Some(said!("Opened")),
        remark => remark,
    };
    Known {
        partition: volume.partition,
        run: Run { first: volume.first_sector, sectors: volume.sectors },
        content: volume.content,
        name: String::from(volume.title()),
        is_system: volume.is_system && !volume.is_root,
        free_bytes: is_open.then_some(volume.free_bytes),
        state,
    }
}

/// Looks at the disks. Those that nothing has happened to are not read again: `before` is what
/// was found the last time, and `again` the number of a disk that is read whatever is known of
/// it.
pub fn look(before: &[Found], may_read: bool, again: Option<u32>) -> Vec<Found> {
    let disks = disks::all();
    let volumes = volumes::list().unwrap_or_default();
    let found = disks.into_iter().map(|disk| {
        let own: Vec<Volume> = volumes.iter().filter(|volume| volume.disk == disk.number).cloned().collect();
        let known = before.iter().find(|found| found.still_holds(&disk, &own) && again != Some(disk.number));
        let view = match known.and_then(|known| known.view.clone()) {
            None if may_read => Some(disks::look_at(&disk)),
            view => view,
        };
        Found::new(disk, view, own)
    });
    found.collect()
}
