//! Doing what the program was started for, whoever watches.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_archive::volume::{Contents, Done, Failure, Kind, Unpacking, Watch, folder_for, pack, unpack};
use duffos_archive::words::Job;
use duffos_sdk::files::{self as fs, FsError, path};
use duffos_sdk::lang::{Plain, Said, said};
use duffos_sdk::time;
use files::Disk;

/// How it went.
pub struct Outcome {
    pub done: Done,
    pub end: Result<(), Failure>,
    /// The archive, as it was found.
    pub archive: String,
    /// The folder that something was unpacked into. Nothing if it did not get
    /// that far, and for what was packed.
    pub into: Option<String>,
    /// What was asked for, for the words about it.
    kind: Asked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Unpack,
    Make,
    Add,
}

/// The most bytes a file with names may have.
const MOST_NAMES: u64 = 16 * 1024 * 1024;

/// The names in a file that whoever has started the program has written, one on
/// each line. It has done its work with that, and is removed.
fn names_in(file: &str) -> Result<Vec<String>, FsError> {
    let size = fs::metadata(file)?.size;
    if size > MOST_NAMES {
        return Err(FsError::FileTooLarge);
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size as usize).map_err(|_| FsError::NoMemory)?;
    bytes.resize(size as usize, 0);
    let mut done = 0;
    while done < bytes.len() {
        match fs::read_at(file, done as u64, &mut bytes[done..])? {
            0 => break,
            count => done += count,
        }
    }
    let text = core::str::from_utf8(&bytes[..done]).map_err(|_| FsError::InvalidName)?;
    let names = text.lines().filter(|line| !line.is_empty()).map(String::from).collect();
    fs::remove(file)?;
    Ok(names)
}

/// The names that were given, and those in the file.
fn all_names(names: &[String], more: Option<&str>) -> Result<Vec<String>, Failure> {
    let mut all = names.to_vec();
    if let Some(file) = more {
        all.extend(names_in(file)?);
    }
    Ok(all)
}

/// The archive that is meant: "photos" is "photos.zip" if there is no other.
pub fn found(archive: &str) -> String {
    let with_ending = alloc::format!("{archive}.zip");
    if Kind::of(archive).is_none() && fs::metadata(archive).is_err() && fs::metadata(&with_ending).is_ok() {
        with_ending
    } else {
        String::from(archive)
    }
}

/// Does the work.
pub fn run(job: &Job, watch: &mut dyn Watch) -> Outcome {
    let (archive, kind) = match job {
        Job::Unpack { archive, .. } => (found(archive), Asked::Unpack),
        Job::Pack { archive, .. } if fs::metadata(archive).is_ok() => (archive.clone(), Asked::Add),
        Job::Pack { archive, .. } => (archive.clone(), Asked::Make),
    };
    let mut outcome = Outcome { done: Done::default(), end: Ok(()), archive, into: None, kind };
    outcome.end = match job {
        Job::Pack { folder, things, more, .. } => all_names(things, more.as_deref()).and_then(|things| {
            let end;
            (outcome.done, end) = pack(&mut Disk, &outcome.archive, folder, &things, time::zone(), watch);
            end
        }),
        Job::Unpack { into, folder, names, more, .. } => {
            all_names(names, more.as_deref()).and_then(|names| outcome.unpack(into.as_deref(), folder, &names, watch))
        }
    };
    outcome
}

impl Outcome {
    fn unpack(&mut self, into: Option<&str>, folder: &str, names: &[String], watch: &mut dyn Watch) -> Result<(), Failure> {
        let contents = Contents::read(&mut Disk, &self.archive, time::zone(), watch)?;
        let into = into.map_or_else(|| folder_for(&contents, path::parent(&self.archive)), String::from);
        self.into = Some(into.clone());
        let mut missing = Vec::new();
        let mut chosen = Vec::new();
        for name in names {
            match contents.chosen(folder, &[name]) {
                found if found.is_empty() => missing.push((name.clone(), Failure::Disk(FsError::NotFound))),
                found => chosen.extend(found),
            }
        }
        chosen.sort_unstable();
        chosen.dedup();
        let volume = fs::info()?;
        let unpacking = Unpacking {
            contents: &contents,
            chosen: (!names.is_empty()).then_some(&chosen[..]),
            from: folder,
            into: &into,
            volume: &volume,
            zone: time::zone(),
        };
        let (done, end) = unpack(&mut Disk, &unpacking, watch);
        self.done = done;
        self.done.failed.extend(missing);
        end
    }

    /// The name of the archive.
    pub fn name(&self) -> &str {
        path::file_name(&self.archive).unwrap_or(&self.archive)
    }

    /// Why it ended before its time, if it did, or how many things were left
    /// out, if any.
    pub fn trouble(&self) -> Option<Said> {
        let name = Plain(self.name());
        if let Err(why) = &self.end {
            return Some(match self.kind {
                Asked::Unpack => said!("{name} could not be extracted: {why}.", name = name, why = why),
                Asked::Make => said!("{name} could not be made: {why}.", name = name, why = why),
                Asked::Add => said!("Nothing was added to {name}: {why}.", name = name, why = why),
            });
        }
        match (self.done.failed.len(), self.kind) {
            (0, _) => None,
            (1, Asked::Unpack) => Some(said!("One thing in {name} could not be extracted:", name = name)),
            (count, Asked::Unpack) => {
                Some(said!("{count} things in {name} could not be extracted:", count = Plain(count), name = name))
            }
            (1, _) => Some(said!("One thing could not be put into {name}:", name = name)),
            (count, _) => Some(said!("{count} things could not be put into {name}:", count = Plain(count), name = name)),
        }
    }

    /// What was done.
    pub fn told(&self) -> Said {
        let name = Plain(self.name());
        match (self.done.files, &self.into) {
            (1, Some(into)) => said!("1 file extracted into {folder}.", folder = Plain(into)),
            (count, Some(into)) => said!("{count} files extracted into {folder}.", count = Plain(count), folder = Plain(into)),
            (1, None) => said!("1 file put into {name}.", name = name),
            (count, None) => said!("{count} files put into {name}.", count = Plain(count), name = name),
        }
    }
}
