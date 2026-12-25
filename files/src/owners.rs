//! Whose a file is and who may do what with it: what Properties say of it, and the boxes to
//! change it with. Only the volume the system runs from keeps it, and not with FAT32.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::rights::{Can, Change, owner_name};
use duffos_explorer::{Files, inside};
use duffos_sdk::files::{Access, path};
use duffos_sdk::fs::access::SYSTEM;
use duffos_sdk::lang::{tf, tr};
use duffos_sdk::users;

/// The folders whose rights the system looks after itself.
const OF_THE_SYSTEM: [&str; 2] = ["/System", "/Apps"];

/// The rights of one file or folder.
pub struct Rights {
    path: String,
    is_folder: bool,
    access: Access,
    owner: String,
    is_yours: bool,
    has_accounts: bool,
}

impl Rights {
    /// `None` where nothing is kept, and where nobody may know it.
    pub fn of(files: &mut dyn Files, path: &str, is_folder: bool) -> Option<Self> {
        let access = files.access(path).ok()?;
        let users = users::names();
        let you = users::signed_in().map(|user| user.number);
        Some(Self {
            path: path.into(),
            is_folder,
            access,
            owner: owner_name(access.owner, &users),
            is_yours: if users.is_empty() { access.owner != SYSTEM } else { you == Some(access.owner) },
            has_accounts: !users.is_empty(),
        })
    }

    /// What Properties say. On a computer without accounts there are no others to speak of.
    pub fn facts(&self) -> Vec<(&'static str, String)> {
        let in_words = |can: Can| String::from(can.in_words());
        let (owner, others) = (in_words(Can::owner(self.access)), in_words(Can::others(self.access)));
        if self.has_accounts {
            Vec::from([(tr("Owner"), self.owner.clone()), (tr("Owner can"), owner), (tr("Others can"), others)])
        } else if self.is_yours {
            Vec::from([(tr("You can"), owner)])
        } else {
            Vec::from([(tr("Owner"), self.owner.clone())])
        }
    }

    /// Whether there is something for people to change. What the system owns has rights for
    /// others alone, and without accounts there are none.
    pub fn can_be_changed(&self) -> bool {
        self.path != path::ROOT
            && !OF_THE_SYSTEM.iter().any(|folder| inside(&self.path, folder))
            && (self.has_accounts || self.access.owner != SYSTEM)
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn name(&self) -> &str {
        path::file_name(&self.path).unwrap_or_default()
    }

    pub fn access(&self) -> Access {
        self.access
    }

    /// What it is called and whose it is, as a sentence.
    pub fn whose(&self) -> String {
        let name = self.name();
        if self.is_yours {
            tf!("{name} belongs to you.", name = name)
        } else {
            tf!("{name} belongs to {owner}.", name = name, owner = self.owner)
        }
    }

    /// The boxes: what each says, and whether it is ticked now.
    pub fn boxes(&self) -> Vec<(String, bool)> {
        let (owner, others) = (Can::owner(self.access), Can::others(self.access));
        let mut boxes = Vec::new();
        if self.is_yours {
            boxes.push((String::from(tr("You can change it")), owner.write));
        } else if self.access.owner != SYSTEM {
            boxes.push((tf!("{name} can change it", name = self.owner), owner.write));
        }
        if self.has_accounts {
            boxes.push((String::from(tr("Others can read it")), others.read));
            boxes.push((String::from(tr("Others can change it")), others.write));
        }
        if self.is_folder {
            boxes.push((String::from(tr("The same for everything in it")), false));
        }
        boxes
    }

    /// What is to be done once the boxes are ticked like this, and whether for everything in
    /// it as well. The owner can go on reading it: there is no box for that.
    pub fn wanted(&self, mut ticks: impl Iterator<Item = bool>) -> (Change, bool) {
        let mut next = |is_there: bool| if is_there { ticks.next() } else { None };
        let owner = Can::owner(self.access);
        let owner_can = next(self.access.owner != SYSTEM).map(|write| Can { write, ..owner });
        let others_can = next(self.has_accounts).zip(next(self.has_accounts)).map(|(read, write)| Can { read, write });
        (Change { owner: None, owner_can, others_can }, next(self.is_folder).unwrap_or(false))
    }
}
