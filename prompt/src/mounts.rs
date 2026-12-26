//! Test builds of the system only: the commands `crash volumes ...`, which open and close
//! volumes past the shell.
//!
//! * `crash volumes`: every part of every disk, with all that the system says of it,
//! * `crash volumes refused <name>`: asks for everything that is not given, and leaves the
//!   volume with this name closed,
//! * `crash volumes <n> <name>`: opens the volume with this name `n` times, writes a file,
//!   reads it, looks into the folders and closes it, and says what memory is free before
//!   and after.

use alloc::format;
use alloc::string::String;
use alloc::vec;

use duffos_fs::parts;
use duffos_sdk::abi::{VolumeRecord, call, volume as abi};
use duffos_sdk::disk::{self, OpenDisk};
use duffos_sdk::volumes::{self, Volume};
use duffos_sdk::{Error, fs, sys};
use duffos_shell::Env;

use crate::Session;
use crate::crash::{free_memory, print_lost};
use crate::disks::{Answers, OF_THE_KERNEL, ask};

/// Carries out what comes behind `crash volumes`.
pub fn command(words: &str, session: &mut Session) {
    let (first, name) = words.trim().split_once(' ').unwrap_or((words.trim(), ""));
    let answer = match (first, first.parse()) {
        ("", _) => list(),
        ("refused", _) => named(name).and_then(|volume| refused(&volume)),
        (_, Ok(times)) => named(name).and_then(|volume| open_and_close(session, &volume, times)),
        _ => Err("there is no such test".into()),
    };
    session.print(&answer.unwrap_or_else(|error| format!("crash volumes: {error}\n")));
}

fn words(error: Error) -> String {
    error.message().into()
}

fn named(name: &str) -> Result<Volume, String> {
    let volumes = volumes::list().map_err(words)?;
    volumes.into_iter().find(|volume| volume.name == name).ok_or_else(|| "there is no such volume".into())
}

fn list() -> Result<String, String> {
    let mut text = String::new();
    for volume in volumes::list().map_err(words)? {
        text.push_str(&format!(
            "Volume {} \"{}\": disk {}, partition {}, {:?}, {} KiB",
            volume.id,
            volume.name,
            volume.disk,
            volume.partition,
            volume.content,
            volume.total_bytes / 1024
        ));
        if let Some(path) = &volume.path {
            text.push_str(&format!(", {} KiB free in pieces of {}, open as {path}", volume.free_bytes / 1024, volume.cluster_bytes));
        }
        for (is, says) in [
            (volume.is_removable, "removable"),
            (volume.is_read_only, "only to read"),
            (volume.is_damaged, "damaged"),
            (volume.is_write_protected, "write-protected"),
            (volume.is_locked, "locked"),
            (volume.is_system, "of a system"),
            (volume.progress.is_some(), "being checked"),
        ] {
            if is {
                text.push_str(&format!(", {says}"));
            }
        }
        text.push('\n');
    }
    Ok(text)
}

fn open_and_close(session: &mut Session, volume: &Volume, times: u32) -> Result<String, String> {
    let path = format!("/Volumes/{}", volume.name);
    let file = format!("{path}/crash.txt");
    let round = |number: u32| -> Result<(), String> {
        volumes::open(volume.id).map_err(words)?;
        let text = format!("This is round {number}.");
        fs::write(&file, text.as_bytes()).map_err(words)?;
        if fs::read_to_string(&file).map_err(words)? != text {
            return Err("WHAT IS READ IS NOT WHAT WAS WRITTEN".into());
        }
        fs::list(&path).map_err(words)?;
        fs::list("/Volumes").map_err(words)?;
        fs::remove(&file).map_err(words)?;
        volumes::eject(volume.id).map_err(words)
    };
    // What the system keeps for good the first time is there before the counting starts.
    round(0)?;
    let before = free_memory().map_err(words)?;
    for number in 1..=times {
        round(number).map_err(|error| format!("round {number}: {error}"))?;
    }
    session.print(&format!("{} was opened and closed {times} times.\n", volume.name));
    print_lost(session, before);
    Ok(String::new())
}

fn refused(volume: &Volume) -> Result<String, String> {
    if volume.id == 0 || !matches!(volume.content, volumes::Content::Fat32 | volumes::Content::Duff) {
        return Err("this needs a volume with files, and not the one of the system".into());
    }
    let _ = volumes::eject(volume.id);
    let mut answers = Answers::default();
    ask_for_what_is_not_there(&mut answers, volume);
    ask_with_wrong_buffers(&mut answers)?;
    ask_for_two_at_once(&mut answers, volume);
    let Answers { count, right, wrong } = answers;
    Ok(format!("{wrong}{right} of {count} answers are right.\n"))
}

fn control(what: u64, id: u64) -> Result<u64, Error> {
    ask(call::VOLUME_CONTROL, [what, id, 0, 0, 0, 0])
}

/// Numbers of volumes that there are not, things that cannot be done, and a volume that is
/// closed.
fn ask_for_what_is_not_there(answers: &mut Answers, volume: &Volume) {
    let id = u64::from(volume.id);
    for (what, control_number, id, expected) in [
        ("opening a volume that is not there", abi::CONTROL_OPEN, 9999, Err(Error::NotFound)),
        ("opening the last one there could be", abi::CONTROL_OPEN, u64::MAX, Err(Error::NotFound)),
        ("opening the one of the system", abi::CONTROL_OPEN, 0, Ok(0)),
        ("closing the one of the system", abi::CONTROL_EJECT, 0, Err(Error::NotAllowed)),
        ("checking the one of the system", abi::CONTROL_CHECK, 0, Err(Error::NotAllowed)),
        ("checking one that is closed", abi::CONTROL_CHECK, id, Err(Error::NotMounted)),
        ("repairing one that is closed", abi::CONTROL_REPAIR, id, Err(Error::NotMounted)),
        ("closing one that is not there", abi::CONTROL_EJECT, 9999, Err(Error::NotFound)),
        ("closing one that is not there, but for its disk", abi::CONTROL_CLOSE, 9999, Err(Error::NotFound)),
        ("closing the one of the system, but for its disk", abi::CONTROL_CLOSE, 0, Err(Error::NotAllowed)),
        ("nothing at all", 0, id, Err(Error::BadArgument)),
        ("what a later system may do", 5, id, Err(Error::BadArgument)),
        ("the last thing there could be", u64::MAX, id, Err(Error::BadArgument)),
        ("looking again at one of them", abi::CONTROL_LOOK_AGAIN, id, Err(Error::BadArgument)),
    ] {
        answers.expect(what, control(control_number, id), expected);
    }
    answers.expect("a third value", ask(call::VOLUME_CONTROL, [abi::CONTROL_OPEN, id, 1, 0, 0, 0]), Err(Error::BadArgument));
    let systems = volumes::list().unwrap_or_default().into_iter().filter(|volume| volume.is_system && volume.id != 0);
    for volume in systems {
        answers.expect("opening what is for a system", volumes::open(volume.id).map(|()| 0), Err(Error::NotAllowed));
    }
}

/// Buffers that are too small, that are not this program's, and paths that lead nowhere.
fn ask_with_wrong_buffers(answers: &mut Answers) -> Result<(), String> {
    let mut little = [0xA5u8; 8];
    let (little_at, little_len) = sys::span_mut(&mut little);
    let needed = ask(call::VOLUME_LIST, [0, 0, 0, 0, 0, 0]).map_err(words)?;
    answers.expect("a list without room for it", ask(call::VOLUME_LIST, [little_at, little_len, 0, 0, 0, 0]), Ok(needed));
    answers.expect("whether a part of it was written", Ok((little == [0xA5; 8]).into()), Ok(1));
    answers.expect("the list into the kernel", ask(call::VOLUME_LIST, [OF_THE_KERNEL, 1 << 16, 0, 0, 0, 0]), Err(Error::BadAddress));
    answers.expect("the list to nowhere", ask(call::VOLUME_LIST, [0, 1 << 16, 0, 0, 0, 0]), Err(Error::BadAddress));
    answers.expect("the list with a third value", ask(call::VOLUME_LIST, [0, 0, 1, 0, 0, 0]), Err(Error::BadArgument));

    let mut room = vec![0u8; VolumeRecord::record_len(512)];
    let (at, len) = sys::span_mut(&mut room);
    let mut of = |what: &str, path: &str, expected: Result<(), Error>| {
        let (path_at, path_len) = sys::span(path.as_bytes());
        let answer = ask(call::FS_VOLUME, [path_at, path_len, at, len, 0, 0]);
        answers.expect(what, answer.map(|_| 0), expected.map(|()| 0));
    };
    of("the volume of a file that is not there", "/tmp/nothing.txt", Ok(()));
    of("the volume of no path", "", Err(Error::InvalidName));
    let (path_at, path_len) = sys::span(b"/");
    answers.expect("the volume into the kernel", ask(call::FS_VOLUME, [path_at, path_len, OF_THE_KERNEL, len, 0, 0]), Err(Error::BadAddress));
    answers.expect("the volume of a path of the kernel", ask(call::FS_VOLUME, [OF_THE_KERNEL, 5, at, len, 0, 0]), Err(Error::BadAddress));
    answers.expect("the report of the system", ask(call::VOLUME_REPORT, [0, at, len, 0, 0, 0]), Err(Error::NotAllowed));
    answers.expect("the report of nobody", ask(call::VOLUME_REPORT, [9999, at, len, 0, 0, 0]), Err(Error::NotFound));
    Ok(())
}

/// Opening it twice, closing it twice, a report before there was a check, paths beside it, and
/// a disk for this program itself while the volume on it is open.
fn ask_for_two_at_once(answers: &mut Answers, volume: &Volume) {
    let id = volume.id;
    let mut room = vec![0u8; 512];
    let (at, len) = sys::span_mut(&mut room);
    // Where it begins only the table of its disk says.
    let disks = disk::list().unwrap_or_default();
    let place = disks.iter().find(|disk| disk.number == volume.disk).and_then(|disk| {
        let parts = parts::find(&mut OpenDisk::new(disk)).ok()?;
        parts.into_iter().find(|part| part.partition == volume.partition)
    });
    let begin = place.map_or(u64::MAX, |part| part.first);
    let claim = || ask(call::DISK_CLAIM, [volume.disk.into(), begin, 8, 0, 0, 0]);

    answers.expect("opening it", control(abi::CONTROL_OPEN, id.into()), Ok(0));
    answers.expect("opening it again", control(abi::CONTROL_OPEN, id.into()), Ok(0));
    answers.expect("a report before a check", ask(call::VOLUME_REPORT, [id.into(), at, len, 0, 0, 0]), Err(Error::NotFound));
    for (what, path) in [("the volume of their folder", "/Volumes"), ("the volume of nobody", "/Volumes/Nobody/a.txt")] {
        answers.expect(what, volumes::of(path).map(|volume| volume.id.into()), Err(Error::NotFound));
    }
    let own = format!("/volumes/{}/a.txt", volume.name);
    answers.expect("its own number", volumes::of(&own).map(|volume| volume.id.into()), Ok(id.into()));
    answers.expect("its disk for this program", claim(), Err(Error::InUse));
    answers.expect("closing it", control(abi::CONTROL_EJECT, id.into()), Ok(0));
    answers.expect("closing it again", control(abi::CONTROL_EJECT, id.into()), Ok(0));
    match claim() {
        Ok(claim) => {
            answers.expect("opening it while its disk is this program's", control(abi::CONTROL_OPEN, id.into()), Err(Error::InUse));
            answers.expect("giving the disk back", ask(call::DISK_RELEASE, [claim, 0, 0, 0, 0, 0]), Ok(0));
        }
        Err(error) => answers.expect("its disk for this program, once it is closed", Err(error), Ok(1)),
    }
    answers.expect("opening it then", control(abi::CONTROL_OPEN, id.into()), Ok(0));
    answers.expect("closing it and nothing else", control(abi::CONTROL_CLOSE, id.into()), Ok(0));
    answers.expect("closing it and nothing else again", control(abi::CONTROL_CLOSE, id.into()), Ok(0));
    answers.expect("opening it after that", control(abi::CONTROL_OPEN, id.into()), Ok(0));
    answers.expect("closing it then", control(abi::CONTROL_EJECT, id.into()), Ok(0));
}
