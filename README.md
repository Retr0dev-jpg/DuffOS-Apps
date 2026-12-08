# DuffOS Apps

The programs of [DuffOS](https://github.com/Retr0dev-jpg/DuffOS): each of
them a Rust crate that is built into one file, a `.app`, which the system
loads into an address space of its own and runs outside the kernel.

This folder is a Cargo workspace next to the repository of the system. It
needs that repository beside it, under the name `DuffOS`: the SDK every
program is built against lives there (`../DuffOS/sdk`), because it is one
half of every system call and changes together with the other half.

The two repositories are fetched into one folder, and this one under the
name the system looks for, which has a blank where the name of the
repository has a hyphen:

```
git clone https://github.com/Retr0dev-jpg/DuffOS.git
git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
```

They belong together commit by commit. The CI of the system builds a
branch with the branch of the same name here, or with `main` where there
is none; a version of the system names the commit of the programs it is
made with in a file of its own (`scripts/apps-commit.txt` there). So this
repository carries no tags of the system: what is tagged and released
here are single programs, each with a version of its own
([Releases](#releases)).

| Folder | What it is |
|---|---|
| `notepad/`, `explorer/`, `prompt/`, `settings/`, `taskmgr/` | The five programs of the desktop. They go to `/System/Apps` on the volume, and the Menu always lists them. |
| `installer/` | The sixth program of the system: installs a program from its package. The File Explorer starts it for a file whose name ends with `.duff`. |
| `hello/` | The first program: says where it runs, prints the files named after it, ends with a code. Shows the SDK in sixty lines. It has no window. |
| `peek/` | A small program with a window: shows any file as text or as numbers. It draws its own picture and says that it opens every kind of file. |
| `clock/` | A program that is distributed as a package: Clock 1.0.0, which brings a text file along (`clock/files/`). |
| `clock-seconds/` | Clock 1.1.0: the source of `clock`, built so that it shows the seconds too. It is there so that a newer version can be installed over an older one. |
| `faults/` | Does on purpose what a program may not do (reads kernel memory, divides by zero, never ends ...), to show that the system ends it and nothing else. It also writes packages that are wrong, for the Installer to refuse. The scenarios of the system run every mode of it. |
| `xtask/` | The tool of this folder (`cargo xtask ...`). |
| `programs.txt` | The list of the programs, and where each goes on the volume of DuffOS. |
| `.cargo/config.toml` | How a program is compiled and linked. |

## The programs and their versions

| Program | Version | Folder | Where it is |
|---|---|---|---|
| Notepad | 0.4.0 | `notepad/` | Part of the system: `/System/Apps/notepad.app` |
| File Explorer | 0.4.0 | `explorer/` | Part of the system: `/System/Apps/explorer.app` |
| Command Prompt | 0.4.0 | `prompt/` | Part of the system: `/System/Apps/prompt.app` |
| Settings | 0.4.0 | `settings/` | Part of the system: `/System/Apps/settings.app` |
| Task Manager | 0.4.0 | `taskmgr/` | Part of the system: `/System/Apps/taskmgr.app` |
| Installer | 0.4.0 | `installer/` | Part of the system: `/System/Apps/installer.app` |
| Clock | 1.0.0 | `clock/` | The package [`clock-1.0.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-1.0.0); the image of the system carries it in `/samples` |
| Clock | 1.1.0 | `clock-seconds/` | The package [`clock-1.1.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-1.1.0); the image of the system carries it in `/samples` |
| Peek | 0.4.0 | `peek/` | The package [`peek-0.4.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/peek-0.4.0); in the image of the system as `/samples/peek.app` |
| Hello | 0.4.0 | `hello/` | In the image of the system as `/samples/hello.app`. It has no window, so there is no package of it |
| Faults | 0.4.0 | `faults/` | In the image of the system as `/samples/faults.app`. It has no window, so there is no package of it |

The six programs of the system, Peek, Hello and Faults carry the version
of the system they belong to, which is the version of this workspace
(`[workspace.package]` in `Cargo.toml`). Clock has a version of its own,
in the `Cargo.toml` of its folder. `cargo test` holds this table against
those files and against `programs.txt`: a version that is raised and a
program that is added each want their row here.

## Building

Once, the Rust target for code without an operating system underneath:

```
rustup target add x86_64-unknown-none
```

Then, in this folder:

```
cargo xtask build
```

builds every program listed in `programs.txt` and says where the files
are (`target/x86_64-unknown-none/release/<package>`), and makes the
packages of the programs that go on the volume as one
(`target/packages/`). A plain `cargo build` does not build the programs:
they are built for DuffOS, not for this machine. `cargo test` runs the
tests of what does run here.

To try a program, build an image of the system: in `../DuffOS`,

```
cargo xtask run
```

builds the kernel and the programs, puts each program where `programs.txt`
says, and starts the system in QEMU. At the Command Prompt a program is
started by the path of its file:

```
/> /samples/hello.app /samples/hello.txt
/> cd samples
/samples> hello.app numbers.txt > /tmp/said.txt
/samples> faults.app
```

Ctrl+C ends a program that runs at the prompt; the Task Manager lists every
program and ends the one that is marked.

## A new program

```
cargo xtask new stopwatch
```

makes the folder `stopwatch` with a `Cargo.toml` and a `src/main.rs` that
opens a window and says hello in it, adds the package to the workspace
and a line to `programs.txt`:

```
stopwatch /samples/stopwatch.duff
```

With that line the next image of the system carries the package of the
program in `/samples`, where a double click in the File Explorer installs
it. The name is the id of the program: small letters, digits and `-`,
beginning with a letter.

## A program

```rust
#![no_std]
#![no_main]

use duffos_sdk::{env, fs, println};

duffos_sdk::program! {
    main: main,
    id: "hello",
    name: "Hello",
    version: env!("CARGO_PKG_VERSION"),
}

fn main() -> i32 {
    println!("Hello from {}", env::path());
    for path in env::arguments() {
        match fs::read_to_string(path) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                println!("{path}: {error}");
                return 1;
            }
        }
    }
    0
}
```

* There is no standard library. `core` and `alloc` are there: `Box`,
  `Vec`, `String` and `format!` work, on memory the SDK asks the system
  for.
* `program!` names the function the program begins with and says what the
  program is. All of it goes into a note inside the file, and the system
  starts no file without that note; the Menu, the File Explorer and the
  Installer read the note without starting the program.

  | Line | What it says |
  |---|---|
  | `main` | The function the program begins with. It returns nothing, or the code the program ends with. |
  | `id` | The name the system knows the program by: small letters, digits and `-`. Its keys in the registry are under `apps/<id>/`. |
  | `name` | What people read: in the Menu, on the title bar, in the Task Manager. |
  | `version` | Usually `env!("CARGO_PKG_VERSION")`, the version in `Cargo.toml`. |
  | `window: "640x400"` | The program has a window, of this size at first. Without this line it writes to whoever started it and gets no window. |
  | `window_min: "320x200"` | The window cannot be made smaller than this. |
  | `icon` | The picture of the program: the name of one of the system's pictures (`"gear"`, `"notepad"`, `"package"` ...), or a drawing on a grid of 64 by 64, as in `clock` and `peek`: layers of one colour (`#RRGGBB`, or `tint` for the colour of text) made of `disc x y r`, `ring x y r w`, `line x1 y1 x2 y2 w`, `block x y w h r` and `outline`. |
  | `single: "yes"` | There is one window of the program at a time: starting it again brings that window to the front. |
  | `opens: "txt, md"` | The endings of the files the program opens; `"*"` for every file. The File Explorer offers the program under "Open with" for them, and hands it the path of the file as its first argument. |
  | `about` | A sentence about the program. It goes into the package, and the Installer shows it. |

* What the SDK offers: `env` (arguments, the path of the program, its
  current folder), `io` and the macros `print!` and `println!` (the output
  goes to whoever started the program: the window of the prompt, or the
  file after `>`), `fs` (whole files and parts of them, folders, the
  volume), `time`, `mem`, `process` (ending, starting another program,
  reading what it writes, waiting for it), `registry` (the program's own
  keys, `apps/<id>/...`, and reading the rest), `programs` (what a file
  says about its program, the programs the system knows, the kind of a
  file), `packages` (reading, installing and removing packages: only a
  program of the system may write where they go).
* With the feature `gui` of the SDK: `gui::window` (the window, its
  events, drawing into it, menus), `gui::canvas`, `painter`, `font`,
  `theme` and `icons` (the drawing code the desktop itself draws with),
  `gui::widgets` (buttons, text fields, scroll bars, dialogs, the file
  picker, the chooser of "Open with"), `gui::text` (text that is being
  edited), `clipboard`, and `files` (copying, moving and deleting with a
  report of what was done).
* A path that does not begin with `/` is read from the current folder of
  the program, which is the folder the prompt was in when it started it.
* A program has one thread, and neither floating-point nor vector
  registers: the compiler is told so, and a program that uses one anyway
  is ended.
* A program that panics prints where and why and ends with code 101. A
  program that does what it may not (touches memory that is not its own,
  runs an instruction that is the kernel's) is ended by the system, which
  writes the reason to the log and hands it to whoever started the
  program. If the program had a window, the desktop says so in a notice.
* A program may read every file. It may change files under `/Home`, and
  elsewhere outside `/System` and `/Apps`; those two are for the programs
  of the system, which are the files in `/System/Apps`. The same holds
  for the registry: a program writes below `apps/<its id>/`, and only a
  program of the system writes `system/...` and `types/...`.

To add a program by hand instead of with `cargo xtask new`: a new folder
with a `Cargo.toml` like the one of `hello` (note the `[[bin]]` section)
and a `src/main.rs`, its name in `members` of the workspace's
`Cargo.toml`, and a line in `programs.txt`.

## Packages

A program is distributed as a package: one file, ending `.duff`, with the
program and the files that go with it.

```
cargo xtask pack clock
```

builds the program and writes `target/packages/clock-1.0.0.duff`; a
second argument names another file to write. What goes in:

* the program, as `<id>.app`;
* every file in the folder `files/` of the package, if there is one, with
  its folders (three deep at most). `clock/files/readme.txt` ends up as
  `/Apps/Clock/readme.txt`.

Nothing about the package is written down twice: its id, name, version
and the sentence about it are read from the note of the program, which is
why a program without `id` cannot be packed. A program without a window
cannot be either: what is installed goes into the Menu, and the Menu
starts windows.

The file is not compressed. It begins with a signature and the version of
the format; then come a short text that describes the program, the list
of the files with the length and the SHA-256 sum of each, a sum over all
of that, and the files themselves. The crate `duffos-pack` of the system
(`../DuffOS/crates/pack`) is the one place that knows the format: this
tool makes packages with it, the Installer reads them with it, and the
system uses it when it starts, to undo an installation that was cut off.

A package is not signed. The sums show that it arrived as it was made:
a package that was damaged on the way is refused. They do not show who
made it, and whoever can make a package can make its sums. The Installer
says so in every question it asks, and what it installs can do what any
program outside `/System/Apps` can do.

A line of `programs.txt` whose path ends with `.duff` puts the package of
a program on the volume instead of its file:

```
clock         /samples/clock-1.0.0.duff
clock-seconds /samples/clock-1.1.0.duff
```

In DuffOS, opening a package starts the Installer. It reads the whole
package, checks every sum and every name, says what the package holds and
asks; then the program is in `/Apps/<its name>` and in the Menu. A version
that is installed already is replaced after a question, and what the
program kept in the registry stays. Settings, on the page "Apps", lists
what was installed, with its version and what it holds on the volume,
and takes a program off the system again: its folder, its line in the
Menu, and its keys.

### How a package reaches a machine

DuffOS has no network, and it reads one volume: its own. A package gets
to a machine as a file on that volume.

* **With the image.** A line in `programs.txt` (above) puts the package
  into the image that `cargo xtask` builds in `../DuffOS`; a package that
  was built elsewhere is a file like any other, and a file put under
  `../DuffOS/rootfs/` is on the volume of the next image, in the same
  place. This is the way that was tried, and the only one: every
  installation in the scenarios and in VMware began with a package that
  the image carried.
* **Onto the disk, from another system.** The volume is a FAT32
  partition of the kind other systems show as a drive, so a package can
  be copied onto a stick or a disk that DuffOS was written to, while
  DuffOS is not running from it. That has not been tried.

On a live system (the ISO image) the volume is kept in memory: what is
installed there is gone when the machine is switched off.

## Releases

What is released here are single programs. A
[release](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases) is one program in one version, and the file to download
is its package. The release, its tag and the package are called by the id
and the version of the program, as the program says them of itself:
`clock-1.1.0`, `clock-1.1.0.duff`.

There is a release of every program that has a window and is not part of
the system: Clock, in both versions, and Peek. There is none of the six
programs of the system: they come with the system, in every image of it,
and the Installer refuses a package whose program has the id of one of
them. Hello and Faults have no window, and a program without one cannot
be packed.

A package from that page has not been installed on a machine yet. The
installations that were tried began with a package the image carried,
built on the same machine; and of the packages, only Clock's were
installed at all (see "How a package reaches a machine" above).

To release a program: set its version in the `Cargo.toml` of its folder
and in the table of the versions above, commit, push, and then tag the
commit and push the tag.

```
git tag clock-1.1.0
git push origin clock-1.1.0
```

`.github/workflows/release.yml` then fetches the system next to the
tagged commit, in the version the workflow names (`SYSTEM`, a tag of the
repository of the system: the programs are built against its SDK), runs
the tests and the lints of the tool, and runs

```
cargo xtask release clock-1.1.0
```

which builds the programs, makes the package of the one that says this id
and this version of itself, and stops if none does. The package is
published with its SHA-256 checksum, and with a few words that the tool
writes from the note of the program.

The same workflow can be started by hand with the name of a release (on
GitHub: Actions, "Release of a program", "Run workflow"). It then builds
the package and keeps it with the run, and publishes nothing: a way to
see what a tag would publish.

## How a program is linked

`.cargo/config.toml` holds the options. The code is position-independent,
and the linker is told to fix its place all the same (`--no-pie`,
`--image-base=0x400000400000`): every program is loaded at the same
address, in its own address space, and nothing is left to be relocated
when it starts. The file is a plain ELF executable with four parts to load
(constants, code, tables of addresses that are read-only once loaded,
data); the system refuses a file whose parts overlap, lie outside the
memory of a program, or are writable and executable at once.
