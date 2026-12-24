//! What can be done with a disk, and why something cannot.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::VolumeKind;
use duffos_sdk::lang::{Say, Speaker, say};
use duffos_setup::{Closed, DiskView, Kind, MIB, NoLoad, Obstacle, Plan, Room, Run, Way, Wish, least_beside, plan};

use crate::computer::{Computer, volumes};

/// Why something cannot be done with a disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    Obstacle(Obstacle),
    /// The system that runs cannot be copied.
    NoLoad(NoLoad),
    /// There is nothing to repair.
    NoDuffOs,
    /// There is nothing that a system could go beside.
    Empty,
}

impl Say for Reason {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Reason::Obstacle(why) => why.say(to),
            Reason::NoLoad(why) => say!(to, "This system cannot be copied. {why}.", why = why),
            Reason::NoDuffOs => say!(to, "There is no DuffOS on this disk."),
            Reason::Empty => say!(to, "There is nothing on this disk."),
        }
    }
}

/// What a person can choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Erase,
    Beside,
    /// The DuffOS on the partition with this number.
    Repair(u32),
    /// The same on a disk that has none.
    RepairNothing,
}

pub struct Choice {
    pub what: What,
    pub refused: Option<Reason>,
}

/// The choices there are for one disk, and what is chosen among them.
pub struct Ways {
    pub choices: Vec<Choice>,
    pub chosen: Option<usize>,
    /// The pieces of free room that are large enough, the largest first.
    pub rooms: Vec<Room>,
    /// The one that is taken for a system beside others.
    pub room: usize,
}

impl Ways {
    pub fn of(computer: &Computer, view: &DiskView, others: &[DiskView]) -> Self {
        let refused = |way| match planned(computer, view, others, way, false).err()? {
            // That it has to be erased for this sounds as if there were something on it.
            Reason::Obstacle(Obstacle::Closed(Closed::Undivided)) if view.losses().is_none() => Some(Reason::Empty),
            why => Some(why),
        };
        let mut rooms = Vec::new();
        if let Ok(load) = &computer.bare {
            let least = least_beside(view, &wish(Way::Erase, others), load);
            rooms.extend(view.free.iter().filter_map(|free| Room::new(*free, least)));
        }
        rooms.sort_by_key(|room| core::cmp::Reverse(room.piece().sectors));
        // Where there is no such piece, the plan for any other says why.
        let beside = rooms.first().map_or(Run { first: MIB, sectors: 0 }, |room| room.run());

        let mut choices = Vec::from([
            Choice { what: What::Erase, refused: refused(Way::Erase) },
            Choice { what: What::Beside, refused: refused(Way::Beside(beside)) },
        ]);
        for part in view.parts.iter().filter(|part| matches!(part.kind, Kind::DuffOs(_))) {
            choices.push(Choice { what: What::Repair(part.number), refused: refused(Way::Repair(part.number)) });
        }
        if choices.len() == 2 {
            choices.push(Choice { what: What::RepairNothing, refused: Some(Reason::NoDuffOs) });
        }
        // What takes nothing from anybody is chosen already. Whoever wants a disk
        // erased with something on it says so.
        let (erase, beside) = (choices[0].refused.is_none(), choices[1].refused.is_none());
        let chosen = if beside {
            Some(1)
        } else if erase && view.losses().is_none() {
            Some(0)
        } else {
            None
        };
        Self { choices, chosen, rooms, room: 0 }
    }

    /// How many systems there are that could be repaired.
    pub fn repairs(&self) -> usize {
        self.choices.iter().filter(|choice| matches!(choice.what, What::Repair(_))).count()
    }

    /// What was chosen.
    pub fn way(&self) -> Option<Way> {
        Some(match self.choices[self.chosen?].what {
            What::Erase => Way::Erase,
            What::Beside => Way::Beside(self.rooms.get(self.room)?.run()),
            What::Repair(number) => Way::Repair(number),
            What::RepairNothing => return None,
        })
    }

    /// The piece of free room, if a system beside others was chosen.
    pub fn room(&self) -> Option<&Room> {
        let is_beside = self.choices[self.chosen?].what == What::Beside;
        self.rooms.get(self.room).filter(|_| is_beside)
    }

    pub fn room_mut(&mut self) -> Option<&mut Room> {
        self.room().is_some().then(|| &mut self.rooms[self.room])
    }

    /// The next or the one before of the choices that can be made.
    pub fn step(&mut self, forward: bool) {
        let can = |place: &usize| self.choices[*place].refused.is_none();
        let next = match (self.chosen, forward) {
            (None, true) => (0..self.choices.len()).find(can),
            (None, false) => (0..self.choices.len()).rev().find(can),
            (Some(at), true) => (at + 1..self.choices.len()).find(can),
            (Some(at), false) => (0..at).rev().find(can),
        };
        self.chosen = next.or(self.chosen);
    }
}

/// The wish as the crate wants it. A disk that has a volume in use is not offered
/// ([`Refused`](crate::computer::Refused)), and nobody else's volume is mounted, so
/// nothing is named in `in_use`; the system would refuse the claims in any case.
///
/// No partition for memory is made: this system does not move memory to a disk yet,
/// and the plan would promise something that is not so. It is `swap` here.
fn wish(way: Way, others: &[DiskView]) -> Wish<'_> {
    Wish { way, kind: VolumeKind::Fat32, swap: None, others, in_use: &[] }
}

/// The plan for doing something with a disk, with the files and settings of this
/// system or without them.
pub fn planned(
    computer: &Computer,
    view: &DiskView,
    others: &[DiskView],
    way: Way,
    along: bool,
) -> Result<Plan, Reason> {
    let load = match (computer.load(along), way) {
        (Ok(load), _) => Some(load),
        // A repair can do without, if the disk has all it takes.
        (Err(_), Way::Repair(_)) => None,
        (Err(why), _) => return Err(Reason::NoLoad(why.clone())),
    };
    plan(view, &wish(way, others), load, &volumes()).map_err(Reason::Obstacle)
}

/// The version of the DuffOS on a partition, if it says one.
pub fn version_on(view: &DiskView, number: u32) -> Option<String> {
    match &view.part(number)?.kind {
        Kind::DuffOs(root) => root.version.clone(),
        _ => None,
    }
}
