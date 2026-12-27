//! Where the backups are: what was chosen, whether the disk is there, and whether what is on it
//! are the backups of this computer.
//!
//! Two computers can have one name, and a stick can have the name of another one. So a number
//! that nobody else has stands beside the backups ([`Identity`]) and in the registry. Without
//! being asked for, nothing is ever written to a disk where it is not found: that could be
//! somebody else's.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_backup::{BackupError, Choice, Identity, Name, Scope, Store, is_of_a_store};
use duffos_fs::name::names_equal;
use duffos_fs::path;
use duffos_sdk::files::{self, FsError, WriteMode};
use duffos_sdk::lang::Said;
use duffos_sdk::registry::{self, Value, network};
use duffos_sdk::volumes::{self, Volume};
use duffos_sdk::{Error, random, users};

use crate::tree::Tree;

/// The keys that a choice is read from.
const KEYS: [&str; 2] = ["system/backup", "user/backup"];

/// Whose files it is about, and what was chosen for them.
#[derive(Clone, PartialEq, Eq)]
pub struct Here {
    pub scope: Scope,
    /// What the computer is called.
    pub computer: String,
    pub choice: Choice,
}

/// Whether something is a folder, or lies in it.
pub fn is_in(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder.trim_end_matches(path::SEPARATOR));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(path::SEPARATOR))
}

/// Everything that stands below these keys of the registry.
pub fn values(keys: &[&str]) -> Vec<(String, Value)> {
    keys.iter().flat_map(|key| registry::list(key).unwrap_or_default()).collect()
}

impl Here {
    /// For the files of whoever uses the program, or for those of everybody.
    pub fn read(is_everybodys: bool) -> Self {
        let scope = match users::signed_in() {
            Some(_) if is_everybodys => Scope::Everybody,
            Some(user) => Scope::Own(user.folder),
            None => Scope::Computer,
        };
        let (network, _) = network::read(|key| registry::read(key).ok().flatten());
        let choice = Choice::read(&values(&KEYS), &scope);
        Self { computer: network.computer_name, scope, choice }
    }

    /// What the computer is called among the backups.
    pub fn name(&self) -> &str {
        self.choice.name.as_deref().unwrap_or(&self.computer)
    }

    /// The disk that was chosen, as people know it.
    pub fn disk(&self) -> String {
        let target = self.choice.target.as_deref().unwrap_or(path::ROOT);
        path::file_name(target).map_or_else(volumes::title_of_root, String::from)
    }

    /// Writes down what is chosen now. If that cannot be done it holds all the same, for as long
    /// as the computer runs: the registry has it, and only its file does not. So somebody
    /// whose system disk is damaged can still choose another one, and save his files.
    pub fn save(&mut self, choice: Choice) -> Result<(), Error> {
        let write = |(key, value): (String, Option<Value>)| match value {
            Some(value) => registry::write(&key, &value),
            None => registry::remove(&key),
        };
        let changes = choice.changes(&self.choice, &self.scope);
        self.choice = choice;
        // All of them, whatever becomes of the first.
        let written: Vec<_> = changes.into_iter().map(write).collect();
        written.into_iter().try_for_each(|written| written.map(|_| ()))
    }
}

/// How it is with the disk for the backups.
#[derive(Clone, Default, PartialEq, Eq)]
pub enum State {
    /// Nobody has chosen one.
    #[default]
    NotChosen,
    /// It is not in the computer.
    Missing,
    /// It is there, and nothing can be written to it: why.
    Unusable(Said),
    /// There are no backups on it.
    Empty,
    /// There are backups of a computer with this name on it, and nobody knows whether it is
    /// this one.
    Strange,
    Ready,
    /// What is there cannot be read.
    Failed(FsError),
}

/// What was found out about it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub state: State,
    /// The volume, if it is there.
    pub volume: Option<Volume>,
    /// The folder with the backups on it.
    pub store: String,
    /// The backups, the oldest first.
    pub backups: Vec<Name>,
}

/// The volume whose files are at `top`, if it is open.
fn open_at(top: &str) -> Option<Volume> {
    let volume = volumes::of(top).ok()?;
    volume.path.as_deref().is_some_and(|path| path::components(path).eq(path::components(top))).then_some(volume)
}

/// What is done about a volume that is closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opening {
    /// Nothing. Whoever has closed it wants it to stay so.
    #[default]
    Not,
    /// It is opened, if nobody has to say a password for that: nobody has asked for just this.
    Quietly,
    /// It is opened, because somebody has asked for something that needs it. For one that is
    /// encrypted the system asks for the password.
    Asking,
}

/// The same, or the one that will have its files there once it is open.
fn at(top: &str, opening: Opening) -> Option<Volume> {
    if let Some(volume) = open_at(top) {
        return Some(volume);
    }
    let name = path::volume_of(top)?;
    let is_it = |volume: &Volume| names_equal(&volume.name, name) && (volume.can_be_opened() || volume.needs_password());
    let closed = volumes::list().ok()?.into_iter().find(is_it)?;
    let opens = match opening {
        Opening::Not => false,
        Opening::Quietly => !closed.needs_password(),
        Opening::Asking => closed.can_be_opened(),
    };
    if opens && volumes::open(closed.id).is_ok() {
        return open_at(top).or(Some(closed));
    }
    Some(closed)
}

/// Opens the volumes that files are on, as far as they are only closed: those of the disks that
/// stay in the computer are when it starts. Whoever goes on finds out about the others.
pub fn open_volumes_of<'p>(files: impl Iterator<Item = &'p str>, opening: Opening) {
    let mut names: Vec<&str> = files.filter_map(path::volume_of).collect();
    names.sort_unstable();
    names.dedup();
    for name in names {
        let _ = at(&path::join(&path::join(path::ROOT, path::VOLUMES), name), opening);
    }
}

/// Whose backups are in a folder.
enum Whose {
    /// There is no such folder, or nothing in it.
    Nobodys,
    /// This number stands beside them, or none.
    Known(Option<String>),
}

fn whose(store: &str) -> Result<Whose, FsError> {
    let inside = match files::list(store) {
        Ok(inside) => inside,
        Err(FsError::NotFound) => return Ok(Whose::Nobodys),
        Err(error) => return Err(error),
    };
    let path = path::join(store, Identity::FILE);
    let id = duffos_sdk::fs::read_to_string(&path).ok().and_then(|text| Identity::of(&text).map(String::from));
    // The folder of the whole computer has those of the users in it, and is empty all the same.
    let is_empty = id.is_none() && !inside.iter().any(|thing| is_of_a_store(&thing.name));
    Ok(if is_empty { Whose::Nobodys } else { Whose::Known(id) })
}

impl Here {
    /// Whether the backups in the folder of a volume are the ones that belong to this choice.
    fn is_ours(&self, top: &str) -> Result<State, FsError> {
        Ok(match whose(&self.scope.store(top, self.name()))? {
            Whose::Nobodys => State::Empty,
            Whose::Known(Some(id)) if self.choice.id.as_ref() == Some(&id) => State::Ready,
            Whose::Known(_) => State::Strange,
        })
    }

    /// Looks at the disk that was chosen, and does this about it if it is closed. It can take as
    /// long as a disk takes to answer, or somebody who is asked for a password.
    pub fn look(&self, opening: Opening) -> Found {
        let Some(target) = self.choice.target.as_deref() else {
            return Found::default();
        };
        let chosen = at(target, opening).map(|volume| {
            let state = match volume.path {
                Some(_) => self.is_ours(target).unwrap_or_else(State::Failed),
                None => State::Missing,
            };
            (volume, state)
        });
        let (volume, state) = match chosen {
            Some((volume, State::Ready)) => (volume, State::Ready),
            // While another stick has its name, it is there under another one.
            chosen => match self.find_elsewhere() {
                Some(volume) => (volume, State::Ready),
                None => match chosen {
                    Some(chosen) => chosen,
                    None => return Found { state: State::Missing, ..Found::default() },
                },
            },
        };
        let top = volume.path.clone().unwrap_or_else(|| target.into());
        let store = self.scope.store(&top, self.name());
        let mut found = Found { state, store, volume: Some(volume), backups: Vec::new() };
        if found.state == State::Ready {
            match Store::open(&mut Tree::at(&top), &found.store).snapshots() {
                Ok(backups) => found.backups = backups,
                Err(BackupError::Store(_, error)) => found.state = State::Failed(error),
                Err(BackupError::NoMemory) => found.state = State::Failed(FsError::NoMemory),
                Err(_) => found.state = State::Failed(FsError::NotMounted),
            }
        }
        // They can be read all the same, and put back, unless it is closed.
        if let Some(why) = found.volume.as_ref().and_then(Volume::remark) {
            found.state = State::Unusable(why);
        }
        found
    }

    fn find_elsewhere(&self) -> Option<Volume> {
        self.choice.id.as_ref()?;
        let is_it = |volume: &Volume| {
            let top = volume.path.as_deref().filter(|_| !volume.is_root);
            top.is_some_and(|top| self.is_ours(top) == Ok(State::Ready))
        };
        volumes::list().ok()?.into_iter().find(is_it)
    }
}

impl Found {
    /// Whether the disk is there, and only its password is missing.
    pub fn is_locked(&self) -> bool {
        self.volume.as_ref().is_some_and(|volume| volume.can_be_opened() && volume.needs_password())
    }

    /// Whether the disk is there, and nobody has opened it.
    pub fn is_closed(&self) -> bool {
        self.volume.as_ref().is_some_and(Volume::can_be_opened)
    }
}

/// Why a disk was not made ready for the backups.
pub enum NotReady {
    /// Whoever was asked for its password has not said it.
    Locked,
    /// There are backups of another computer with this name, or of this one before it was
    /// installed anew: somebody has to say which.
    Strange,
    Failed(FsError),
    /// There was no number to be had for them.
    NoNumber(Error),
}

/// A disk is ready for the backups.
pub struct Prepared {
    pub here: Here,
    /// What was chosen could not be written down, and is forgotten at the next start.
    pub unsaved: Option<Error>,
}

/// Makes the folder for the backups on a volume whose top is `top`, where the computer is called
/// `name`, and writes down that this is where they go. `is_this_computer` says that those that
/// are there are of this one.
pub fn prepare(mut here: Here, top: &str, name: &str, is_this_computer: bool) -> Result<Prepared, NotReady> {
    let before = here.choice.clone();
    let mut choice = before.clone();
    choice.target = Some(top.into());
    // From now on it is this name, also when the computer is given another one: its backups
    // would be lost otherwise.
    choice.name = Some(name.into());
    here.choice.name = Some(name.into());
    let state = here.is_ours(top).map_err(NotReady::Failed)?;
    if state == State::Strange && !is_this_computer {
        return Err(NotReady::Strange);
    }
    if state != State::Ready {
        let id = match &choice.id {
            Some(id) => id.clone(),
            None => {
                let mut bytes = [0; 8];
                random::fill(&mut bytes).map_err(NotReady::NoNumber)?;
                Identity::from_random(bytes)
            }
        };
        let store = here.scope.store(top, name);
        let file = path::join(&store, Identity::FILE);
        let new = format!("{file}.new");
        files::create_dirs(&store)
            .and_then(|()| files::write(&new, Identity::text(name, &id).as_bytes(), WriteMode::Replace))
            .and_then(|()| files::replace(&new, &file))
            .and_then(|()| files::sync(&file))
            .map_err(NotReady::Failed)?;
        choice.id = Some(id);
    }
    // It was said of another disk that it is not there.
    choice.told = None;
    here.choice = before;
    let unsaved = here.save(choice).err();
    Ok(Prepared { here, unsaved })
}
