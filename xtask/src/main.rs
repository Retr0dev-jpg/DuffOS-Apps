//! The tools of the programs' folder.
//!
//! ```text
//! cargo xtask build                    build every program listed in programs.txt,
//!                                      and the packages of those that go on the
//!                                      volume as one
//! cargo xtask pack <package> [<file>]  build one program and make its package
//! cargo xtask release <id>-<version>   make the package that a release of this
//!                                      name carries, and the words of its page
//! cargo xtask published <file>         say the line that a package has in the list of
//!                                      what was published
//! cargo xtask new <name>               start a new program from the template
//! cargo xtask port <name> [<file>]     make a program of DuffOS of one that others
//!                                      have written in C
//! cargo xtask words                    say which texts have no translation
//! cargo xtask help                     show what there is
//! ```
//!
//! The programs are built for DuffOS, not for the machine they are built
//! on, so a plain `cargo build` in this folder does not build them: it
//! builds what runs here, which is this tool.
//!
//! Those that calculate with floating-point numbers are built for another Rust
//! target than the rest: `programs.txt` says which, with the word `float`.
//!
//! A package is one file, ending `.duff`, that holds a program and the
//! files that go with it; the Installer of DuffOS installs a program from
//! it. What is in a package and how it is read is in the crate
//! `duffos-pack` of the system, which this tool makes packages with.
//!
//! Every package has a file `licences.txt`: what others have written in the program,
//! and the licences they want beside it (`duffos_licences`). If a crate cannot go
//! along, because it has no licence or one that nobody has looked at, there is no package.
//!
//! A version that was published never comes again with something else in it. What was
//! published is in the list `published.txt`, which `pack` and `release` hold their
//! packages against; how is in `duffos_pack::published`.
//!
//! What `pack` and `release` make is signed if the variable `DUFFOS_SIGNING_KEY`
//! names the file of a key. The tool of the system does that (`cargo xtask sign`
//! there, and `cargo xtask keygen` for the key). Without it a package is not signed,
//! and can be installed all the same: everybody can build.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use duffos_pack::published::{self, line_of};

mod port;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The Rust target the programs are built for.
const TARGET_PLAIN: &str = "x86_64-unknown-none";
/// The one for programs that calculate with floating-point numbers;
/// `.cargo/config.toml` says why it is this one.
const TARGET_FLOAT: &str = "x86_64-unknown-linux-musl";
/// The word in the list that makes the difference.
const FLOAT: &str = "float";
/// The file that lists the programs.
const LIST_FILE: &str = "programs.txt";
/// The folder beside the sources of a program whose files go into its
/// package with it.
const PACKED_FOLDER: &str = "files";
/// The folder with the texts of the programs in other languages. A package
/// takes those of its program with it.
const LANGUAGES_FOLDER: &str = "languages";
/// The folder below `target` that the packages are written to.
const PACKAGES_FOLDER: &str = "packages";
/// The variable that names the file of the key that packages are signed with.
const KEY_VARIABLE: &str = "DUFFOS_SIGNING_KEY";
/// Where a new program goes on the volume of DuffOS: as a package among
/// the samples, to be installed from there.
const NEW_ON_VOLUME: &str = "/samples";

const HELP: &str = "\
The tools of the programs of DuffOS

USAGE:
    cargo xtask <command>

COMMANDS:
    build      Build every program listed in programs.txt, for DuffOS
               (target/x86_64-unknown-none/release/<package>; the ones
               with the word \"float\" for the target that calculates with
               floating-point numbers, x86_64-unknown-linux-musl), and make
               the package of each program whose path in the list ends
               with .duff (target/packages/<name of the package>)
    pack <package> [<file>]
               Build one program and make its package: the program's file,
               what lies in <package>/files, the licences of what others
               have written in it (licences.txt), and the texts of the
               program in other languages (languages/<tag>/<id>.txt), as
               one file that the Installer of DuffOS installs. Without
               <file> it is written to
               target/packages/<id>-<version>.duff
    release <id>-<version>
               Build the programs and make the package of the one that says
               this id and this version of itself, as a release of that name
               carries it (target/packages/<id>-<version>.duff), with the
               words for the page of the release beside it (...-<version>.md,
               the title on the first line). It prints the line that
               published.txt gets once the release is out
    published <file>
               Say the line that this package has in published.txt, the
               list of what was published. `pack` and `release` make no
               package with a number of that list and something else in
               it: the program needs a higher number then
    new <name>
               Start a new program from the template: a folder <name> with
               a Cargo.toml and a src/main.rs that opens a window, its name
               in the workspace and a line in programs.txt. <name> is the
               id of the program: small letters, digits and \"-\"
    port [<name> [<file> | --tests <folder> | --look [--tests]]]
               Make a program of DuffOS of one that others have written in C:
               ports/<name>/port.txt says where its sources are, which sum they
               have and how they are compiled. They are fetched once and kept in
               target/ports/<id>, where the program is written to as well, and to
               <file> if that is given. This needs clang, and nothing else here
               does. In the place of <name> the way to another folder with a
               port.txt can stand. A <file> that ends in .duff gets the package.
               With --tests the tests that its authors have made for it are
               put into <folder>; with --look it says whether everything that is
               needed is here, and fetches nothing. Without <name> it says which
               ports there are, and whether clang is there
    words      Say which texts of the programs and of the system have no
               translation in one of the languages in the folders
               `languages`, and what is wrong in the files there
    help       Show this text

ENVIRONMENT:
    DUFFOS_CLANG
               The clang that `port` calls, if it does not find the right one
    DUFFOS_SIGNING_KEY
               The file of a key: `pack` and `release` sign with it. Such a key
               is made with `cargo xtask keygen` in the repository of the system

An image of DuffOS with these programs on it is built in the repository of
the system, with `cargo xtask image` there.
";

/// The folder of the programs: the one this tool lives in.
fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in a subdirectory of the programs' folder")
        .to_path_buf()
}

/// One line of the list: a package and, if its program is part of the
/// image of DuffOS, the path of its file on the volume.
#[derive(Debug, PartialEq, Eq)]
struct Listed {
    package: String,
    /// Whether it calculates with floating-point numbers.
    float: bool,
    volume_path: Option<String>,
}

impl Listed {
    /// The Rust target the program is built for.
    fn target(&self) -> &'static str {
        if self.float { TARGET_FLOAT } else { TARGET_PLAIN }
    }

    /// The name of the package the program goes on the volume as, if it
    /// goes there as one.
    fn packed_as(&self) -> Option<&str> {
        let name = self.volume_path.as_deref()?.rsplit('/').next()?;
        let (_, ending) = name.rsplit_once('.')?;
        ending.eq_ignore_ascii_case(duffos_pack::ENDING).then_some(name)
    }
}

/// Reads the list of the programs. Lines that are empty or begin with `#`
/// say nothing.
fn parse_list(text: &str) -> Result<Vec<Listed>> {
    let mut listed: Vec<Listed> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let wrong = |what: &str| format!("{LIST_FILE}, line {}: {what}", index + 1);
        let mut words = line.split_whitespace().peekable();
        let package = words.next().unwrap_or_default();
        let float = words.next_if_eq(&FLOAT).is_some();
        let volume_path = words.next().map(String::from);
        if words.next().is_some() {
            return Err(wrong("a line names a package, may say \"float\", and names at most one path").into());
        }
        if volume_path.as_deref().is_some_and(|path| !path.starts_with('/') || path.ends_with('/')) {
            return Err(wrong("the path on the volume begins with \"/\" and ends with the name of a file").into());
        }
        if listed.iter().any(|other| other.package == package) {
            return Err(wrong("this package is listed twice").into());
        }
        listed.push(Listed {
            package: package.to_string(),
            float,
            volume_path,
        });
    }
    Ok(listed)
}

/// Fails with words that say what to do if this Rust target is not installed.
fn check_target(folder: &Path, target: &str) -> Result<()> {
    let Ok(output) = Command::new("rustc").current_dir(folder).args(["--print", "sysroot"]).output() else {
        // Without `rustc` to ask, the build itself says what is wrong.
        return Ok(());
    };
    let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if output.status.success() && !sysroot.join("lib").join("rustlib").join(target).join("lib").is_dir() {
        let which = if target == TARGET_FLOAT { " that calculate with floating-point numbers" } else { "" };
        return Err(format!(
            "the Rust target {target}, which the programs of DuffOS{which} are built for, is not installed.\n\
             Install it once with: rustup target add {target}"
        )
        .into());
    }
    Ok(())
}

/// Where Cargo puts what it builds.
fn target_folder(folder: &Path) -> PathBuf {
    env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| folder.join("target"))
}

/// Where the file of a program that was built is.
fn built_file(folder: &Path, program: &Listed) -> PathBuf {
    target_folder(folder).join(program.target()).join("release").join(&program.package)
}

/// Builds these programs for DuffOS: Cargo is called once for each target
/// that one of them needs, and once for each that is packed. That one is built by itself, because
/// it would be another one together with others, and what is published under a number is
/// always the same.
fn build_programs(folder: &Path, programs: &[&Listed]) -> Result<()> {
    let of = |target: &str| programs.iter().copied().filter(|program| program.target() == target).collect::<Vec<_>>();
    let wanted = [TARGET_PLAIN, TARGET_FLOAT].map(|target| (target, of(target)));
    let wanted = || wanted.iter().filter(|(_, programs)| !programs.is_empty());
    for (target, _) in wanted() {
        check_target(folder, target)?;
    }
    for (target, programs) in wanted() {
        let (packed, together): (Vec<_>, Vec<_>) = programs.iter().copied().partition(|program| program.packed_as().is_some());
        if !together.is_empty() {
            compile(folder, target, &together)?;
        }
        for program in packed {
            compile(folder, target, &[program])?;
        }
    }
    Ok(())
}

/// Cargo, ready to `build` something for DuffOS, or to do what else `verb` says.
fn cargo(folder: &Path, verb: &str, target: &str) -> Result<Command> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(folder);
    command.args([verb, "--release", "--target", target]);
    // The same sources make the same programs wherever they lie, and do not
    // say where: the build tool of the system builds them in the same way. What runs the tests of this
    // tool does not stand in the place of the compiler, so they do without it.
    if !cfg!(test) {
        duffos_pack::host::build_alike(&mut command, folder, target)?;
    }
    // The options that make a program run at any address are in
    // `.cargo/config.toml`; flags from the environment would take their
    // place.
    command.env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS");
    Ok(command)
}

/// Has Cargo build these programs for this target.
fn compile(folder: &Path, target: &str, programs: &[&Listed]) -> Result<()> {
    let mut command = cargo(folder, "build", target)?;
    for program in programs {
        command.args(["--package", &program.package]);
    }
    if !command.status()?.success() {
        return Err("the build of the programs failed".into());
    }
    programs.iter().for_each(|program| look_for_the_place(&built_file(folder, program), folder));
    Ok(())
}

/// Says so if a program that was built names the place of the system's sources after all.
fn look_for_the_place(file: &Path, folder: &Path) {
    if let Some(place) = fs::read(file).ok().and_then(|bytes| duffos_pack::host::carries_the_place(&bytes, folder)) {
        println!("Note: {} names the folder the system was built in ({place}); its size depends on that name.", file.display());
    }
}

/// Makes the package of a program that was built, writes it to `file` and
/// says what it holds. If its number was published with something else in it, that is an
/// error for one that others will get (`goes_out`), and only said of any other.
fn write_package(folder: &Path, program: &Listed, file: &Path, goes_out: bool) -> Result<duffos_pack::host::Made> {
    let built = built_file(folder, program);
    let code = fs::read(&built)?;
    let wrong = |error| format!("{}: {error}", built.display());
    let name = duffos_pack::host::describe(&code).map_err(|error| wrong(error.to_string()))?.name;
    port::check(&code).map_err(wrong)?;
    let licences = duffos_licences::of_a_program(folder, &program.package, program.target(), &name)?;
    let beside = folder.join(&program.package).join(PACKED_FOLDER);
    let made = duffos_pack::host::pack(&built, Some(&beside), &licences, Some(&folder.join(LANGUAGES_FOLDER)))?;
    let number = published::List::read(folder)?.check(&made.bytes);
    if goes_out {
        number.as_ref().map_err(String::as_str)?;
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("cannot make {}: {error}", parent.display()))?;
    }
    fs::write(file, &made.bytes).map_err(|error| format!("cannot write {}: {error}", file.display()))?;
    println!(
        "{} ({} KiB): the package of {} {} ({}), with {}",
        file.display(),
        made.bytes.len().div_ceil(1024),
        made.description.name,
        made.description.version,
        made.description.id,
        made.files.join(", ")
    );
    if let Err(error) = number {
        println!("    Note: {error}");
    }
    Ok(made)
}

/// Signs the package in `file` if there is a key, and says so if there is none.
/// Returns whether it is signed.
fn sign(folder: &Path, file: &Path) -> Result<bool> {
    let Some(key) = env::var_os(KEY_VARIABLE).filter(|key| !key.is_empty()) else {
        println!("    not signed (no key given; {KEY_VARIABLE} names the file of one)");
        return Ok(false);
    };
    // The paths are seen from here, and the tool runs in its own folder.
    let here = env::current_dir()?;
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(folder.parent().unwrap_or(folder).join(duffos_pack::host::SYSTEM_FOLDER));
    command.args(["xtask", "sign"]).arg(here.join(file)).arg("--key").arg(here.join(key));
    if command.status()?.success() { Ok(true) } else { Err(format!("{} was not signed", file.display()).into()) }
}

/// Builds every program of the list and says where each of them is.
fn build() -> Result<()> {
    let folder = folder();
    let listed = parse_list(&fs::read_to_string(folder.join(LIST_FILE))?)?;
    if listed.is_empty() {
        println!("{LIST_FILE} lists no program.");
        return Ok(());
    }
    build_programs(&folder, &listed.iter().collect::<Vec<_>>())?;
    for program in &listed {
        let file = built_file(&folder, program);
        let size = fs::metadata(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?.len();
        match (&program.volume_path, program.packed_as()) {
            (Some(path), Some(name)) => {
                let packed = target_folder(&folder).join(PACKAGES_FOLDER).join(name);
                write_package(&folder, program, &packed, false)?;
                println!("    on the volume of DuffOS as {path}");
            }
            (Some(path), None) => {
                println!("{} ({} KiB), on the volume of DuffOS as {path}", file.display(), size.div_ceil(1024));
            }
            (None, _) => println!("{} ({} KiB)", file.display(), size.div_ceil(1024)),
        }
    }
    Ok(())
}

/// Builds one program and makes its package.
fn pack(package: &str, file: Option<&str>) -> Result<()> {
    let folder = folder();
    if !folder.join(package).join("Cargo.toml").is_file() {
        return Err(format!("there is no program {package:?} in {}", folder.display()).into());
    }
    // A program that is not in the list can be packed as well. Nothing says of
    // it that it calculates with floating-point numbers.
    let listed = parse_list(&fs::read_to_string(folder.join(LIST_FILE))?)?;
    let program = listed.into_iter().find(|program| program.package == package).unwrap_or_else(|| Listed {
        package: package.to_string(),
        float: false,
        volume_path: None,
    });
    build_programs(&folder, &[&program])?;
    let file = match file {
        Some(file) => PathBuf::from(file),
        None => {
            let code = fs::read(built_file(&folder, &program))?;
            let description = duffos_pack::host::describe(&code).map_err(|error| format!("{package}: {error}"))?;
            let name = format!("{}-{}.{}", description.id, description.version, duffos_pack::ENDING);
            target_folder(&folder).join(PACKAGES_FOLDER).join(name)
        }
    };
    write_package(&folder, &program, &file, true)?;
    sign(&folder, &file)?;
    Ok(())
}

// --- The release of a program -----------------------------------------------------

/// The page of the system, for the words of a release.
const SYSTEM_PAGE: &str = "https://github.com/Retr0dev-jpg/DuffOS";

/// What a release of this program is called: its id and its version. The
/// tag, the release and the package all carry this name.
fn release_name(description: &duffos_pack::Description) -> String {
    format!("{}-{}", description.id, description.version)
}

/// The version a `Cargo.toml` names in its section `[<section>]`: what
/// stands between the quotes of the line `version = "..."` there. A
/// package that takes the version of its workspace has no such line.
fn version_in(manifest: &str, section: &str) -> Option<String> {
    let heading = format!("[{section}]");
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == heading;
            continue;
        }
        let value = line.strip_prefix("version").map(str::trim_start).and_then(|rest| rest.strip_prefix('='));
        if let Some(value) = value.filter(|_| inside) {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// The version of the system the programs are built against: the one the
/// `Cargo.toml` in its folder names, next to this folder.
fn system_version(folder: &Path) -> Result<String> {
    let manifest = folder.parent().unwrap_or(folder).join(duffos_pack::host::SYSTEM_FOLDER).join("Cargo.toml");
    let text = fs::read_to_string(&manifest).map_err(|error| format!("cannot read {}: {error}", manifest.display()))?;
    version_in(&text, "workspace.package").ok_or_else(|| format!("{} names no version", manifest.display()).into())
}

/// What the page of a release says: its title on the first line, and
/// after an empty line the rest. `file` is the name of the package; its
/// checksum is the file whoever publishes the release puts beside it. `signed`
/// says whether the package is.
fn notes(made: &duffos_pack::host::Made, file: &str, system: &str, signed: bool) -> String {
    let description = &made.description;
    let title = format!("{} {}", description.name, description.version);
    let mut what = format!("{title}, a program for [DuffOS]({SYSTEM_PAGE}).");
    if !description.about.is_empty() {
        what.push(' ');
        what.push_str(&description.about);
    }
    let holds = made.files.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ");
    let table = format!(
        "| File | What it is |\n|---|---|\n\
         | `{file}` | The package, {} KiB: {holds}. The Installer of DuffOS installs the program from it. |\n\
         | `{file}.sha256` | Its SHA-256 checksum: `sha256sum --check {file}.sha256` |",
        made.bytes.len().div_ceil(1024)
    );
    let mut made_for = format!("Made for DuffOS {system}: the program was built against the SDK of that version.");
    if !description.needs.is_empty() {
        let needs = duffos_pack::needs::Need::text(&description.needs);
        made_for.push_str(&format!(" It needs `{needs}`; the Installer refuses it as long as something of that is missing."));
    }
    let reaches = "A package gets to a machine as a file on the volume of the system, where a double click on it in the \
                   File Explorer starts the Installer. `curl -o` with the address of the file fetches it there; the \
                   README of this repository says how it gets there without a network.";
    let maker = if signed {
        "The package is signed. The Installer says by whom, as far as the computer knows, and lets only a package of \
         the same maker take its place later."
    } else {
        "The package is not signed: its sums show that it arrived as it was made, not who made it."
    };
    [title.as_str(), what.as_str(), table.as_str(), made_for.as_str(), reaches, maker].join("\n\n") + "\n"
}

/// Builds every program of the list and makes the package of the one that
/// says this id and this version of itself, with the words for the page of
/// its release beside it.
fn release(name: &str) -> Result<()> {
    let folder = folder();
    let listed = parse_list(&fs::read_to_string(folder.join(LIST_FILE))?)?;
    let system = system_version(&folder)?;
    build_programs(&folder, &listed.iter().collect::<Vec<_>>())?;
    let mut others: Vec<String> = Vec::new();
    for program in &listed {
        let code = fs::read(built_file(&folder, program))?;
        // A program without a window has no package.
        let Ok(description) = duffos_pack::host::describe(&code) else {
            continue;
        };
        if release_name(&description) != name {
            others.push(release_name(&description));
            continue;
        }
        // It may have been built with the others until now.
        build_programs(&folder, &[program])?;
        let packed = target_folder(&folder).join(PACKAGES_FOLDER);
        let file = format!("{name}.{}", duffos_pack::ENDING);
        let made = write_package(&folder, program, &packed.join(&file), true)?;
        let signed = sign(&folder, &packed.join(&file))?;
        let words = packed.join(format!("{name}.md"));
        fs::write(&words, notes(&made, &file, &system, signed)).map_err(|error| format!("cannot write {}: {error}", words.display()))?;
        println!("{}: what the page of the release says, its title first", words.display());
        println!("Once it is out, {} gets this line:\n{}", published::FILE, line_of(&made.bytes)?);
        return Ok(());
    }
    Err(format!(
        "no program of this folder is {name:?}. A release is called by the id and the version of its program; \
         the programs that can be packed are {}",
        others.join(", ")
    )
    .into())
}

/// Says the line that a package has in the list of what was published.
fn published(file: &Path) -> Result<()> {
    let package = fs::read(file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    println!("{}", line_of(&package).map_err(|error| format!("{}: {error}", file.display()))?);
    Ok(())
}

// --- The words --------------------------------------------------------------------

/// Holds the texts of the programs and of the system next to this folder
/// against their translations.
fn look_at_words() -> Result<duffos_lang::host::Report> {
    let folder = folder();
    let system = folder.parent().unwrap_or(&folder).join(duffos_pack::host::SYSTEM_FOLDER);
    Ok(duffos_lang::host::check(&system, &folder)?)
}

/// Says what the languages lack. It is an error if they lack anything.
fn words() -> Result<()> {
    let report = look_at_words()?;
    print!("{report}");
    if report.is_complete() { Ok(()) } else { Err("not every text has its translation".into()) }
}

// --- A new program ----------------------------------------------------------------

/// The `Cargo.toml` of a new program. `{id}` stands for its id.
const TEMPLATE_MANIFEST: &str = r#"[package]
name = "{id}"
version = "1.0.0"
edition.workspace = true
publish.workspace = true
description = "A DuffOS program."

[dependencies]
duffos-sdk = { workspace = true, features = ["gui"] }

# A program runs inside DuffOS only: there is nothing in it that the test
# runner of the build machine could start.
[[bin]]
name = "{id}"
path = "src/main.rs"
test = false
bench = false
"#;

/// The `src/main.rs` of a new program. `{id}` stands for its id, `{name}`
/// for what it is called.
const TEMPLATE_SOURCE: &str = r##"//! {name}: a DuffOS program.
//!
//! It opens a window, says a few words in it and ends when the window is
//! closed or Escape is pressed. Everything else is yours to write.

#![no_std]
#![no_main]

extern crate alloc;

use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::font::{CELL_H, CELL_W};
use duffos_sdk::gui::keyboard::Key;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::window::{Window, WindowEvent};
use duffos_sdk::println;

// What the system knows of the program before it starts it. The id is the
// name the system keeps it under; the name is what people read, in the
// Menu and on the title bar; the picture is drawn on a grid of 64 by 64.
duffos_sdk::program! {
    main: main,
    id: "{id}",
    name: "{name}",
    version: env!("CARGO_PKG_VERSION"),
    window: "360x200",
    window_min: "240x120",
    icon: "#3A6FD8 block 4 4 56 56 12; #FFFFFF disc 32 32 12",
    about: "A new program.",
    // What the program may do beyond its window, its settings and its own folder: the user is asked whether he
    // allows it. The words for it are listed at `duffos_sdk::program!`.
    // asks: "documents, network",
    // Which servers it uses, 16 at the most: the user allows them together with the program. About any other one he
    // is asked.
    // reaches: "api.example.com, *.example.com:443",
}

const WORDS: &str = "Hello from {name}.";

/// Draws what the window shows.
fn paint(canvas: &mut Canvas<'_>) {
    let bounds = canvas.bounds();
    let mut painter = Painter::new(canvas);
    painter.fill(bounds, theme::SURFACE);
    let width = WORDS.chars().count() as i32 * CELL_W as i32;
    painter.text((bounds.w - width) / 2, (bounds.h - CELL_H as i32) / 2, WORDS, theme::TEXT);
}

/// Where the program begins.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{name} shows itself in a window, and the system has given it none.");
        return 1;
    };
    loop {
        window.draw(|canvas| {
            paint(canvas);
            canvas.bounds()
        });
        match window.next_event() {
            WindowEvent::Close | WindowEvent::CloseRequest => return 0,
            WindowEvent::Key(key) if key.pressed && key.key == Key::Escape => return 0,
            _ => {}
        }
    }
}
"##;

/// What a program with this id is called until its maker says otherwise:
/// the id with a capital letter in front and blanks for its dashes.
fn name_of(id: &str) -> String {
    let words = id.replace('-', " ");
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => words,
    }
}

/// The text of the workspace's `Cargo.toml` with one more member, in front
/// of this tool. The list of the members may be written on one line or on
/// several.
fn with_member(manifest: &str, id: &str) -> Result<String> {
    let cannot = || format!("Cargo.toml has no list `members = [..., \"xtask\"]` to add {id:?} to");
    let mut start = None;
    let mut offset = 0;
    for line in manifest.split_inclusive('\n') {
        if line.trim_start().starts_with("members") {
            start = Some(offset);
            break;
        }
        offset += line.len();
    }
    let start = start.ok_or_else(cannot)?;
    let end = start + manifest[start..].find(']').ok_or_else(cannot)?;
    let own = start + manifest[start..end].rfind("\"xtask\"").ok_or_else(cannot)?;
    Ok(format!("{}\"{id}\", {}", &manifest[..own], &manifest[own..]))
}

/// Starts a new program from the template.
fn new(id: &str) -> Result<()> {
    let folder = folder();
    if !duffos_pack::is_id(id) {
        return Err(format!(
            "{id:?} cannot be the id of a program: an id has small letters, digits and \"-\", begins with a letter \
             and is {} characters long at most",
            duffos_pack::MAX_ID_BYTES
        )
        .into());
    }
    let own = folder.join(id);
    if own.exists() {
        return Err(format!("{} is there already", own.display()).into());
    }
    let list = fs::read_to_string(folder.join(LIST_FILE))?;
    if parse_list(&list)?.iter().any(|program| program.package == id) {
        return Err(format!("{LIST_FILE} lists a program {id:?} already").into());
    }
    let manifest = with_member(&fs::read_to_string(folder.join("Cargo.toml"))?, id)?;
    let name = name_of(id);

    fs::create_dir_all(own.join("src"))?;
    fs::write(own.join("Cargo.toml"), TEMPLATE_MANIFEST.replace("{id}", id))?;
    fs::write(own.join("src").join("main.rs"), TEMPLATE_SOURCE.replace("{id}", id).replace("{name}", &name))?;
    fs::write(folder.join("Cargo.toml"), manifest)?;
    let line = format!("{id} {NEW_ON_VOLUME}/{id}.{}\n", duffos_pack::ENDING);
    let list = if list.is_empty() || list.ends_with('\n') { list + &line } else { list + "\n" + &line };
    fs::write(folder.join(LIST_FILE), list)?;

    println!("{}: a new program, \"{name}\".", own.display());
    println!("    cargo xtask pack {id}      builds it and makes its package");
    println!("    cargo xtask run            in the repository of the system: an image with the package as");
    println!("                               {NEW_ON_VOLUME}/{id}.{}, which the File Explorer opens", duffos_pack::ENDING);
    Ok(())
}

fn run() -> Result<()> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] | ["help" | "--help" | "-h"] => print!("{HELP}"),
        ["build"] => build()?,
        ["pack", package] => pack(package, None)?,
        ["pack", package, file] => pack(package, Some(file))?,
        ["release", name] => release(name)?,
        ["published", file] => published(Path::new(file))?,
        ["new", id] => new(id)?,
        ["port"] => port::look()?,
        ["port", what, "--tests", folder] => port::tests(what, folder)?,
        ["port", what, "--look"] => port::look_at(what, false)?,
        ["port", what, "--look", "--tests"] => port::look_at(what, true)?,
        ["port", what] => port::port(what, None)?,
        ["port", what, file] => port::port(what, Some(file))?,
        ["words"] => words()?,
        ["pack" | "release" | "published" | "new" | "port", ..] => return Err("see `cargo xtask help` for what this command takes".into()),
        [other, ..] => return Err(format!("unknown command or too many words: {other:?} (see `cargo xtask help`)").into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    // Cargo calls this tool in the place of the compiler when it builds the programs.
    if let Some(code) = duffos_pack::host::stand_in_for_the_compiler() {
        return code;
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_packages_and_where_they_go() {
        let listed = parse_list(
            "# a remark\n\nhello   /samples/hello.app\nclock\nwatch /samples/Watch-2.0.DUFF\ncurves float /samples/curves.app\nplotter float\n",
        )
        .unwrap();
        assert_eq!(
            listed,
            [
                Listed {
                    package: "hello".into(),
                    float: false,
                    volume_path: Some("/samples/hello.app".into()),
                },
                Listed {
                    package: "clock".into(),
                    float: false,
                    volume_path: None,
                },
                Listed {
                    package: "watch".into(),
                    float: false,
                    volume_path: Some("/samples/Watch-2.0.DUFF".into()),
                },
                Listed {
                    package: "curves".into(),
                    float: true,
                    volume_path: Some("/samples/curves.app".into()),
                },
                Listed {
                    package: "plotter".into(),
                    float: true,
                    volume_path: None,
                },
            ]
        );
        // The one that goes on the volume as a package.
        let packed: Vec<Option<&str>> = listed.iter().map(Listed::packed_as).collect();
        assert_eq!(packed, [None, None, Some("Watch-2.0.DUFF"), None, None]);
        // Those that calculate with floating-point numbers are built for
        // another target, and land in another folder.
        let folder = folder();
        assert!(built_file(&folder, &listed[0]).ends_with("x86_64-unknown-none/release/hello"));
        assert!(built_file(&folder, &listed[3]).ends_with("x86_64-unknown-linux-musl/release/curves"));
        assert!(parse_list("").unwrap().is_empty());
    }

    #[test]
    fn a_list_that_makes_no_sense_is_refused_with_its_line() {
        for (text, line) in [
            ("hello samples/hello.app", 1),
            ("hello /samples/", 1),
            ("hello /a.app more", 1),
            ("hello /a.app float", 1),
            ("hello float /a.app more", 1),
            ("hello Float /a.app", 1),
            ("hello /a.app\nhello /b.app", 2),
            ("# fine\nhello\nhello", 3),
        ] {
            let error = parse_list(text).unwrap_err().to_string();
            assert!(error.starts_with(&format!("programs.txt, line {line}: ")), "{text:?}: {error}");
        }
    }

    #[test]
    fn the_list_of_this_folder_is_sound() {
        let listed = parse_list(&fs::read_to_string(folder().join(LIST_FILE)).unwrap()).unwrap();
        assert!(!listed.is_empty());
        for program in listed {
            assert!(folder().join(&program.package).join("Cargo.toml").is_file(), "{}", program.package);
        }
    }

    #[test]
    fn a_release_is_called_by_the_id_and_the_version_of_its_program() {
        let description = duffos_pack::Description {
            id: "clock".into(),
            name: "Clock".into(),
            version: "1.1.0".into(),
            program: "clock.app".into(),
            about: "Shows the time and the date.".into(),
            needs: Vec::new(),
        };
        assert_eq!(release_name(&description), "clock-1.1.0");

        let mut made = duffos_pack::host::Made {
            description,
            files: vec!["clock.app".into(), "readme.txt".into()],
            bytes: vec![0; 2049],
        };
        let words = notes(&made, "clock-1.1.0.duff", "0.4.0", false);
        let mut lines = words.lines();
        assert_eq!(lines.next(), Some("Clock 1.1.0"));
        assert_eq!(lines.next(), Some(""));
        assert_eq!(
            lines.next(),
            Some("Clock 1.1.0, a program for [DuffOS](https://github.com/Retr0dev-jpg/DuffOS). Shows the time and the date.")
        );
        assert!(words.contains("| `clock-1.1.0.duff` | The package, 3 KiB: `clock.app`, `readme.txt`. The Installer"), "{words}");
        assert!(words.contains("`sha256sum --check clock-1.1.0.duff.sha256`"), "{words}");
        assert!(words.contains("Made for DuffOS 0.4.0:"), "{words}");
        assert!(words.ends_with("\n\nThe package is not signed: its sums show that it arrived as it was made, not who made it.\n"), "{words}");
        assert!(words.contains("`curl -o` with the address of the file"), "{words}");

        assert!(!words.contains("It needs"), "{words}");

        // A program that says nothing about itself gets no empty sentence.
        made.description.about.clear();
        made.description.needs = duffos_pack::needs::Need::list("words >= 1.2, system >= 0.7.0").unwrap();
        let words = notes(&made, "clock-1.1.0.duff", "0.4.0", true);
        assert!(words.contains("\n\nThe package is signed. ") && !words.contains("not signed"), "{words}");
        assert!(words.contains("(https://github.com/Retr0dev-jpg/DuffOS).\n\n| File |"), "{words}");
        assert!(words.contains(" It needs `words >= 1.2, system >= 0.7.0`; the Installer refuses it "), "{words}");
    }

    #[test]
    fn a_version_is_read_from_the_section_that_names_it() {
        let manifest = "[package]\nname = \"clock\"\n# Its own.\nversion = \"1.0.0\"\n\n[dependencies]\nversion = \"9\"\n";
        assert_eq!(version_in(manifest, "package").as_deref(), Some("1.0.0"));
        assert_eq!(version_in(manifest, "dependencies").as_deref(), Some("9"));
        assert_eq!(version_in(manifest, "workspace.package"), None);
        assert_eq!(version_in("[package]\nversion.workspace = true\n", "package"), None);
        let workspace = "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.4.0\"\nedition = \"2024\"\n";
        assert_eq!(version_in(workspace, "workspace.package").as_deref(), Some("0.4.0"));
        // The system these programs are built against names one.
        assert!(system_version(&folder()).is_ok_and(|version| !version.is_empty()));
    }

    /// What others have written in the programs names a licence that somebody has looked at, and its text is there
    /// (`duffos_licences`). A crate that was taken over into this folder has to have its text beside its `Cargo.toml`.
    #[test]
    fn what_is_in_the_programs_can_be_given_to_others() {
        let listed = parse_list(&fs::read_to_string(folder().join(LIST_FILE)).unwrap()).unwrap();
        let targets = [TARGET_PLAIN, TARGET_FLOAT];
        let workspace = duffos_licences::Workspace::read(&folder(), &targets).unwrap();
        let mut parts = duffos_licences::Parts::default();
        for target in targets {
            let programs = listed.iter().filter(|program| program.target() == target);
            workspace.add(&mut parts, &programs.map(|program| program.package.as_str()).collect::<Vec<_>>(), target).unwrap();
        }
        let page = parts.page("All of it").unwrap();
        // One of the encrypted connections, one that was taken over, the fonts in that, and the list its names of
        // letters are from.
        for there in ["\nrustls 0.23.49 ", "\nhayro-font 0.6.0 ", "Copyright 2014 PDFium Authors.", "Copyright 2002-2019 Adobe "] {
            assert!(page.contains(there), "{there}");
        }

        // A package has what is in its own program.
        let clock = duffos_licences::of_a_program(&folder(), "clock", TARGET_PLAIN, "Clock").unwrap();
        assert!(clock.starts_with("Clock: what others have written in it\n"), "{clock}");
        assert!(clock.contains("\nnoto-sans-mono-bitmap 0.4.0 ") && clock.contains("The Noto Project Authors"), "{clock}");
        assert!(!clock.contains("rustls") && !clock.contains("hayro"), "{clock}");
        // What it is built with is of DuffOS, and may go into any program.
        assert!(clock.contains("\nduffos-sdk ") && clock.contains("Copyright (c) 2026 Retr0dev-jpg"), "{clock}");
    }

    #[test]
    fn every_text_has_its_translation() {
        let report = look_at_words().unwrap();
        assert!(report.is_complete(), "{report}");
    }

    /// The version of a package of this folder: its own, or the one of the
    /// workspace, which it takes if it names none.
    fn version_of(package: &str) -> String {
        let own = fs::read_to_string(folder().join(package).join("Cargo.toml")).unwrap();
        version_in(&own, "package")
            .or_else(|| version_in(&fs::read_to_string(folder().join("Cargo.toml")).unwrap(), "workspace.package"))
            .unwrap()
    }

    /// The id that the note of a program names, which can be another one than the name of its
    /// package. The source of a program can lie in the folder of another one.
    fn id_of(package: &str) -> Option<String> {
        let own = folder().join(package);
        let manifest = fs::read_to_string(own.join("Cargo.toml")).unwrap();
        let quoted = |line: &str| line.trim().split('"').nth(1).map(String::from);
        let path = manifest.lines().find(|line| line.starts_with("path = ")).and_then(quoted).unwrap_or("src/main.rs".into());
        let source = fs::read_to_string(own.join(path)).unwrap();
        source.lines().find(|line| line.trim_start().starts_with("id: ")).and_then(quoted)
    }

    #[test]
    fn no_program_has_a_number_that_is_used_up() {
        // What is in a package is known once it is built, so `pack` and `release` look at that. But
        // if nobody knows what was published, a program that still has the number is wrong.
        let list = published::List::read(&folder()).unwrap();
        let listed = parse_list(&fs::read_to_string(folder().join(LIST_FILE)).unwrap()).unwrap();
        assert_eq!(id_of("clock-seconds").as_deref(), Some("clock"));
        for program in listed {
            let Some(id) = id_of(&program.package) else { continue };
            let version = version_of(&program.package);
            let is_used_up = list.of(&id, &version).is_some_and(|published| published.sum.is_none());
            assert!(!is_used_up, "{id} {version} was published ({}): {} needs a higher number", published::FILE, program.package);
        }
    }

    #[test]
    fn every_release_is_in_the_list_of_what_was_published() {
        // A copy of the repository without its tags, or without git, has nothing to say here.
        let tags = |more: &[&str]| -> Vec<String> {
            let output = Command::new("git").current_dir(folder()).arg("tag").args(more).output();
            let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default();
            text.lines().map(String::from).collect()
        };
        let list = published::List::read(&folder()).unwrap();
        // The release that is being made of this very commit is not out yet.
        let being_made = tags(&["--points-at", "HEAD"]);
        for tag in tags(&[]).iter().filter(|tag| !being_made.contains(tag)) {
            let number = tag.match_indices('-').map(|(at, _)| (&tag[..at], &tag[at + 1..]));
            let Some((id, version)) = number.into_iter().find(|(_, version)| version.starts_with(|c: char| c.is_ascii_digit())) else {
                continue;
            };
            assert!(
                list.of(id, version).is_some(),
                "{tag} is a release, and {} has no line for it: `cargo xtask published <file>` says it",
                published::FILE
            );
        }
    }

    #[test]
    fn the_readme_says_the_version_of_every_program() {
        // The rows of the table of the programs: "| Clock | 1.0.0 | `clock/` | ... |".
        let readme = fs::read_to_string(folder().join("README.md")).unwrap();
        let mut rows: Vec<(String, String)> = Vec::new();
        for line in readme.lines() {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if let [_, _, version, place, ..] = cells.as_slice()
                && let Some(package) = place.strip_prefix('`').and_then(|rest| rest.strip_suffix("/`"))
            {
                rows.push((package.to_string(), (*version).to_string()));
            }
        }
        let listed = parse_list(&fs::read_to_string(folder().join(LIST_FILE)).unwrap()).unwrap();
        for program in &listed {
            let version = version_of(&program.package);
            let said = rows.iter().find(|(package, _)| *package == program.package).map(|(_, version)| version.as_str());
            assert_eq!(
                said,
                Some(version.as_str()),
                "README.md: the table of the programs wants a row for `{}/` with its version, {version}",
                program.package
            );
        }
        for (package, _) in &rows {
            assert!(
                listed.iter().any(|program| program.package == *package),
                "README.md: the table of the programs has a row for `{package}/`, which {LIST_FILE} does not list"
            );
        }
    }

    #[test]
    fn a_new_program_gets_a_name_and_a_place_in_the_workspace() {
        assert_eq!(name_of("clock"), "Clock");
        assert_eq!(name_of("my-first-program"), "My first program");
        let manifest = "[workspace]\nresolver = \"3\"\nmembers = [\"hello\", \"xtask\"]\ndefault-members = [\"xtask\"]\n";
        assert_eq!(
            with_member(manifest, "clock").unwrap(),
            "[workspace]\nresolver = \"3\"\nmembers = [\"hello\", \"clock\", \"xtask\"]\ndefault-members = [\"xtask\"]\n"
        );
        assert!(with_member("[workspace]\nmembers = [\n    \"hello\",\n]\n", "clock").is_err());
        assert!(with_member("[workspace]\ndefault-members = [\"xtask\"]\n", "clock").is_err());
        // A list on several lines.
        assert_eq!(
            with_member("members = [\n    \"hello\",\n    \"xtask\"]\ndefault-members = [\"xtask\"]\n", "clock").unwrap(),
            "members = [\n    \"hello\",\n    \"clock\", \"xtask\"]\ndefault-members = [\"xtask\"]\n"
        );
        // The workspace of this folder can take one.
        let own = fs::read_to_string(folder().join("Cargo.toml")).unwrap();
        assert!(with_member(&own, "clock-of-the-test").unwrap().contains("\"clock-of-the-test\", \"xtask\"]"));
    }

    #[test]
    fn the_template_is_filled_in_everywhere() {
        let manifest = TEMPLATE_MANIFEST.replace("{id}", "my-tool");
        assert!(manifest.contains("name = \"my-tool\"\nversion = \"1.0.0\""));
        assert_eq!(manifest.matches("my-tool").count(), 2);
        let source = TEMPLATE_SOURCE.replace("{id}", "my-tool").replace("{name}", &name_of("my-tool"));
        assert!(source.contains("id: \"my-tool\","));
        assert!(source.contains("name: \"My tool\","));
        assert!(source.contains("Hello from My tool."));
        assert!(!source.contains("{id}") && !source.contains("{name}"));
    }
}
