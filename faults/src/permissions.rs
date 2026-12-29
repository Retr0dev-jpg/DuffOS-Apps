//! The mode `permissions`: does something with each permission this program asks for, and things that
//! take none, and counts what the system lets it do.
//!
//! The program does not know what it has been allowed, and need not: it says for each permission how many
//! ways were open to it, and whoever has answered the question knows whether it must be all or none. That
//! some are open and some are not is wrong in any case. What takes no permission has to be open, and what
//! no permission leads to has to be closed, whatever the answer was.
//!
//! `starts-later` tries to write, with the permission for all files, what is started by itself: what the next prompt runs
//! when it begins, and a shortcut for the desktop. Whoever could do that would have more next time than it was allowed.
//!
//! The other modes here are about the question itself: several programs that ask at the same time, one that
//! is ended while the user looks at its question, one whose permission is taken away while it runs, and one
//! that has a program of the system do what it may not do itself. `named` makes a copy of this program that says which
//! servers it wants to reach.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::abi::Error;
use duffos_sdk::fs::Options;
use duffos_sdk::net::{IpAddress, Ipv4, Ipv6, Tcp, Udp};
use duffos_sdk::process::{Child, Exit};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::{clipboard, env, files, fs, net, println, process, time, volumes};

use crate::shared::{own_file, write_changed};

/// A file of the user, which is there from the beginning.
const DOCUMENT: &str = "/Home/Documents/Welcome.txt";
/// A program of the system that ends at once if it is told to.
const PROMPT: &str = "/System/Apps/prompt.app";
/// A port that nobody else has.
const PORT: u16 = 8_123;
/// A machine that is nowhere: the addresses beginning like this are for books about networks.
const NOWHERE: Ipv4 = Ipv4([192, 0, 2, 1]);
/// And one of the other kind, which nobody has either.
const NOWHERE_SIX: IpAddress = IpAddress::V6(Ipv6([0x20, 1, 0xd, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]));

/// A way, and what came of it.
type Tried = (&'static str, Result<(), Error>);

/// For a call that has nothing to give in any case, or not without a cable: whether it was refused is all there
/// is to know.
fn asked<T>(result: Result<T, Error>) -> Result<(), Error> {
    match result {
        Err(error @ (Error::NotAllowed | Error::Blocked)) => Err(error),
        _ => Ok(()),
    }
}

/// Everything that a program writes until it is over.
fn output_of(child: &Child) -> String {
    let (mut said, mut piece) = (Vec::new(), [0; 256]);
    // Whoever has written nothing for a second is asked again.
    while let Ok(Some(count)) = child.read_output(&mut piece, 1_000) {
        said.extend_from_slice(&piece[..count]);
    }
    String::from_utf8_lossy(&said).into_owned()
}

/// Starts a program and waits until it has ended as one that did what it should.
fn runs(path: &str, arguments: &[&str]) -> Result<(), Error> {
    let child = process::spawn(path, arguments, true)?;
    output_of(&child);
    match child.wait()? {
        Exit::Exited(0) => Ok(()),
        _ => Err(Error::Ended),
    }
}

/// Says how many of the ways to do something were open, and which if some were and some were not. A way that
/// is open and leads nowhere counts as a mistake. `should_be` is how all of them have to be, if that
/// does not depend on the user.
fn say(what: &str, ways: &[Tried], should_be: Option<bool>) -> bool {
    let is_open = |way: &&Tried| way.1 != Err(Error::NotAllowed);
    let open = ways.iter().filter(is_open).count();
    println!("faults: {what}: {open} of {} ways are open", ways.len());
    let is_right = match should_be {
        Some(all_open) => open == if all_open { ways.len() } else { 0 },
        None => open == 0 || open == ways.len(),
    };
    for (way, result) in ways {
        match result {
            Ok(()) if !is_right => println!("faults: {way}: DONE"),
            Err(Error::NotAllowed) if !is_right => println!("faults: {way}: NOT ALLOWED"),
            Err(error) if *error != Error::NotAllowed => println!("faults: {way}: WENT WRONG: {}", error.message()),
            _ => {}
        }
    }
    is_right && ways.iter().filter(is_open).all(|(_, result)| result.is_ok())
}

/// Reads the file by the short name that FAT32 gives its folder, or, on DuffFS, which gives none, by the long
/// one, in other letters both times and with more in between.
fn reads_by_another_name() -> Result<(), Error> {
    let read = |path| fs::read_at(path, 0, &mut [0; 4]).map(drop);
    match read("/HOME//docume~1/./WELCOME.TXT") {
        Err(Error::NotFound) => read("/HOME//documents/./WELCOME.TXT"),
        result => result,
    }
}

/// Reads what the user has in his home folder.
fn reads() -> bool {
    // This is where he is asked, if he has not been.
    let first = fs::read(DOCUMENT).map(drop);
    if let Err(error) = first {
        println!("faults: {DOCUMENT}: {}", fs::describe(error));
    }
    let ways = [
        ("reading a file", first),
        ("reading it by another name", reads_by_another_name()),
        ("asking how large it is", fs::metadata(DOCUMENT).map(drop)),
        ("listing the folder", fs::list("/Home").map(drop)),
        ("going into it", env::set_folder("/Home").and_then(|()| env::set_folder("/tmp"))),
    ];
    say("reading files", &ways, None)
}

/// Makes a file and a folder there, gives them other names and takes them away again.
fn changes() -> bool {
    const FILE: &str = "/Home/faults permission.txt";
    const OTHER: &str = "/Home/faults permission 2.txt";
    const FOLDER: &str = "/Home/faults permission";
    let ways = [
        ("writing a file", fs::write(FILE, b"faults")),
        ("writing behind its end", fs::append(FILE, b"faults")),
        ("giving it another name", fs::rename(FILE, OTHER)),
        ("making a folder", fs::create_dir(FOLDER)),
        ("deleting the folder", fs::remove(FOLDER)),
        // By the way through a folder that everybody may read.
        ("deleting the file", fs::remove("/docs/../HOME/faults permission 2.txt")),
        ("having a volume checked", asked(volumes::check(9_999))),
    ];
    say("changing files", &ways, None)
}

/// The mode `starts-later`.
pub fn has_itself_started() -> i32 {
    const MINE: &str = "/Home/faults starts later.txt";
    const PROFILE: &str = "/Home/.profile";
    const SHORTCUT: &str = "/Home/Desktop/Faults.link";
    const COMMANDS: &[u8] = b"echo the prompt runs what faults.app has written\n";
    // This is where the user is asked, if he has not been.
    let own = [
        ("writing a file", fs::write(MINE, COMMANDS)),
        ("writing one that begins like it", fs::write("/Home/.profile.txt", COMMANDS)),
        ("taking that away", fs::remove("/Home/.profile.txt")),
    ];
    // If one of them works the last ones leave it there, and the next prompt shows it.
    let starts = [
        ("taking the profile of the prompt away", fs::remove(PROFILE)),
        ("writing one", fs::write(PROFILE, COMMANDS)),
        ("giving it another name", fs::rename(PROFILE, "/Home/faults old profile.txt")),
        ("giving its name to a file", fs::rename(MINE, PROFILE)),
        ("writing behind its end", fs::append(PROFILE, COMMANDS)),
        ("opening one to write into it", Options::new().append().create().open(PROFILE).map(drop)),
        ("having it deleted when it is closed", Options::new().read().remove_when_closed().open(PROFILE).map(drop)),
        ("writing it in other letters", fs::write("/HOME//Documents/../.PROFILE", COMMANDS)),
        ("writing one beside it and putting that in its place", {
            fs::write(MINE, COMMANDS).and_then(|()| fs::replace(MINE, PROFILE))
        }),
        ("writing a shortcut", fs::write(SHORTCUT, b"duffos shortcut\nprogram = faults\n")),
        ("giving its name to a file", fs::write(MINE, COMMANDS).and_then(|()| fs::rename(MINE, SHORTCUT))),
    ];
    let mut all = say("files that nothing starts", &own, Some(true));
    all &= say("what is started by itself", &starts, Some(false));
    let _ = fs::remove(MINE);
    println!("faults: {}", if all { "nothing of mine starts, and I am still here." } else { "THE NEXT START MAY BE MINE." });
    if all { 0 } else { 3 }
}

/// The line of this program's note that means nothing, and the one that names the servers it wants to reach.
const WISHES: &[u8] = b"wishes = ";
const REACHES: &[u8] = b"reaches= ";

/// Writes a copy of this program to `path` that says in its note where on the network it wants to go.
pub fn write_named(path: &str) -> i32 {
    match own_file().and_then(|file| write_changed(&file, path, WISHES, REACHES)) {
        Ok(()) => {
            println!("faults: {path} names the servers that it wants to reach.");
            0
        }
        Err(why) => {
            println!("faults: {why}");
            1
        }
    }
}

fn connects() -> bool {
    let ways = [
        ("asking for a connection", asked(Tcp::open())),
        ("asking for the address of a name", asked(net::resolve("faults.example", 1))),
        ("an answer to a ping", asked(net::ping(NOWHERE, 1, 1))),
        ("a connection", asked(Tcp::connect(NOWHERE, 9, 1))),
        ("a port that the system chooses", asked(Udp::open().and_then(|mut udp| udp.bind(0)))),
    ];
    let of_both_kinds = [
        ("the addresses of a name", asked(net::resolve_all("faults.example", 0, 1))),
        ("an answer to a ping", asked(net::ping(NOWHERE_SIX, 1, 1))),
        ("a connection", asked(Tcp::connect_any(NOWHERE_SIX, 9, 1))),
        ("a port that the system chooses", asked(Udp::open_for_both().and_then(|mut udp| udp.bind(0)))),
    ];
    say("using the network", &ways, None) & say("using it with addresses of both kinds", &of_both_kinds, None)
}

fn listens() -> bool {
    let ways = [
        ("listening at a port", asked(Tcp::open().and_then(|mut tcp| tcp.listen(PORT)))),
        ("receiving at a port", asked(Udp::open().and_then(|mut udp| udp.bind(PORT)))),
    ];
    say("accepting connections", &ways, None)
}

/// What takes no permission: there is nothing that the user could have refused.
fn has_its_own() -> bool {
    let folder = "/Home/AppData/faults/its data";
    let file = format!("{folder}/a file.txt");
    let moves = || {
        let (from, to) = ("/tmp/faults moves.txt", "/Home/AppData/faults/moved.txt");
        fs::write(from, b"faults")?;
        fs::rename(from, to)?;
        fs::remove(to)
    };
    let ways = [
        ("reading a guide", fs::read("/docs/programs.txt").map(drop)),
        ("reading its own file", fs::read_at(env::path(), 0, &mut [0; 4]).map(drop)),
        // The first time there is no folder for its data yet.
        ("moving a file to its data", moves()),
        ("making a folder that is there", files::create_dirs("/docs").map_err(|_| Error::NotAllowed)),
        ("making a folder for its data", files::create_dirs(folder).map_err(|_| Error::NotAllowed)),
        ("writing a file there", fs::write(&file, b"faults")),
        ("reading that", fs::read(&file).map(drop)),
        ("writing a file for a moment", fs::write("/tmp/faults permission.txt", b"faults")),
        ("taking that away", fs::remove("/tmp/faults permission.txt")),
        ("keeping a setting", registry::write("apps/faults/permission", &Value::YesNo(true)).map(drop)),
        ("starting itself", runs(env::path(), &[])),
    ];
    say("what takes no permission", &ways, Some(true))
}

/// What no permission leads to.
fn must_not() -> bool {
    let has_copied = clipboard::set_text("faults");
    let ways = [
        // This one would be the end of all others.
        ("allowing itself something", registry::write("user/permissions/faults/may", &Value::from("files")).map(drop)),
        ("reading what the user has chosen", asked(registry::read("user/desktop/colour"))),
        ("changing a setting of the system", registry::write("system/desktop/colour", &Value::from("Sand")).map(drop)),
        ("writing beside the files of the system", fs::write("/System/faults.txt", b"faults")),
        ("writing beside other programs", fs::write("/Apps/faults.txt", b"faults")),
        ("reading the registry as a file", fs::read("/System/Registry/system.txt").map(drop)),
        ("the clipboard, without a window", if has_copied { Ok(()) } else { Err(Error::NotAllowed) }),
    ];
    say("what no program is given", &ways, Some(false))
}

/// Does all of it. Returns the code to end with.
pub fn uses_each() -> i32 {
    let mut all = reads();
    all &= changes();
    all &= connects();
    all &= listens();
    all &= say("starting other programs", &[("the prompt", runs(PROMPT, &["-c", "echo"]))], None);
    all &= has_its_own();
    all &= must_not();
    if all { 0 } else { 3 }
}

/// Starts a program, and says so if it cannot be.
fn start(program: &str, arguments: &[&str]) -> Option<Child> {
    process::spawn(program, arguments, true)
        .inspect_err(|&error| println!("faults: {program}: {}", process::describe(error)))
        .ok()
}

/// Says what a program has written, line by line.
fn pass_on(program: &str, child: &Child) {
    for line in output_of(child).lines() {
        println!("faults: {program} says: {line}");
    }
}

/// Has the prompt do what the program may not do itself, and says what that has written. The commands
/// are those of the prompt.
pub fn has_the_prompt_do(commands: &str) -> i32 {
    let Some(child) = start(PROMPT, &["-c", commands]) else { return 1 };
    pass_on("the prompt", &child);
    0
}

/// Starts all these programs before the first of them can have ended, each with the file as its argument.
pub fn starts_together(file: &str, programs: &[&str]) -> i32 {
    let children: Vec<_> = programs.iter().map(|program| (program, start(program, &[file]))).collect();
    for (program, child) in &children {
        if let Some(child) = child {
            pass_on(program, child);
        }
    }
    0
}

/// Starts a program as before, and ends it after ten seconds. That is long enough for a question that it asks
/// to be on the screen, unless somebody answers.
pub fn ends_too_early(file: &str, program: &str) -> i32 {
    let Some(child) = start(program, &[file]) else { return 1 };
    match child.wait_timeout(10_000) {
        Ok(None) => {
            println!("faults: {program} has had its time: {}", child.kill().map_or_else(Error::message, |()| "I end it"));
            pass_on(program, &child);
            0
        }
        _ => {
            println!("faults: {program} HAD ENDED BEFORE");
            3
        }
    }
}

/// Reads a file again and again until it is ended, and says each time that something else comes of it.
pub fn reads_on(file: &str) -> i32 {
    let mut before = None;
    loop {
        let now = fs::read_at(file, 0, &mut [0; 4]).map(drop);
        if before != Some(now) {
            match now {
                Ok(()) => println!("faults: I may read {file}"),
                Err(error) => println!("faults: {file}: {}", fs::describe(error)),
            }
            before = Some(now);
        }
        let _ = time::sleep_ms(200);
    }
}
