//! What is in a backup, folder by folder, like the files on a disk.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_backup::{Kind, Snapshot, Thing};
use duffos_fs::path;
use duffos_sdk::files::Timestamp;
use duffos_sdk::lang::tr;

use crate::words;

/// A line of the list.
#[derive(Clone)]
pub struct Line {
    /// The path that the thing had, or the name of what was no file.
    pub path: String,
    pub title: String,
    pub is_folder: bool,
    /// It is no file of the computer: the settings, the list of the programs.
    pub is_extra: bool,
    pub bytes: u64,
    pub modified: Option<Timestamp>,
    /// What there is to say against it.
    pub remark: Option<&'static str>,
    /// The backup has no more of it than its name.
    pub is_empty: bool,
}

/// A backup that is looked at.
pub struct Browse {
    pub snapshot: Arc<Snapshot>,
    /// The folder it was read from. Its disk may be gone by the time something is restored.
    pub store: String,
    pub folder: String,
    pub lines: Vec<Line>,
}

fn line(thing: &Thing, title: &str) -> Line {
    let remark = match thing.kind {
        Kind::Unread => Some(tr("Could not be read")),
        Kind::Torn => Some(tr("Changed while being read")),
        _ => None,
    };
    Line {
        path: thing.path.clone(),
        title: title.into(),
        is_folder: thing.kind == Kind::Folder,
        is_extra: thing.kind == Kind::Extra,
        bytes: thing.bytes,
        modified: thing.modified,
        remark,
        is_empty: thing.kind == Kind::Unread,
    }
}

impl Browse {
    pub fn new(snapshot: Snapshot, store: String) -> Self {
        let mut browse = Self { snapshot: Arc::new(snapshot), store, folder: String::new(), lines: Vec::new() };
        browse.enter(path::ROOT);
        browse
    }

    /// Shows a folder of the backup. A folder that nothing stands in the list about is there
    /// all the same if something in it is: one above the ones that were chosen, or one whose
    /// line is damaged.
    pub fn enter(&mut self, folder: &str) {
        let mut inside: BTreeMap<(bool, String, String), Line> = BTreeMap::new();
        for thing in self.snapshot.things.iter().filter(|thing| thing.kind != Kind::Extra) {
            let Some(rest) = thing.path.strip_prefix(folder.trim_end_matches(path::SEPARATOR)) else { continue };
            let Some(rest) = rest.strip_prefix(path::SEPARATOR).filter(|rest| !rest.is_empty()) else { continue };
            let (name, is_deeper) = rest.split_once(path::SEPARATOR).map_or((rest, false), |(name, _)| (name, true));
            let key = |is_file: bool| (is_file, name.to_lowercase(), String::from(name));
            if is_deeper {
                inside.entry(key(false)).or_insert_with(|| Line {
                    path: path::join(folder, name),
                    title: name.into(),
                    is_folder: true,
                    is_extra: false,
                    bytes: 0,
                    modified: None,
                    remark: None,
                    is_empty: false,
                });
            } else if thing.kind == Kind::Unread && let Some(folder) = inside.get_mut(&key(false)) {
                // The rest of the folder is in the backup.
                folder.remark = Some(tr("Could not be read whole"));
            } else {
                let line = line(thing, name);
                inside.insert(key(!line.is_folder), line);
            }
        }
        self.lines = inside.into_values().collect();
        if folder == path::ROOT {
            let extras = self.snapshot.things.iter().filter(|thing| thing.kind == Kind::Extra);
            self.lines.extend(extras.filter_map(|thing| Some(line(thing, words::title_of(&thing.path)?))));
        }
        self.folder = folder.into();
    }

    /// Shows the folder that this one is in. Returns the line that leads back.
    pub fn go_up(&mut self) -> Option<usize> {
        if self.folder == path::ROOT {
            return None;
        }
        let from = self.folder.clone();
        self.enter(path::parent(&from));
        self.lines.iter().position(|line| line.path == from)
    }
}
