//! Work with archives: the program Archive does it, in a window of its own, and
//! whoever has started it goes on meanwhile. What came of it shows in the
//! folder, as if somebody else had put it there.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_explorer::archives::Kind;
use duffos_explorer::{Files, names, ops};
use duffos_sdk::files::{self as fs, FsError, WriteMode, path};
use duffos_sdk::gui::widgets;
use duffos_sdk::programs;
use duffos_sdk::{process, test_line, time, users};

/// The folder for what is only needed for a while: names of files, and copies of what is in an
/// archive. Everybody reads what is in `/tmp`, so with accounts it is one of the user's own.
pub fn temporary() -> &'static str {
    if users::has_accounts() { "/Home/AppData/archive" } else { "/tmp" }
}

/// Names longer than this together go into a file, and not into the words that
/// the program is started with: there is room for twice as many.
const MOST_WORDS: usize = 4096;

/// Whether the name of a file is that of an archive.
pub fn is_one(name: &str) -> bool {
    Kind::of(name).is_some()
}

/// The folder an archive is unpacked into that is not just unpacked where it
/// is: "photos" for "photos.zip".
pub fn folder_of(archive: &str) -> &str {
    Kind::stem(path::file_name(archive).unwrap_or(archive))
}

/// Writes names into a file, one on each line, which the program Archive removes
/// when it has read them. Says where it is.
fn write_names(names: &[String]) -> Result<String, FsError> {
    let mut folder = String::from(path::ROOT);
    for part in path::components(temporary()) {
        folder = path::join(&folder, part);
        if fs::metadata(&folder) == Err(FsError::NotFound) {
            fs::create_dir(&folder)?;
        }
    }
    let mut number = time::uptime_ms();
    let file = loop {
        let file = alloc::format!("{folder}/archive-{number}.txt");
        match fs::metadata(&file) {
            Err(FsError::NotFound) => break file,
            Ok(_) => number += 1,
            Err(error) => return Err(error),
        }
    };
    fs::write(&file, names.join("\n").as_bytes(), WriteMode::Replace)?;
    Ok(file)
}

/// Starts the program: `front` stands in front of the archive and `behind`
/// behind it, and `names` are what it is about. The words are explained in
/// `duffos_archive::words`. An error is why it was not started, for the user.
pub fn start(front: &[&str], archive: &str, behind: Option<&str>, names: &[String]) -> Result<(), String> {
    let program = programs::file_of("archive").ok_or_else(|| String::from(widgets::explain(FsError::NotFound)))?;
    let mut words = front.to_vec();
    let long = names.iter().map(|name| name.len() + 1).sum::<usize>() > MOST_WORDS;
    let file = long.then(|| write_names(names)).transpose().map_err(|error| String::from(widgets::explain(error)))?;
    if let Some(file) = &file {
        words.extend(["-n", file]);
    }
    words.push(archive);
    words.extend(behind);
    if !long {
        words.extend(names.iter().map(String::as_str));
    }
    test_line!("archive", "asked for: {}", words.join(" "));
    process::spawn_detached(&program, &words).map(|_| ()).map_err(|error| {
        let why = process::describe(error);
        if let Some(file) = &file {
            // Nobody is there to read it and take it away.
            let _ = fs::remove(file);
        }
        why
    })
}

/// Has an archive unpacked: where it is, or into a folder there that is called
/// like it.
pub fn extract(archive: &str, into_folder: bool) -> Result<(), String> {
    if into_folder {
        let folder = path::join(path::parent(archive), folder_of(archive));
        start(&["-x"], archive, Some(&folder), &[])
    } else {
        start(&["-e"], archive, None, &[])
    }
}

/// Has these things of a folder packed into a new archive beside them, which is
/// called like the one thing, or like the folder if they are several. Says what
/// it is called.
pub fn compress(files: &mut dyn Files, folder: &str, entries: &[(String, bool)]) -> Result<String, String> {
    let stem = match entries {
        [(name, false)] => names::split(name).0,
        [(name, true)] => name,
        [(first, _), ..] => path::file_name(folder).unwrap_or(first),
        [] => return Ok(String::new()),
    };
    let archive = ops::free_path(files, &path::join(folder, &alloc::format!("{stem}.zip")));
    let archive = archive.map_err(|error| String::from(widgets::explain(error)))?;
    let things: Vec<String> = entries.iter().map(|(name, _)| path::join(folder, name)).collect();
    start(&["-c"], &archive, None, &things)?;
    Ok(String::from(path::file_name(&archive).unwrap_or(&archive)))
}
