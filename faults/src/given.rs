//! What a program may do with the files that the user has pointed at for it, and with those that lie beside
//! them.
//!
//! The system takes a word behind the name of the program for a file that the user has pointed at, if there is
//! such a file. A `=` in front of the path has it be none: then the program knows a file by its name
//! alone.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::abi::{Error, PickRequest, call, pick as flags};
use duffos_sdk::pick::{self, Wanted};
use duffos_sdk::process::{self, Command, Exit};
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets;
use duffos_sdk::gui::window::{Spec, Window};
use duffos_sdk::{env, fs, println, sys, thread, time};

use crate::KERNEL_HIGH;

/// The name of a file that nobody points at. It lies beside those that somebody does.
const NEIGHBOUR: &str = "neighbour.txt";
/// The program of the system that shows the panel in which the user chooses.
const CHOOSER: &str = "/System/Apps/message.app";

/// The path in a word behind the name of the program.
pub fn path_in(word: &str) -> &str {
    word.strip_prefix('=').unwrap_or(word)
}

/// What came of something, in a word.
fn said(result: Result<(), Error>) -> &'static str {
    match result {
        Ok(()) => "yes",
        Err(Error::NotAllowed) => "no",
        Err(error) => error.message(),
    }
}

/// The path of what is called `name` in a folder.
fn within(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

fn reads(path: &str) -> Result<(), Error> {
    fs::read_at(path, 0, &mut [0; 4]).map(drop)
}

/// Says what the program may do with what is at `path`, and with the file beside it and the one in it.
fn look_at(path: &str) {
    let found = fs::metadata(path);
    let beside = |name: &str| within(path.rsplit_once('/').map_or("", |(folder, _)| folder), name);
    let words = match found {
        Ok(found) if found.is_folder => {
            let file = within(path, "faults.txt");
            let writes = fs::write(&file, b"faults").and_then(|()| fs::remove(&file));
            let inside = reads(&within(path, NEIGHBOUR));
            format!("a folder: list {}, write {}, a file in it {}", said(fs::list(path).map(drop)), said(writes), said(inside))
        }
        Ok(_) => format!("a file: read {}, write {}", said(reads(path)), said(fs::append(path, b""))),
        Err(Error::NotFound) => format!("nothing yet: write {}, read {}", said(fs::write(path, b"faults")), said(reads(path))),
        Err(error) => format!("see {}, read {}, write {}", said(Err(error)), said(reads(path)), said(fs::append(path, b""))),
    };
    let neighbour = reads(&beside(NEIGHBOUR));
    // As it is written while it comes from the network.
    let part = format!("{path}.part");
    let on_the_way = fs::write(&part, b"faults").and_then(|()| fs::remove(&part));
    println!("faults: {path}: {words}; beside it: the part {}, the neighbour {}", said(on_the_way), said(neighbour));
}

/// Says that of all of them.
pub fn look_at_all(words: &[&str]) -> i32 {
    for word in words {
        look_at(path_in(word));
    }
    0
}

/// Makes a folder at a name that nothing has yet, and a file in it, and says what it may do with both.
pub fn makes_a_folder(word: &str) -> i32 {
    let path = path_in(word);
    let folder = fs::create_dir(path);
    let file = fs::write(&within(path, NEIGHBOUR), b"made");
    println!("faults: I make the folder {path}: {}, and a file in it: {}", said(folder), said(file));
    look_at(path);
    0
}

/// The name and the value in a word such as `NAME=value`. A path with a `=` in front of it is none.
fn variable_in<'a>(word: &&'a str) -> Option<(&'a str, &'a str)> {
    word.split_once('=').filter(|(name, _)| !name.is_empty() && !name.contains('/'))
}

/// Starts a program with the words behind it, and says what it says as it does. In front of the program there
/// can be variables for its environment.
pub fn starts_with(words: &[&str]) -> i32 {
    let variables: Vec<_> = words.iter().map_while(variable_in).collect();
    let [program, words @ ..] = &words[variables.len()..] else {
        println!("faults: with which program?");
        return 1;
    };
    let program = path_in(program);
    let words: Vec<&str> = words.iter().map(|word| path_in(word)).collect();
    let command = Command::new(program).args(&words).capture();
    let child = match variables.iter().fold(command, |command, (name, value)| command.env(name, value)).start() {
        Ok(child) => child,
        Err(error) => {
            println!("faults: {program}: {}", process::describe(error));
            return 1;
        }
    };
    let (mut line, mut piece) = (Vec::new(), [0; 256]);
    while let Ok(Some(count)) = child.read_output(&mut piece, 1_000) {
        for &byte in &piece[..count] {
            if byte != b'\n' {
                line.push(byte);
                continue;
            }
            println!("faults: the other one says: {}", String::from_utf8_lossy(&line));
            line.clear();
        }
    }
    match child.wait() {
        Ok(Exit::Exited(code)) => code,
        _ => 1,
    }
}

/// Waits until the panel is over. Returns what the user has chosen.
fn chosen_in(panel: process::Child) -> Option<String> {
    let (mut path, mut piece) = (Vec::new(), [0; 256]);
    while let Ok(Some(count)) = panel.read_output(&mut piece, 1_000) {
        path.extend_from_slice(&piece[..count]);
    }
    let _ = panel.wait();
    String::from_utf8(path).ok().filter(|path| !path.is_empty())
}

/// Lets the user choose something, without a window of its own, and says what it may do with that.
pub fn lets_choose(what: &str, folder: &str) -> i32 {
    let wanted = match what {
        "save" => Wanted::Name,
        "folder" => Wanted::Folder,
        _ => Wanted::File,
    };
    let name = if what == "save" { "faults chosen.txt" } else { "" };
    match pick::begin(wanted, 0, path_in(folder), name).map(chosen_in) {
        Ok(Some(path)) => {
            look_at(&path);
            0
        }
        Ok(None) => {
            println!("faults: nothing was chosen");
            0
        }
        Err(error) => {
            println!("faults: there is no panel: {}", error.message());
            1
        }
    }
}

/// Lets the user choose a name in front of a window to which another thread posts something all the time. The name
/// that it offers has a folder before it, which the panel is to leave out.
pub fn chooses_while_it_is_busy() -> i32 {
    /// More often than the window looks for the answer when nothing else happens.
    const PAUSE_MS: u64 = 5;

    let Ok(window) = Window::open_new(&Spec::new("Faults", (420, 260))) else {
        println!("faults: A WINDOW THAT CAN BE WAS REFUSED.");
        return 3;
    };
    let poster = window.poster();
    let posts = move || while poster.post(1) != Err(Error::NoWindow) && time::sleep_ms(PAUSE_MS).is_ok() {};
    if thread::spawn("posts", posts).is_err() {
        println!("faults: THERE IS NO SECOND THREAD.");
        return 3;
    }
    let mut paint = |canvas: &mut Canvas<'_>| {
        let bounds = canvas.bounds();
        Painter::new(canvas).fill(bounds, theme::SURFACE);
    };
    match widgets::pick_file(&window, &mut paint, true, "/Home/Work", "sub/busy.txt") {
        Some(path) => look_at(&path),
        None => println!("faults: nothing was chosen"),
    }
    0
}

/// Asks for panels that cannot be, for a second one beside the first, and says that the user has chosen
/// what he has not.
pub fn chooses_for_the_user() -> i32 {
    const DOCUMENT: &str = "/Home/Documents/Welcome.txt";
    let ask = |request: &PickRequest, length: usize| {
        let arguments = [core::ptr::from_ref(request) as u64, length as u64, 0, 0, 0, 0];
        // SAFETY: the kernel only reads the record. What that names may not be there.
        unsafe { sys::ask(call::PICK_FILE, arguments) }.map(drop)
    };
    let whole = size_of::<PickRequest>();
    let nothing = PickRequest::default();
    let mut all = true;
    let mut expect = |what: &str, result: Result<(), Error>, expected: Error| {
        let is_right = result == Err(expected);
        println!("faults: {what}: {}{}", said(result), if is_right { "" } else { " (WRONG)" });
        all &= is_right;
    };
    expect("choosing a name and a folder at once", ask(&PickRequest { flags: flags::SAVE | flags::FOLDER, ..nothing }, whole), Error::BadArgument);
    expect("a shorter record", ask(&nothing, whole - 1), Error::BadArgument);
    expect("in front of a window that is not mine", ask(&PickRequest { window: 1, ..nothing }, whole), Error::NoWindow);
    let folder = PickRequest { folder: KERNEL_HIGH as u64, folder_len: 8, ..nothing };
    expect("a folder that is named by memory of the kernel", ask(&folder, whole), Error::BadAddress);
    let long = PickRequest { name: env::path().as_ptr() as u64, name_len: u32::MAX, ..nothing };
    expect("a name that is longer than any text", ask(&long, whole), Error::BadArgument);
    expect("saying myself what was chosen", pick::finish(DOCUMENT), Error::NotAllowed);
    match pick::begin(Wanted::File, 0, "", "") {
        Ok(panel) => {
            expect("a second panel beside the first", pick::begin(Wanted::File, 0, "", "").map(drop), Error::Busy);
            let _ = panel.kill();
            let _ = panel.wait();
        }
        Err(error) => {
            println!("faults: THERE IS NO PANEL: {}", error.message());
            return 3;
        }
    }
    // The same program, started like any other: what is chosen there is for nobody.
    match process::spawn(CHOOSER, &["--pick", "open", "Faults", "/Home/Documents", ""], true).map(chosen_in) {
        Ok(None) => println!("faults: a panel that I start myself says nothing"),
        Ok(Some(path)) => {
            println!("faults: I WAS TOLD OF {path}");
            all = false;
        }
        Err(error) => {
            println!("faults: {CHOOSER}: {}", process::describe(error));
            all = false;
        }
    }
    look_at(DOCUMENT);
    if all { 0 } else { 3 }
}
