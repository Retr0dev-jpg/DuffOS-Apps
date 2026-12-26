//! What is to be known before a volume is made: its format, its name, and how much of the
//! free room it gets.

use alloc::vec::Vec;

use duffos_disks::{Change, NewVolume, Obstacle, Plan, least_sectors};
use duffos_fs::VolumeKind;
use duffos_sdk::gui::widgets::TextField;
use duffos_sdk::lang::{t, tr};
use duffos_setup::{MIB, Room, Run};

use crate::look::Found;

/// What the volume is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// It takes the place of what is on this partition.
    Partition(u32),
    Free(Run),
    /// All of the disk, which gets a new table.
    Disk,
}

/// The questions, with what was answered so far.
pub struct Form {
    pub place: Place,
    /// What there is to choose from: the formats, and no partition at all.
    pub kinds: Vec<Option<VolumeKind>>,
    /// The one that is chosen, by its place among them.
    pub kind: usize,
    pub name: TextField,
    /// How much of the free room is taken, if that can be chosen.
    pub room: Option<Room>,
}

/// What a format is called, and what somebody has to know who chooses one.
pub fn about(kind: Option<VolumeKind>) -> (&'static str, &'static str) {
    match kind {
        Some(VolumeKind::Fat32) => {
            ("FAT32", tr("Every computer and every camera reads it. A file can have 4 GB at most."))
        }
        Some(VolumeKind::Duff) => {
            ("DuffFS", tr("Only DuffOS reads it. A power cut does it no harm, and a file can have any size."))
        }
        None => (tr("No partition yet"), tr("The disk gets an empty table, and partitions are made afterwards.")),
    }
}

/// What the field for the name says as long as it is empty.
const NO_NAME: &str = t!("Without a name");

impl Form {
    /// The questions about a volume for this place. `kind` is chosen already, and `name` is
    /// in the field.
    pub fn new(place: Place, found: &Found, kind: VolumeKind, name: &str) -> Self {
        let mut kinds = Vec::from([Some(VolumeKind::Fat32), Some(VolumeKind::Duff)]);
        if place == Place::Disk {
            kinds.push(None);
        }
        let mut field = TextField::new(tr(NO_NAME));
        field.set_text(name);
        field.select_all();
        let room = match place {
            // The size goes down to what the smaller of the two needs. That the other one needs
            // more is said when it is chosen.
            Place::Free(run) => {
                let least = |kind| least_sectors(kind, found.disk.sector_bytes);
                Room::new(run, least(VolumeKind::Fat32).min(least(VolumeKind::Duff)).max(MIB))
            }
            _ => None,
        };
        let chosen = kinds.iter().position(|&other| other == Some(kind)).unwrap_or(0);
        Self { place, kinds, kind: chosen, name: field, room }
    }

    /// The format that is chosen; `None` for no partition.
    pub fn chosen(&self) -> Option<VolumeKind> {
        self.kinds.get(self.kind).copied().flatten()
    }

    /// The change that the answers are for.
    fn change(&self) -> Change {
        let name = self.name.text().trim().into();
        let volume = self.chosen().map(|kind| NewVolume { kind, name });
        match (self.place, volume) {
            (Place::Partition(number), Some(volume)) => Change::Format { number, volume },
            (Place::Free(run), Some(volume)) => {
                Change::New { run: self.room.as_ref().map_or(run, Room::run), volume }
            }
            (_, volume) => Change::Table { volume },
        }
    }

    /// The plan for that, or why it cannot be done.
    pub fn plan(&self, found: &Found) -> Result<Plan, Obstacle> {
        match found.view() {
            Some(view) => Plan::new(view, found.refused(), self.change()),
            // It has gone since the questions were asked.
            None => Err(Obstacle::NoPartition),
        }
    }
}
