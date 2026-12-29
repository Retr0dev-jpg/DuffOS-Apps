//! `cargo xtask port`: programs that others have written in C, made into programs of DuffOS.
//!
//! What a port is stands in the file `port.txt` of its folder, `ports/<name>`, in lines `key = value`, where
//! `#` begins a remark:
//!
//! ```text
//! id = lua                         what its note says of the program: these three have to be there, and
//! name = Lua                       `about`, `prompt`, `asks`, `reaches` and the others that a note has may be
//! version = 5.4.7
//! address = https://.../lua.tar.gz where the sources come from, and the sum they must have
//! sha256 = 9fbf5e28...
//! folder = lua-5.4.7/src           where the files are in what is unpacked, if not at its top
//! files = lapi.c lcode.c           what is compiled. This line and the next can be there more than once
//! switches = -DLUA_COMPAT_5_3      what the compiler is told besides
//! licence = MIT                    under which it may be handed on, and the file among what was
//! licence_file = lua-5.4.7/COPYING unpacked that says so, which goes into the package
//! licence_begins = Copyright (C)   if it is a comment in that file: the words that it begins with
//! tests_address = https://...      where the tests come from that its authors have made for it, and
//! tests_sha256 = 8a4898ff...       their sum. They are fetched only by who asks for them
//! ```
//!
//! Without `address` the sources lie beside `port.txt`. The program is written to `target/ports/<id>`, and
//! its package beside it, if it has a window or belongs into the Command Prompt (`prompt = yes`): only those can be
//! installed. No source of a port is in this repository, and no program of DuffOS needs one, so nobody who builds DuffOS
//! needs a compiler for C or fetches anything.
//!
//! The library for C, which is in Rust (`libc`), is built as every program with floating-point numbers is. The
//! sources are compiled with clang, which knows this processor without any system around it on every machine, and are
//! linked by the linker that comes with Rust, with the same arguments as all other programs
//! (`.cargo/config.toml`). So a program in C runs at any address, at another one each time, and has no memory
//! that can be written and run.

use std::collections::BTreeSet;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use duffos_archive::names::Names;
use duffos_archive::{ArchiveError, Stop, gzip, tar};
use duffos_pack::{Sha256, Sum};

use crate::{LANGUAGES_FOLDER, Result, TARGET_FLOAT, cargo, check_target, folder, look_for_the_place, sign, target_folder};

/// The folder of the ports, in this repository and below `target`.
const PORTS_FOLDER: &str = "ports";
/// The file that says what a port is.
const PORT_FILE: &str = "port.txt";
/// The library for C: its folder and its package, and the file that Cargo makes of it for programs that are not in Rust.
const LIBRARY_FOLDER: &str = "libc";
const LIBRARY_PACKAGE: &str = "duffos-libc";
const LIBRARY_FILE: &str = "libduffos_libc.a";
/// What it is called in the file with the licences that goes into the package of a port (`licences.txt`): the one of
/// the program itself is in a file of its own.
const LIBRARY_NAME: &str = "The library for C";
/// The variable that names the compiler, if it is not found by itself.
const CLANG_VARIABLE: &str = "DUFFOS_CLANG";
/// Versions of clang that may be installed under a name with a number only.
const CLANG_VERSIONS: std::ops::RangeInclusive<u32> = 14..=40;
/// More than this no sources take, packed or unpacked.
const MOST_PACKED: u64 = 256 << 20;
const MOST_UNPACKED: u64 = 2 << 30;
/// What the file with the licence is called beside the program.
const LICENCE_FILE: &str = "licence.txt";

/// What a note says of its program that a port can say as well.
const NOTE_KEYS: [&str; 14] = [
    "id", "name", "version", "about", "window", "window_min", "single", "prompt", "opens", "icon", "asks", "reaches", "share", "needs",
];

/// What clang is told for every program.
const SWITCHES: [&str; 12] = [
    // This processor, and no system: whatever clang knows of one is wrong here.
    "--target=x86_64-unknown-none-elf",
    "-std=c11",
    "-O2",
    // It has to run at any address.
    "-fPIE",
    // Numbers of 80 bits are not in Rust. The headers refuse to be compiled without this.
    "-mlong-double-64",
    // What a thread has of its own is asked for by a function of the library: the system gives a program no
    // memory for that before it starts.
    "-femulated-tls",
    // This is POSIX and not C, and clang would make it of `sprintf`.
    "-fno-builtin-stpcpy",
    // Each function on its own, so that the linker leaves out what nobody calls.
    "-ffunction-sections",
    "-fdata-sections",
    // Tables for exceptions, which C has not.
    "-fno-asynchronous-unwind-tables",
    // The headers of this machine are for its own system. Those of clang about the compiler itself stay.
    "-nostdlibinc",
    // For a source that has something to say about DuffOS.
    "-D__duffos__=1",
];

// --- What is to be made -----------------------------------------------------------------------

/// Where sources come from.
#[derive(Debug, PartialEq, Eq)]
struct Source {
    address: String,
    sum: Sum,
}

/// What a `port.txt` says.
#[derive(Debug, PartialEq, Eq)]
struct Port {
    /// Nothing if the sources lie beside it.
    source: Option<Source>,
    /// The tests of its authors, if they have some that DuffOS is held against.
    tests: Option<Source>,
    folder: String,
    files: Vec<String>,
    switches: Vec<String>,
    licence_file: Option<String>,
    licence_begins: Option<String>,
    /// The lines of the note, without those that this tool adds.
    note: Vec<(String, String)>,
}

/// A sum as it is written: two digits for each byte.
fn sum_in(text: &str) -> Option<Sum> {
    let digits: Vec<u8> = text.chars().map(|digit| digit.to_digit(16).map(|digit| digit as u8)).collect::<Option<_>>()?;
    let (pairs, []) = digits.as_chunks::<2>() else { return None };
    pairs.iter().map(|[high, low]| high << 4 | low).collect::<Vec<u8>>().try_into().ok()
}

fn sum_text(sum: &Sum) -> String {
    sum.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// A name of an archive that is not packed in a way that is read here is refused before it is fetched.
fn is_archive(address: &str) -> bool {
    [".tar.gz", ".tgz"].iter().any(|ending| address.ends_with(ending))
}

impl Source {
    /// What the two lines say about it. `front` is what their keys begin with.
    fn of(address: Option<String>, sum: Option<String>, front: &str) -> std::result::Result<Option<Self>, String> {
        match (address, sum) {
            (None, None) => Ok(None),
            (Some(address), Some(sum)) => {
                if !address.starts_with("https://") || !is_archive(&address) {
                    return Err(format!("`{front}address` begins with \"https://\" and ends with \".tar.gz\" or \".tgz\""));
                }
                let sum = sum_in(&sum).ok_or_else(|| format!("`{front}sha256` is a sum of 64 digits, from 0 to f"))?;
                Ok(Some(Self { address, sum }))
            }
            _ => Err(format!("`{front}address` and `{front}sha256` belong together: what is fetched is held against its sum")),
        }
    }

    /// The file it is kept in below the folder of the port.
    fn file(&self, made: &Path) -> PathBuf {
        made.join(self.address.rsplit('/').next().unwrap_or("sources.tar.gz"))
    }

    /// The archive as it was fetched before, or put there by hand. Nothing if there is none, or if it is not what it should be: that
    /// is said then.
    fn kept(&self, made: &Path) -> Option<Vec<u8>> {
        let file = self.file(made);
        let bytes = fs::read(&file).ok()?;
        check_the_sum(&bytes, &self.sum, &file.display().to_string()).inspect_err(|why| println!("{why}")).ok()?;
        Some(bytes)
    }
}

impl Port {
    fn parse(text: &str) -> std::result::Result<Self, String> {
        let (mut address, mut sum, mut folder, mut licence, mut licence_file) = (None, None, None, None, None);
        let (mut tests_address, mut tests_sum, mut licence_begins) = (None, None, None);
        let (mut files, mut switches, mut note): (Vec<String>, Vec<String>, Vec<(String, String)>) = Default::default();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let wrong = |what: &str| format!("line {}: {what}", index + 1);
            let (key, value) = line.split_once('=').ok_or_else(|| wrong("a line is `key = value`"))?;
            let (key, value) = (key.trim(), value.trim().to_string());
            if value.is_empty() || value.chars().any(char::is_control) {
                return Err(wrong("there is nothing behind the \"=\", or something that cannot be printed"));
            }
            let words = || value.split_whitespace().map(str::to_string);
            let place = match key {
                "files" => {
                    files.extend(words());
                    continue;
                }
                "switches" => {
                    switches.extend(words());
                    continue;
                }
                "address" => &mut address,
                "sha256" => &mut sum,
                "tests_address" => &mut tests_address,
                "tests_sha256" => &mut tests_sum,
                "folder" => &mut folder,
                "licence" => &mut licence,
                "licence_file" => &mut licence_file,
                "licence_begins" => &mut licence_begins,
                key if NOTE_KEYS.contains(&key) => {
                    if note.iter().any(|(other, _)| other == key) {
                        return Err(wrong("this was said before"));
                    }
                    note.push((key.to_string(), value));
                    continue;
                }
                _ => return Err(wrong(&format!("nobody knows what {key:?} is"))),
            };
            if place.replace(value).is_some() {
                return Err(wrong("this was said before"));
            }
        }
        let port = Self {
            source: Source::of(address, sum, "")?,
            tests: Source::of(tests_address, tests_sum, "tests_")?,
            folder: folder.unwrap_or_default(),
            files,
            switches,
            licence_file,
            licence_begins,
            note,
        };
        port.check(licence.is_some())?;
        Ok(port)
    }

    /// Looks for what is missing, and for what cannot be meant.
    fn check(&self, has_licence: bool) -> std::result::Result<(), String> {
        let id = self.said("id").ok_or("it names no `id`, by which the system knows a program")?;
        if !duffos_pack::is_id(id) {
            return Err(format!("{id:?} is no `id`: small letters, digits and \"-\", the first one a letter"));
        }
        let version = self.said("version").ok_or("it names no `version`")?;
        if !duffos_pack::is_version(version) {
            return Err(format!("{version:?} is no `version`, such as 5.4.7"));
        }
        if self.said("name").is_none() {
            return Err("it names no `name`, which is what the user sees".into());
        }
        if !has_licence {
            return Err("it names no `licence`: what others have written is only handed on if they allow it".into());
        }
        if self.files.is_empty() {
            return Err("it names no `files` to compile".into());
        }
        let is_inside = |name: &&String| {
            !name.contains(['\\', ':']) && Path::new(name).components().all(|part| matches!(part, Component::Normal(_)))
        };
        if let Some(file) = self.licence_file.as_ref().filter(|file| !is_inside(file)) {
            return Err(format!("{file:?} is no `licence_file` inside of the sources"));
        }
        if self.licence_begins.is_some() && self.licence_file.is_none() {
            return Err("`licence_begins` says where the licence is in the `licence_file`, and that is not named".into());
        }
        if let Some(file) = self.files.iter().find(|file| !is_inside(file) || !file.ends_with(".c")) {
            return Err(format!("{file:?} is no file that can be compiled: its name ends with \".c\", and it lies in the folder"));
        }
        if !is_inside(&&self.folder) {
            return Err(format!("{:?} is no `folder` inside of the sources", self.folder));
        }
        Ok(())
    }

    /// What the note says under this key.
    fn said(&self, key: &str) -> Option<&str> {
        self.note.iter().find(|(own, _)| own == key).map(|(_, value)| value.as_str())
    }

    /// The text of the note: what the port says, and for which contract it was made.
    fn note_text(&self) -> String {
        let mut text = format!("abi = {}\n", duffos_abi::ABI_VERSION);
        for (key, value) in &self.note {
            let _ = writeln!(text, "{key} = {value}");
        }
        // A program that says nothing about it gets nothing. Without the line, the user would be asked about
        // everything that programs could do before there were permissions.
        if self.said("asks").is_none() {
            text.push_str("asks = nothing\n");
        }
        text
    }

    /// The note as a source in C. The section makes the linker put it where the system looks for it.
    fn note_source(&self) -> String {
        let name = duffos_abi::note::NAME;
        let mut text = self.note_text().into_bytes();
        text.resize(text.len().next_multiple_of(4), b'\n');
        let mut bytes: Vec<u8> = Vec::new();
        for number in [name.len() as u32, text.len() as u32, duffos_abi::note::TYPE] {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(name);
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend(text);
        let mut source = String::from("__attribute__((used, aligned(4), section(\".note.duffos\")))\nstatic const unsigned char duffos_note[] = {");
        for (index, byte) in bytes.iter().enumerate() {
            source.push_str(if index % 20 == 0 { "\n    " } else { " " });
            let _ = write!(source, "{byte},");
        }
        source.push_str("\n};\n");
        source
    }
}

// --- The sources ------------------------------------------------------------------------------

/// Whether these bytes are the ones that were meant.
fn check_the_sum(bytes: &[u8], wanted: &Sum, from: &str) -> std::result::Result<(), String> {
    let found = Sha256::of(bytes);
    if found == *wanted {
        return Ok(());
    }
    Err(format!(
        "{from} is not what {PORT_FILE} says: its SHA-256 is\n    {}\nand it should be\n    {}\nNothing of it is used.",
        sum_text(&found),
        sum_text(wanted)
    ))
}

/// The archive with the sources: the one that was fetched before, if it is still what it should be, and otherwise a new one.
fn fetch(source: &Source, into: &Path) -> Result<Vec<u8>> {
    if let Some(bytes) = source.kept(into) {
        return Ok(bytes);
    }
    let file = source.file(into);
    let part = file.with_added_extension("part");
    println!("Fetching {} ...", source.address);
    let mut curl = Command::new("curl");
    curl.args(["--fail", "--location", "--silent", "--show-error", "--proto", "=https", "--max-filesize", &MOST_PACKED.to_string()]);
    let status = curl.arg("--output").arg(&part).arg(&source.address).status();
    if !status.as_ref().is_ok_and(|status| status.success()) {
        let _ = fs::remove_file(&part);
        let why = status.map_or_else(|error| format!("curl cannot be started: {error}"), |status| format!("curl: {status}"));
        return Err(format!("{} was not fetched ({why}). It can be put there by hand as well, as {}", source.address, file.display()).into());
    }
    let bytes = fs::read(&part)?;
    if let Err(why) = check_the_sum(&bytes, &source.sum, &source.address) {
        fs::remove_file(&part)?;
        return Err(why.into());
    }
    fs::rename(&part, &file)?;
    Ok(bytes)
}

/// Unpacks a `.tar.gz` into a folder that is empty. What leads out of it, or is nothing but a link, is not there.
fn unpack(mut archive: &[u8], into: &Path) -> Result<()> {
    let said = |error: ArchiveError| error.to_string();
    let mut names = Names::new();
    let packed = gzip::Reader::open(&mut archive, MOST_UNPACKED).map_err(said)?;
    let mut things = tar::Reader::new(packed, Default::default());
    while let Some(entry) = things.next_entry().map_err(said)? {
        let path = into.join(names.add(&entry.name, entry.is_dir).map_err(said)?);
        if entry.is_dir {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = fs::File::create(&path)?;
        let mut written = Ok(());
        let unpacked = things.extract(&mut |piece| {
            written = file.write_all(piece);
            written.as_ref().map_err(|_| Stop).copied()
        });
        written.map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        unpacked.map_err(said)?;
    }
    Ok(())
}

/// A folder with nothing in it.
fn empty_folder(folder: PathBuf) -> Result<PathBuf> {
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

// --- The tools --------------------------------------------------------------------------------

/// The compiler for C, or words about how to get one.
fn find_clang() -> std::result::Result<PathBuf, String> {
    let named = env::var_os(CLANG_VARIABLE).filter(|name| !name.is_empty());
    let candidates = match &named {
        Some(name) => vec![PathBuf::from(name)],
        None => ["clang".into()].into_iter().chain(CLANG_VERSIONS.rev().map(|version| format!("clang-{version}").into())).collect(),
    };
    let runs = |name: &PathBuf| {
        let output = Command::new(name).arg("--version").stdin(Stdio::null()).output();
        output.is_ok_and(|output| output.status.success())
    };
    candidates.into_iter().find(runs).ok_or_else(|| {
        let why = match named {
            Some(name) => format!("{CLANG_VARIABLE} names {}, which cannot be started", Path::new(&name).display()),
            None => "it is not installed, or not found".into(),
        };
        format!(
            "a port needs clang, the compiler for C: {why}. (DuffOS and its own programs do not need it.)\n\
             Install it once:\n    \
             Debian, Ubuntu: sudo apt install clang\n    \
             Fedora:         sudo dnf install clang\n    \
             macOS:          xcode-select --install\n    \
             Windows:        winget install LLVM.LLVM\n\
             or name it in the variable {CLANG_VARIABLE}"
        )
    })
}

/// The linker that comes with Rust.
fn find_linker(folder: &Path) -> Result<PathBuf> {
    let said = |arguments: &[&str]| -> Result<String> {
        let output = Command::new("rustc").current_dir(folder).args(arguments).output()?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let about = said(&["--version", "--verbose"])?;
    let host = about.lines().find_map(|line| line.strip_prefix("host: ")).ok_or("rustc does not say what machine this is")?;
    let programs = Path::new(said(&["--print", "sysroot"])?.trim()).join("lib").join("rustlib").join(host).join("bin");
    let linker = programs.join(format!("rust-lld{}", env::consts::EXE_SUFFIX));
    if linker.is_file() { Ok(linker) } else { Err(format!("there is no linker {}, which comes with Rust", linker.display()).into()) }
}

/// What the linker is told for every program that calculates with floating-point numbers, out of `.cargo/config.toml`: the lines
/// `"link-arg=..."` of its target.
fn link_arguments(config: &str) -> Vec<&str> {
    let heading = format!("[target.{TARGET_FLOAT}]");
    let own = config.lines().map(str::trim).skip_while(|line| *line != heading).skip(1).take_while(|line| !line.starts_with('['));
    own.filter(|line| !line.starts_with('#')).filter_map(|line| line.split_once("\"link-arg=")?.1.split('"').next()).collect()
}

/// What the program calls and nobody has, out of what the linker says.
fn missing(said: &str) -> BTreeSet<&str> {
    said.lines().filter_map(|line| line.split_once("undefined symbol: ")).map(|(_, name)| name.trim()).collect()
}

// --- Making it --------------------------------------------------------------------------------

/// Clang, ready to compile one of the files in the folder `sources`: from there, so that a file is called the
/// same on every machine where the program says its name.
fn compiler(clang: &Path, sources: &Path) -> Command {
    let mut command = Command::new(clang);
    command.current_dir(sources).args(SWITCHES);
    command
}

/// Compiles the files of a port, as many at once as there are processors, and returns the objects, in the same order.
fn compile(clang: &Path, port: &Port, sources: &Path, headers: &Path, objects: &Path) -> Result<Vec<PathBuf>> {
    let object = |index: usize| objects.join(format!("{index:04}.o"));
    let next = AtomicUsize::new(0);
    let work = || -> std::result::Result<(), String> {
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(file) = port.files.get(index) else { return Ok(()) };
            let mut command = compiler(clang, sources);
            command.arg("-isystem").arg(headers).args(&port.switches).args(["-c", file, "-o"]).arg(object(index));
            if !command.status().is_ok_and(|status| status.success()) {
                // The others need not go on.
                next.store(port.files.len(), Ordering::Relaxed);
                return Err(format!("{file} cannot be compiled"));
            }
        }
    };
    let wanted = env::var("CARGO_BUILD_JOBS").ok().and_then(|jobs| jobs.parse().ok());
    let jobs = wanted.or_else(|| thread::available_parallelism().ok().map(Into::into)).unwrap_or(1).clamp(1, port.files.len());
    thread::scope(|scope| {
        let threads: Vec<_> = (0..jobs).map(|_| scope.spawn(work)).collect();
        threads.into_iter().try_for_each(|thread| thread.join().unwrap_or_else(|_| Err("a thread of this tool has failed".into())))
    })?;
    Ok((0..port.files.len()).map(object).collect())
}

/// Makes an object of the note.
fn compile_note(clang: &Path, port: &Port, objects: &Path) -> Result<PathBuf> {
    fs::write(objects.join("note.c"), port.note_source())?;
    if !compiler(clang, objects).args(["-c", "note.c", "-o", "note.o"]).status()?.success() {
        return Err("the note of the program cannot be compiled".into());
    }
    Ok(objects.join("note.o"))
}

/// Builds the library for C, and returns the file.
fn build_library(folder: &Path) -> Result<PathBuf> {
    let mut command = cargo(folder, "rustc", TARGET_FLOAT)?;
    command.args(["--package", LIBRARY_PACKAGE, "--crate-type", "staticlib"]);
    if !command.status()?.success() {
        return Err("the library for C cannot be built".into());
    }
    Ok(target_folder(folder).join(TARGET_FLOAT).join("release").join(LIBRARY_FILE))
}

/// Links the program.
fn link(folder: &Path, objects: &[PathBuf], library: &Path, program: &Path) -> Result<()> {
    let config = fs::read_to_string(folder.join(".cargo").join("config.toml"))?;
    let mut command = Command::new(find_linker(folder)?);
    command.args(["-flavor", "gnu"]).args(link_arguments(&config));
    // The names of the functions stay, as in the other programs, for looking up the address that a fault names.
    command.args(["--gc-sections", "--strip-debug", "--error-limit=0", "-o"]).arg(program).args(objects).arg(library);
    let output = command.output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        return Ok(());
    }
    let missing = missing(&said).into_iter().collect::<Vec<_>>().join(", ");
    if missing.is_empty() {
        return Err(format!("the program cannot be linked:\n{said}").into());
    }
    Err(format!(
        "{said}\nthe program calls what the library for C has not: {missing}.\n\
         What there is stands in the headers in {LIBRARY_FOLDER}/include. The rest has to be left out by a switch, or added to the library"
    )
    .into())
}

/// Holds a program against what the system asks of one, and against what the programs of DuffOS are.
pub fn check(code: &[u8]) -> std::result::Result<(), String> {
    let refused = |error| format!("it is not a program DuffOS would start: {error}");
    let image = duffos_exe::parse(code).map_err(refused)?;
    if !image.program.is_movable() {
        return Err("it only runs at one address".into());
    }
    duffos_permits::reach::check_note(image.manifest.get("asks"), image.manifest.get("reaches"))?;
    let mut parts = image.program;
    duffos_exe::relocate(&mut code.to_vec(), &mut parts, duffos_exe::Places::FIXED.image).map_err(refused)?;
    Ok(())
}

/// The ports there are in this repository, by their names.
fn names(apps: &Path) -> Vec<String> {
    let folders = fs::read_dir(apps.join(PORTS_FOLDER)).into_iter().flatten().flatten();
    let ports = folders.filter(|entry| entry.path().join(PORT_FILE).is_file());
    let mut names: Vec<_> = ports.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// `cargo xtask port` without a name: says what there is, and whether the compiler is there.
pub fn look() -> Result<()> {
    let names = names(&folder());
    println!("Ports: {}", if names.is_empty() { "none yet".into() } else { names.join(", ") });
    println!("Compiler for C: {}", find_clang()?.display());
    Ok(())
}

/// The folder that `cargo xtask port <what>` is about: the name of a port, or the way to any folder with a `port.txt`.
fn folder_of(what: &str, apps: &Path) -> Result<PathBuf> {
    let is_way = what.contains(['/', '\\']) || what == ".";
    let folder = if is_way { env::current_dir()?.join(what) } else { apps.join(PORTS_FOLDER).join(what) };
    if folder.join(PORT_FILE).is_file() {
        return Ok(folder);
    }
    Err(format!(
        "there is no {}. A port is named by its folder in {PORTS_FOLDER} (`cargo xtask port` says which there are), or by the way \
         to another folder",
        folder.join(PORT_FILE).display()
    )
    .into())
}

/// The comment in a source from the line on that begins with these words, without the signs that make it one.
fn comment_in(source: &str, begins: &str) -> Option<String> {
    let words = |line: &str| line.trim_start_matches([' ', '/', '*']).trim_end().to_string();
    let mut lines = source.lines().skip_while(|line| !words(line).starts_with(begins)).peekable();
    lines.peek()?;
    let comment: Vec<String> = lines.take_while(|line| !line.contains("*/")).map(words).collect();
    Some(comment.join("\n") + "\n")
}

/// Makes the package of a program, with the licence of what it is made of, and returns its file. Nothing if there can be none.
fn package(port: &Port, program: &Path, top: &Path, made: &Path, apps: &Path) -> Result<Option<PathBuf>> {
    let beside = empty_folder(made.join("package"))?;
    if let Some(licence) = &port.licence_file {
        let mut text = fs::read(top.join(licence)).map_err(|error| format!("cannot read {licence}: {error}"))?;
        if let Some(begins) = &port.licence_begins {
            let comment = comment_in(&String::from_utf8_lossy(&text), begins);
            text = comment.ok_or_else(|| format!("there is no {begins:?} in {licence}, where the licence should begin"))?.into();
        }
        fs::write(beside.join(LICENCE_FILE), text)?;
    }
    if !duffos_exe::Manifest::new(&port.note_text()).is_for_the_menu() {
        println!(
            "    no package: its note neither asks for a window nor says that it belongs into the Command Prompt \
             (`prompt = yes`), and only such programs can be installed"
        );
        return Ok(None);
    }
    // The library for C has parts of others in it as well.
    let licences = duffos_licences::of_a_program(apps, LIBRARY_PACKAGE, TARGET_FLOAT, LIBRARY_NAME)?;
    let packed = duffos_pack::host::pack(program, Some(&beside), &licences, Some(&apps.join(LANGUAGES_FOLDER)))?;
    let name = format!("{}-{}.{}", packed.description.id, packed.description.version, duffos_pack::ENDING);
    let file = made.join(name);
    fs::write(&file, &packed.bytes)?;
    println!("{} ({} KiB), with {}", file.display(), packed.bytes.len().div_ceil(1024), packed.files.join(", "));
    sign(apps, &file)?;
    Ok(Some(file))
}

/// A port that somebody has named: the folder with its `port.txt`, what that says, and the folder where everything
/// is that was fetched and made for it.
fn find(what: &str, apps: &Path) -> Result<(PathBuf, Port, PathBuf)> {
    let own = folder_of(what, apps)?;
    let file = own.join(PORT_FILE);
    let port = Port::parse(&fs::read_to_string(&file)?).map_err(|why| format!("{}: {why}", file.display()))?;
    let made = std::path::absolute(target_folder(apps).join(PORTS_FOLDER).join(port.said("id").unwrap_or_default()))?;
    fs::create_dir_all(&made)?;
    Ok((own, port, made))
}

/// Says whether a port can be made here without anything that would have to be fetched or installed first, and with `tests` the
/// same about the tests of its authors. The tests of the system ask this before they want one: they fetch nothing.
pub fn look_at(what: &str, tests: bool) -> Result<()> {
    let (_, port, made) = find(what, &folder())?;
    println!("Port: {}", port.said("id").unwrap_or_default());
    let (source, call) = if tests { (&port.tests, " --tests <folder>") } else { (&port.source, "") };
    match source {
        Some(source) if source.kept(&made).is_none() => {
            return Err(format!("{} was not fetched yet: `cargo xtask port {what}{call}` does that", source.address).into());
        }
        None if tests => return Err(no_tests(&port).into()),
        _ => {}
    }
    if !tests {
        find_clang()?;
    }
    Ok(())
}

fn no_tests(port: &Port) -> String {
    format!("the {PORT_FILE} of {} names no tests of its authors", port.said("id").unwrap_or_default())
}

/// Puts the tests that its authors have made for the program of a port into the folder `into`, which is there or not.
pub fn tests(what: &str, into: &str) -> Result<()> {
    let (_, port, made) = find(what, &folder())?;
    let source = port.tests.as_ref().ok_or_else(|| no_tests(&port))?;
    let archive = fetch(source, &made)?;
    unpack(&archive, Path::new(into)).map_err(|error| format!("{} cannot be unpacked: {error}", source.address).into())
}

/// Makes the program of a port, and its package if it can have one. With `copy`, the program is written there as well, or the
/// package if the name ends as that of one.
pub fn port(what: &str, copy: Option<&str>) -> Result<()> {
    // Before anything is fetched or built.
    let clang = find_clang()?;
    let apps = folder();
    check_target(&apps, TARGET_FLOAT)?;

    let (own, port, made) = find(what, &apps)?;
    let id = port.said("id").unwrap_or_default();
    let top = match &port.source {
        Some(source) => {
            let archive = fetch(source, &made)?;
            let sources = empty_folder(made.join("sources"))?;
            unpack(&archive, &sources).map_err(|error| format!("{} cannot be unpacked: {error}", source.address))?;
            sources
        }
        None => own,
    };
    let library = build_library(&apps)?;
    let objects = empty_folder(made.join("objects"))?;
    let headers = apps.join(LIBRARY_FOLDER).join("include");
    let mut parts = compile(&clang, &port, &top.join(&port.folder), &headers, &objects)?;
    parts.push(compile_note(&clang, &port, &objects)?);

    let program = made.join(format!("{id}{}", duffos_pack::PROGRAM_ENDING));
    link(&apps, &parts, &library, &program)?;
    let code = fs::read(&program)?;
    check(&code).map_err(|why| format!("{}: {why}", program.display()))?;
    look_for_the_place(&program, &apps);
    println!("{} ({} KiB)", program.display(), code.len().div_ceil(1024));
    let package = package(&port, &program, &top, &made, &apps)?;
    if let Some(copy) = copy {
        let is_package = Path::new(copy).extension().is_some_and(|ending| ending == duffos_pack::ENDING);
        let from = if is_package { package.ok_or("only a program that can be installed has a package")? } else { program };
        fs::copy(from, copy).map_err(|error| format!("cannot write {copy}: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LUA: &str = "\
        # A remark.\n\
        id = lua\n\
        name = Lua\n\
        version = 5.4.7\n\
        \n\
        address = https://example.org/ftp/lua-5.4.7.tar.gz\n\
        sha256 = 000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1D1E1F\n\
        folder = lua-5.4.7/src\n\
        files = lapi.c lcode.c\n\
        files = sub/more.c\n\
        switches = -DLUA_COMPAT_5_3 -O3\n\
        licence = MIT\n\
        licence_file = lua-5.4.7/doc/licence.html\n\
        tests_address = https://example.org/tests/lua.tgz\n\
        tests_sha256 = ff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f\n\
        about = A language = a library.\n";

    /// The text of a port in which this line stands in the place of the one with the same key.
    fn with(line: &str) -> String {
        let key = line.split('=').next().unwrap();
        let others: Vec<&str> = LUA.lines().filter(|other| !other.starts_with(key)).collect();
        format!("{}\n{line}\n", others.join("\n"))
    }

    fn scratch(name: &str) -> PathBuf {
        empty_folder(env::temp_dir().join(format!("duffos-port-{name}-{}", std::process::id()))).unwrap()
    }

    #[test]
    fn a_port_says_where_it_comes_from_and_how_it_is_made() {
        let port = Port::parse(LUA).unwrap();
        let source = port.source.as_ref().unwrap();
        assert_eq!(source.address, "https://example.org/ftp/lua-5.4.7.tar.gz");
        assert_eq!(source.sum, std::array::from_fn(|index| index as u8));
        assert_eq!(sum_text(&source.sum), "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
        assert_eq!(port.folder, "lua-5.4.7/src");
        assert_eq!(port.files, ["lapi.c", "lcode.c", "sub/more.c"]);
        assert_eq!(port.switches, ["-DLUA_COMPAT_5_3", "-O3"]);
        assert_eq!(port.licence_file.as_deref(), Some("lua-5.4.7/doc/licence.html"));
        assert_eq!(
            port.note_text(),
            "abi = 1\nid = lua\nname = Lua\nversion = 5.4.7\nabout = A language = a library.\nasks = nothing\n"
        );
        assert!(Port::parse(&with("asks = files")).unwrap().note_text().ends_with("asks = files\n"));
        assert!(Port::parse(&with("prompt = yes")).unwrap().note_text().contains("\nprompt = yes\n"));
        let tests = port.tests.as_ref().unwrap();
        assert_eq!((tests.address.as_str(), tests.sum[0]), ("https://example.org/tests/lua.tgz", 255));
        assert_eq!(tests.file(Path::new("made")), Path::new("made/lua.tgz"));
        // Without an address the sources lie beside it.
        let own = Port::parse("id = a\nname = A\nversion = 1\nlicence = ours\nfiles = a.c\n").unwrap();
        assert_eq!((own.source, own.folder.as_str(), own.switches.len()), (None, "", 0));
    }

    #[test]
    fn what_a_port_cannot_mean_is_refused() {
        for (line, why) in [
            ("address = http://example.org/lua.tar.gz", "https://"),
            ("address = https://example.org/lua.zip", ".tar.gz"),
            ("sha256 = 0001", "`sha256` is a sum of 64 digits"),
            ("tests_address = http://example.org/tests.tgz", "`tests_address` begins"),
            ("tests_sha256 = 0001", "`tests_sha256` is a sum of 64 digits"),
            ("sha256 = 000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1D1E1x", "64 digits"),
            ("id = Lua", "is no `id`"),
            ("version = 5.4 beta", "is no `version`"),
            ("folder = ../elsewhere", "no `folder` inside"),
            ("folder = /etc", "no `folder` inside"),
            ("licence_file = ../licence", "no `licence_file` inside"),
            ("files = ../lapi.c", "no file that can be compiled"),
            ("files = lapi.h", "no file that can be compiled"),
            ("files =", "nothing behind"),
            ("file = lapi.c", "nobody knows what \"file\" is"),
            ("files", "a line is `key = value`"),
        ] {
            let error = Port::parse(&with(line)).unwrap_err();
            assert!(error.contains(why), "{line}: {error}");
        }
        for (key, why) in [
            ("id", "no `id`"),
            ("name", "no `name`"),
            ("version", "no `version`"),
            ("licence =", "no `licence`"),
            ("files", "no `files`"),
            ("sha256", "belong together"),
            ("address", "belong together"),
            ("tests_address", "`tests_address` and `tests_sha256` belong together"),
        ] {
            let text: Vec<&str> = LUA.lines().filter(|line| !line.starts_with(key)).collect();
            let error = Port::parse(&text.join("\n")).unwrap_err();
            assert!(error.contains(why), "{key}: {error}");
        }
        for twice in ["id = lua", "folder = src", "licence = MIT"] {
            assert_eq!(Port::parse(&format!("{LUA}{twice}\n")).unwrap_err(), "line 17: this was said before");
        }
    }

    #[test]
    fn a_licence_can_be_a_comment_in_a_source() {
        let source = "#define SAID \"Copyright (C) 1994\"\n/****\n* Copyright (C) 1994 Lua.org.\n*\n* Permission is\n*   granted.\n****/\nint b;\n";
        assert_eq!(comment_in(source, "Copyright (C)").unwrap(), "Copyright (C) 1994 Lua.org.\n\nPermission is\ngranted.\n");
        assert_eq!(comment_in(source, "Copyleft"), None);
        let port = |licence: &str| Port::parse(&with(licence));
        assert_eq!(port("licence_begins = Copyright (C)").unwrap().licence_begins.as_deref(), Some("Copyright (C)"));
        let nowhere = format!("{}\nlicence_begins = x\n", LUA.replace("licence_file", "# "));
        assert!(Port::parse(&nowhere).unwrap_err().contains("not named"));
    }

    #[test]
    fn a_wrong_sum_is_refused() {
        let sum = Sha256::of(b"right");
        assert_eq!(check_the_sum(b"right", &sum, "it"), Ok(()));
        let error = check_the_sum(b"wrong", &sum, "https://example.org/a.tgz").unwrap_err();
        assert!(error.starts_with("https://example.org/a.tgz is not what port.txt says"), "{error}");
        assert!(error.contains(&sum_text(&sum)) && error.contains(&sum_text(&Sha256::of(b"wrong"))));
        // One that was fetched before is not fetched again as long as it is the right one.
        let folder = scratch("sum");
        fs::write(folder.join("a.tgz"), b"right").unwrap();
        let source = Source { address: "https://example.org/a.tgz".into(), sum };
        assert_eq!(fetch(&source, &folder).unwrap(), b"right");
        // And another one is not used.
        fs::write(folder.join("a.tgz"), b"wrong").unwrap();
        assert_eq!(source.kept(&folder), None);
        fs::remove_dir_all(folder).unwrap();
    }

    /// A tar with these files, packed with gzip.
    fn packed(files: &[(&str, &str)]) -> Vec<u8> {
        let mut plain = Vec::new();
        let mut put = |piece: &[u8]| {
            plain.extend_from_slice(piece);
            Ok(())
        };
        let mut tar = tar::Writer::new(&mut put, Default::default());
        for (name, contents) in files {
            let mut rest = contents.as_bytes();
            tar.add_file(name, None, rest.len() as u64, &mut |buffer| std::io::Read::read(&mut rest, buffer).map_err(|_| Stop)).unwrap();
        }
        tar.finish().unwrap();
        let mut packed = Vec::new();
        let mut put = |piece: &[u8]| {
            packed.extend_from_slice(piece);
            Ok(())
        };
        let mut gzip = gzip::Writer::new(&mut put, None, None, Default::default()).unwrap();
        gzip.write(&plain).unwrap();
        gzip.finish().unwrap();
        packed
    }

    #[test]
    fn sources_are_unpacked_and_nowhere_else() {
        let folder = scratch("unpack");
        let archive = packed(&[("a-1.0/src/main.c", "int main;"), ("a-1.0/README", "read me")]);
        unpack(&archive, &folder).unwrap();
        assert_eq!(fs::read_to_string(folder.join("a-1.0/src/main.c")).unwrap(), "int main;");
        assert_eq!(fs::read_to_string(folder.join("a-1.0/README")).unwrap(), "read me");
        assert!(unpack(&archive[..archive.len() / 2], &folder).is_err());
        assert!(unpack(b"no archive", &folder).is_err());

        // A name that leads out of the folder. The tool that packs refuses to write one, so it is put into a tar by hand.
        let mut head = [0u8; 512];
        head[..12].copy_from_slice(b"../outside.c");
        head[100..124].copy_from_slice(b"0000644\x000000000\x000000000\x00");
        head[124..136].copy_from_slice(b"00000000000\0");
        head[136..148].copy_from_slice(b"00000000000\0");
        head[148..156].fill(b' ');
        head[156] = b'0';
        let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let mut packed = Vec::new();
        let mut put = |piece: &[u8]| {
            packed.extend_from_slice(piece);
            Ok(())
        };
        let mut gzip = gzip::Writer::new(&mut put, None, None, Default::default()).unwrap();
        gzip.write(&[&head[..], &[0; 1024]].concat()).unwrap();
        gzip.finish().unwrap();
        let error = unpack(&packed, &folder).unwrap_err().to_string();
        assert!(error.contains("leads out of the folder"), "{error}");
        assert!(!folder.with_file_name("outside.c").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_port_is_linked_as_every_other_program_is() {
        let config = fs::read_to_string(folder().join(".cargo").join("config.toml")).unwrap();
        let arguments = link_arguments(&config);
        for argument in ["-nostdlib", "--pie", "--no-dynamic-linker", "--pack-dyn-relocs=relr", "-zrelro", "--entry=_start"] {
            assert!(arguments.contains(&argument), "{argument} is not in {arguments:?}");
        }
        assert_eq!(link_arguments("[target.other]\n\"-C\", \"link-arg=--pie\",\n"), [""; 0]);
    }

    #[test]
    fn what_the_library_has_not_is_named_once() {
        let said = "rust-lld: error: undefined symbol: fork\n>>> referenced by a.c\n>>>               0000.o:(run)\n\n\
                    rust-lld: error: undefined symbol: accept\n>>> referenced by b.c\nrust-lld: error: undefined symbol: fork\n";
        assert_eq!(missing(said).into_iter().collect::<Vec<_>>(), ["accept", "fork"]);
        assert!(missing("rust-lld: error: cannot open x.o\n").is_empty());
    }

    /// The compiler for the tests that need one. Where there is none they say that they are left out.
    fn clang() -> Option<PathBuf> {
        if cfg!(windows) {
            println!("left out: nobody has tried yet to make programs in C on Windows");
            return None;
        }
        find_clang().inspect_err(|why| println!("left out: {why}")).ok()
    }

    /// From the sources in C to a program that the system would start. It takes a compiler for C, which nothing else in this
    /// repository does, and the target for programs with floating-point numbers.
    #[test]
    fn a_program_in_c_is_one_that_the_system_starts() {
        if clang().is_none() {
            return;
        }
        if let Err(why) = check_target(&folder(), TARGET_FLOAT) {
            return println!("left out: {why}");
        }
        let every = folder().join(LIBRARY_FOLDER).join("tests").join("every");
        let made = scratch("every");
        let file = made.join("every.app");
        port(every.to_str().unwrap(), file.to_str()).unwrap();
        let code = fs::read(&file).unwrap();
        check(&code).unwrap();
        let image = duffos_exe::parse(&code).unwrap();
        assert_eq!((image.manifest.get("id"), image.manifest.get("asks")), (Some("every"), Some("programs")));
        assert!(!image.program.segments().iter().any(|segment| segment.writable && segment.executable));

        // One that calls what is not there is not made, and the words say what that is.
        let wrong = empty_folder(made.join("wrong")).unwrap();
        fs::write(wrong.join("port.txt"), "id = wrong\nname = Wrong\nversion = 1\nlicence = ours\nfiles = wrong.c\n").unwrap();
        fs::write(wrong.join("wrong.c"), "int fork(void);\nint main(void) { return fork(); }\n").unwrap();
        let error = port(wrong.to_str().unwrap(), None).unwrap_err().to_string();
        assert!(error.contains("what the library for C has not: fork."), "{error}");

        // Functions that are to be called before `main` would not be: the system calls none, and does not start a program that
        // has some.
        let before = "__attribute__((constructor)) static void first(void) { volatile int one = 1; (void)one; }";
        fs::write(wrong.join("wrong.c"), format!("{before}\nint main(void) {{ return 0; }}\n")).unwrap();
        let error = port(wrong.to_str().unwrap(), None).unwrap_err().to_string();
        assert!(error.contains("it is not a program DuffOS would start"), "{error}");

        // One whose note names a server that no maker can know.
        let note = "id = wrong\nname = Wrong\nversion = 1\nlicence = ours\nfiles = wrong.c\nasks = network\n";
        fs::write(wrong.join("port.txt"), format!("{note}reaches = api.example.com, 192.168.1.20\n")).unwrap();
        fs::write(wrong.join("wrong.c"), "int main(void) { return 0; }\n").unwrap();
        let error = port(wrong.to_str().unwrap(), None).unwrap_err().to_string();
        assert!(error.contains("\"192.168.1.20\" is in the network of whoever uses the program"), "{error}");
        fs::remove_dir_all(made).unwrap();
    }

    /// Whoever compiles for the library without the switch for `long double` is told so by the headers.
    #[test]
    fn a_program_with_numbers_of_80_bits_is_refused_by_the_headers() {
        let Some(clang) = clang() else { return };
        let headers = folder().join(LIBRARY_FOLDER).join("include");
        let made = scratch("long-double");
        fs::write(made.join("a.c"), "#include <math.h>\ndouble half(double x) { return x / 2; }\n").unwrap();
        let compiles = |without: &str| {
            let mut command = Command::new(&clang);
            command.current_dir(&made).args(SWITCHES.iter().filter(|switch| **switch != without)).arg("-isystem").arg(&headers);
            let output = command.args(["-c", "a.c", "-o", "a.o"]).output().unwrap();
            (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
        };
        assert_eq!(compiles(""), (true, String::new()));
        let (is_good, said) = compiles("-mlong-double-64");
        assert!(!is_good && said.contains("-mlong-double-64"), "{said}");
        fs::remove_dir_all(made).unwrap();
    }
}
