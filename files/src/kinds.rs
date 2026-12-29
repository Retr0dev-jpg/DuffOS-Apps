//! The kinds of files, and the pictures that stand for them.
//!
//! What a file is called tells its kind: the registry knows the endings.
//! The file of a program has a picture of its own, which its note names or
//! draws, and a shortcut shows the picture of what it leads to. Both are
//! looked up once and kept, until the file changes, or what it leads to.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_desk::shortcut::{self, Points, Shortcut, Trouble};
use duffos_desk::standard;
use duffos_explorer::words;
use duffos_sdk::files::{self as fs, FsError, Metadata, Timestamp, path};
use duffos_sdk::follow::Follower;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::lang::{shown, tf, tr, tr_name};
use duffos_sdk::packages;
use duffos_sdk::programs::{self, Content, Kind, types};
use duffos_sdk::registry::Watch;

use crate::act::{self, said_path};

/// How much of a file is looked at to tell what it holds.
pub const SAMPLE_BYTES: usize = 4096;

/// The kind of the files with one ending, as a program shows it.
pub struct Shown {
    pub kind: Kind,
    /// The picture of the kind.
    pub icon: Icon,
}

/// The picture of a file that was looked at, and what the file was like
/// then: a file that has changed since is looked at again.
struct Picture {
    size: u64,
    modified: Option<Timestamp>,
    icon: Icon,
    /// The file is a shortcut: its picture depends on another file too, and
    /// that is followed with the shortcut itself.
    link: Option<Follower>,
    /// It is a shortcut that cannot be read or that leads to something
    /// that is not there.
    nowhere: bool,
    /// What the system calls the thing a shortcut leads to.
    thing: Option<String>,
}

/// What a shortcut leads to.
#[derive(Default)]
struct Led {
    /// The picture of it; `None` if it has none.
    icon: Option<Icon>,
    /// It cannot be read, or what it leads to is not there.
    nowhere: bool,
    /// What the system calls it, if it is a program or a folder of the
    /// system.
    thing: Option<String>,
}

impl Led {
    const NOWHERE: Led = Led { icon: None, nowhere: true, thing: None };

    /// To the program in the file at `path`; `icon` is the picture for one
    /// that names none.
    fn to_program(path: &str, icon: Icon) -> Led {
        let about = programs::about(path).ok();
        let own = about.as_ref().and_then(|about| Icon::from_description(&about.icon).ok());
        Led {
            icon: Some(own.unwrap_or(icon)),
            nowhere: false,
            thing: about.map(|about| about.name),
        }
    }
}

/// The most pictures of files that are kept.
const MAX_PICTURES: usize = 256;

/// What the system says about the kinds of files, and what the files of
/// programs and the shortcuts say about themselves: asked once and kept,
/// the kinds until the registry changes.
#[derive(Default)]
pub struct Kinds {
    by_ending: BTreeMap<String, Rc<Shown>>,
    /// By the path of the file, in small letters.
    pictures: BTreeMap<String, Picture>,
    /// Says when a shortcut to a program may lead to another file, from the
    /// first shortcut on.
    programs: Option<Watch>,
    /// What [`fs::generation`] was when all shortcuts led to what is shown of
    /// them.
    generation: u64,
}

/// The picture the file of a program asks for.
fn program_icon(file: &str) -> Option<Icon> {
    programs::about(file).ok().and_then(|about| Icon::from_description(&about.icon).ok())
}

/// Why a shortcut could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The volume did not give the file.
    Disk(FsError),
    /// What the file holds is no shortcut that can be used.
    Text(Trouble),
}

/// Reads the shortcut in a file.
pub fn read_shortcut(file: &str) -> Result<Shortcut, Unreadable> {
    // One byte more than a shortcut may have, so that one that is too long
    // is seen to be.
    let mut bytes: Vec<u8> = alloc::vec![0; shortcut::MAX_BYTES + 1];
    let mut count = 0;
    while count < bytes.len() {
        match fs::read_at(file, count as u64, &mut bytes[count..]).map_err(Unreadable::Disk)? {
            0 => break,
            read => count += read,
        }
    }
    Shortcut::parse(&bytes[..count]).map_err(Unreadable::Text)
}

impl Kinds {
    /// The kind of the file with this name.
    pub fn of(&mut self, name: &str) -> Rc<Shown> {
        let ending = types::ending(name);
        if let Some(shown) = self.by_ending.get(&ending) {
            return shown.clone();
        }
        let kind = programs::kind_of(&ending);
        let icon = Icon::from_description(&kind.icon).unwrap_or(Icon::File);
        let shown = Rc::new(Shown { kind, icon });
        self.by_ending.insert(ending, shown.clone());
        shown
    }

    /// What the kind of an entry is called: shown to the user with `shown`, and
    /// in English to the tests.
    pub fn name_of(&mut self, entry: &Metadata) -> types::Name {
        if entry.is_dir { types::FOLDER } else { self.of(&entry.name).kind.name.clone() }
    }

    /// The picture for an entry of `folder`. A program has its own, which
    /// its file names or draws; a shortcut has the one it names, or that of
    /// what it leads to.
    pub fn icon_of(&mut self, folder: &str, entry: &Metadata) -> Icon {
        self.picture_of(folder, entry).0
    }

    /// Whether an entry of `folder` is a shortcut that leads nowhere: one
    /// that cannot be read, or whose program or file is not there.
    pub fn leads_nowhere(&mut self, folder: &str, entry: &Metadata) -> bool {
        self.picture_of(folder, entry).1
    }

    /// What the system calls the thing that a shortcut in `folder` leads to:
    /// the name of a program, or of a folder that has an icon of the system.
    /// `None` for any other thing, and for what is no shortcut.
    pub fn thing_of(&mut self, folder: &str, entry: &Metadata) -> Option<String> {
        self.picture_of(folder, entry);
        self.pictures.get(&path::join(folder, &entry.name).to_ascii_lowercase())?.thing.clone()
    }

    /// The picture for an entry, and whether the entry is a shortcut that
    /// leads nowhere.
    fn picture_of(&mut self, folder: &str, entry: &Metadata) -> (Icon, bool) {
        if entry.is_dir {
            return (Icon::Folder, false);
        }
        let shown = self.of(&entry.name);
        if !matches!(shown.kind.content, Content::Program | Content::Shortcut) {
            return (shown.icon, false);
        }
        let file = path::join(folder, &entry.name);
        let key = file.to_ascii_lowercase();
        if let Some(picture) = self.pictures.get(&key)
            && picture.size == entry.size
            && picture.modified == entry.modified
        {
            return (picture.icon, picture.nowhere);
        }
        let (led, link) = if shown.kind.content == Content::Shortcut {
            let mut follower = Follower::new();
            (self.shortcut_leads(&file, &mut follower), Some(follower))
        } else {
            (Led { icon: program_icon(&file), ..Led::default() }, None)
        };
        let picture = Picture {
            size: entry.size,
            modified: entry.modified,
            icon: led.icon.unwrap_or(shown.icon),
            link,
            nowhere: led.nowhere,
            thing: led.thing,
        };
        if self.pictures.len() >= MAX_PICTURES {
            self.pictures.clear();
        }
        let found = (picture.icon, picture.nowhere);
        self.pictures.insert(key, picture);
        found
    }

    /// What a shortcut leads to, with the picture it shows. That is the one
    /// it names, else that of what it leads to; `None` where it has neither,
    /// and then it shows the picture of its kind. `follower` is told what
    /// that depends on.
    fn shortcut_leads(&mut self, file: &str, follower: &mut Follower) -> Led {
        if self.programs.is_none() {
            self.programs = Watch::new(programs::BRANCH).ok();
        }
        follower.look_at([file]);
        let shortcut = match read_shortcut(file) {
            Ok(shortcut) => shortcut,
            Err(why) => {
                if let Unreadable::Disk(error) = why {
                    follower.was_refused(error);
                }
                return Led::NOWHERE;
            }
        };
        let named = shortcut.icon.as_deref().and_then(|named| Icon::from_description(named).ok());
        let mut led = match &shortcut.points {
            Points::Program(id) => match programs::file_of(id) {
                Some(program) => {
                    follower.and_at(&program);
                    Led::to_program(&program, Icon::Program)
                }
                None => Led::NOWHERE,
            },
            Points::Target(target) => match self.look_at_target(target, follower) {
                Ok(found) if found.is_dir => Led {
                    icon: Some(Icon::Folder),
                    nowhere: false,
                    thing: standard::name_of_folder(target).map(String::from),
                },
                Ok(_) => {
                    let shown = self.of(path::file_name(target).unwrap_or(target));
                    match shown.kind.content {
                        Content::Program => Led::to_program(target, shown.icon),
                        // A shortcut to a shortcut shows the picture of the kind.
                        _ => Led { icon: Some(shown.icon), ..Led::default() },
                    }
                }
                Err(FsError::NotFound) if act::missing_disk(target).is_none() => Led::NOWHERE,
                // The volume did not say, or is not there: the shortcut may be a good one.
                Err(error) => {
                    follower.was_refused(error);
                    Led::default()
                }
            },
        };
        led.icon = named.or(led.icon);
        led
    }

    /// What there is where a shortcut leads. Of a folder it only matters that
    /// it is one, and not what is done in it, which is a lot in some.
    fn look_at_target(&mut self, target: &str, follower: &mut Follower) -> Result<Metadata, FsError> {
        let holds = self.of(path::file_name(target).unwrap_or(target)).kind.content;
        if holds == Content::Program {
            follower.and_at(target);
        } else {
            follower.and_whether_there_is(target);
        }
        fs::metadata(target)
    }

    /// The registry says something else now, about the things that shortcuts
    /// lead to as well.
    pub fn forget(&mut self) {
        self.by_ending.clear();
        self.pictures.retain(|_, picture| picture.link.is_none());
    }

    /// The pictures are looked up again.
    pub fn forget_pictures(&mut self) {
        self.pictures.clear();
    }

    /// Whether a shortcut may lead to something else by now, or nowhere. The
    /// picture of each that may is looked up again.
    pub fn have_news(&mut self) -> bool {
        let programs = self.programs.as_mut().is_some_and(|watch| watch.wait(0).unwrap_or(false));
        let now = fs::generation();
        if !programs && now == self.generation {
            return false;
        }
        self.generation = now;
        let before = self.pictures.len();
        self.pictures.retain(|_, picture| match &mut picture.link {
            Some(link) => !programs && !link.has_news(),
            None => true,
        });
        self.pictures.len() != before
    }
}

/// Where a shortcut leads, in words for the user: what Properties show.
pub fn leads_to(file: &str) -> String {
    let shortcut = match read_shortcut(file) {
        Ok(shortcut) => shortcut,
        Err(Unreadable::Disk(_)) => return String::from(tr("Unknown: the shortcut could not be read")),
        Err(Unreadable::Text(trouble)) => return tf!("Nowhere: {why}", why = shown(&trouble)),
    };
    match shortcut.points {
        Points::Program(id) => match programs::file_of(&id).map(|program| programs::about(&program).map(|about| about.name)) {
            Some(Ok(name)) => tf!("{name} (the program \"{id}\")", name = tr_name(&name), id = id),
            Some(Err(_)) => tf!("The program \"{id}\"", id = id),
            None => tf!("The program \"{id}\", which this system does not have", id = id),
        },
        Points::Target(target) => match fs::metadata(&target) {
            Err(_) if let Some(disk) = act::missing_disk(&target) => {
                tf!("{path}, but the disk {disk} is not open", path = said_path(&target), disk = disk)
            }
            Err(FsError::NotFound) => tf!("{path}, which is not there any more", path = said_path(&target)),
            _ => said_path(&target),
        },
    }
}

/// What a file holds, as far as its beginning and its notes tell.
pub fn holds(target: &str, sample: &[u8]) -> Content {
    if programs::begins_like_one(sample) && programs::about(target).is_ok() {
        Content::Program
    } else if packages::has_signature(sample) {
        Content::Package
    } else if shortcut::has_signature(sample) {
        Content::Shortcut
    } else if words::looks_like_text(sample) {
        Content::Text
    } else {
        Content::Any
    }
}
