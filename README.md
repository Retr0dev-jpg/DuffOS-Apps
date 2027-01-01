# DuffOS Apps

The programs of [DuffOS](https://github.com/Retr0dev-jpg/DuffOS), an operating system written in Rust. Each is a Rust
crate that is built into one file, a `.app`, which the system runs outside the kernel in an address space of its own.

**To write a program of your own, read
[the SDK](https://github.com/Retr0dev-jpg/DuffOS/blob/main/docs/sdk/README.md).** How the programs are used is in the
[documentation of DuffOS](https://github.com/Retr0dev-jpg/DuffOS/blob/main/docs/README.md).

## Fetching

This repository needs the one of the system beside it, because the SDK is there. Fetch both into one folder; this one
gets a name with a blank:

```
git clone https://github.com/Retr0dev-jpg/DuffOS.git
git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
```

The two belong together commit by commit. A version of the system names the commit of the programs it is made with in
its `scripts/apps-commit.txt`. The tags here are releases of single programs.

## Building

Once:

```
rustup target add x86_64-unknown-none x86_64-unknown-linux-musl
```

Then, in this folder:

| Command | What it does |
|---|---|
| `cargo xtask build` | Builds every program in `programs.txt` for DuffOS, and the packages among them |
| `cargo xtask new <name>` | Starts a new program from a template |
| `cargo xtask pack <package>` | Builds one program and makes its package, in `target/packages/` |
| `cargo xtask help` | Shows all commands |
| `cargo test` | Runs the tests of what runs on your machine |

To try the programs, run `cargo xtask run` in `../DuffOS`. It builds an image of the system with all of them and starts
it in QEMU.

## The programs

Those in `/System/Apps` are part of the system. Those in `/samples` are examples, which every image carries.

| Program | Version | Folder | On the volume | What it is |
|---|---|---|---|---|
| Notepad | 0.7.0 | `notepad/` | `/System/Apps/notepad.app` | Edits text |
| File Explorer | 0.7.0 | `explorer/` | `/System/Apps/explorer.app` | Files, folders and disks |
| Command Prompt | 0.7.0 | `prompt/` | `/System/Apps/prompt.app` | Commands and scripts |
| Calculator | 0.7.0 | `calc/` | `/System/Apps/calc.app` | Calculates, also with functions and in four bases |
| Settings | 0.7.0 | `settings/` | `/System/Apps/settings.app` | The settings of the system |
| Task Manager | 0.7.0 | `taskmgr/` | `/System/Apps/taskmgr.app` | What runs, and what it uses |
| Registry Editor | 0.7.0 | `regedit/` | `/System/Apps/regedit.app` | Shows and changes the registry |
| Installer | 0.7.0 | `installer/` | `/System/Apps/installer.app` | Installs a program from its package |
| Programs and Updates | 0.7.0 | `update/` | `/System/Apps/update.app` | New versions of DuffOS, and programs from the network |
| Desktop | 0.7.0 | `desktop/` | `/System/Apps/desktop.app` | The icons on the background |
| Message | 0.7.0 | `message/` | `/System/Apps/message.app` | Questions of other programs, and the panel that chooses a file |
| Archive | 0.7.0 | `archive/` | `/System/Apps/archive.app` | ZIP, tar and gzip |
| Pictures | 0.7.0 | `pictures/` | `/System/Apps/pictures.app` | BMP, PNG, JPEG and GIF |
| PDF Viewer | 0.7.0 | `pdf-viewer/` | `/System/Apps/pdf.app` | PDF documents |
| Player | 0.7.0 | `player/` | `/System/Apps/player.app` | WAV, FLAC, MP3 and Ogg Vorbis |
| Camera | 0.7.0 | `camera/` | `/System/Apps/camera.app` | Shows what a USB camera sees, and takes pictures |
| Print | 0.7.0 | `print/` | `/System/Apps/print.app` | Brings a page to the printer |
| Disks | 0.7.0 | `disks/` | `/System/Apps/disks.app` | Partitions, formatting, images of disks |
| Backup | 0.7.0 | `backup/` | `/System/Apps/backup.app` | Copies of the files of a user on another disk |
| Install DuffOS | 0.7.0 | `setup/` | `/System/Apps/setup.app` | Puts the system on a disk, or repairs one |
| Recovery | 0.7.0 | `recovery/` | `/System/Apps/recovery.app` | Repairs the system in a start for recovery |
| Welcome | 0.7.0 | `welcome/` | `/System/Apps/welcome.app` | The questions of the first start |
| curl | 0.7.0 | `curl/` | `/System/Apps/curl.app` | Fetches from the web, at the prompt |
| Encrypted connections | 0.7.0 | `tls/` | `/System/Libraries/tls.dlib` | The library that programs open for `https://` |
| Clock | 2.2.0 | `clock/` | `/samples/clock-2.2.0.duff` | Time, alarms, a timer, a stopwatch, as a package |
| Clock | 2.3.0 | `clock-seconds/` | `/samples/clock-2.3.0.duff` | The same source with seconds, to try an update |
| Peek | 0.7.0 | `peek/` | `/samples/peek.app` | Shows any file as text or numbers |
| Hello | 0.7.0 | `hello/` | `/samples/hello.app` | The first program to read |
| Threads | 0.7.0 | `threads/` | `/samples/threads.app` | What threads can do |
| Knock | 0.7.0 | `knock/` | `/samples/knock.app` | The network, in lines |
| Curves | 0.7.0 | `curves/` | `/samples/curves.app` | Floating-point numbers that move |
| Beep | 0.7.0 | `beep/` | `/samples/beep.app` | Plays tones |
| Copies | 0.7.0 | `copies/` | `/samples/copies.app` | Starts itself while memory is full, for a test |
| Faults | 0.7.0 | `faults/` | `/samples/faults.app` | Does what a program may not, for the tests |

Clock and Peek name their version in their own `Cargo.toml`; all others take the one in the `Cargo.toml` of this folder.
`cargo test` holds this table against `programs.txt` and the `Cargo.toml` files.

## Packages

A package is a file whose name ends with `.duff`; a double click on it starts the Installer. Packages of Clock and
Peek are on the page of the [releases](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases). `curl -o` fetches one in
DuffOS. Without a network, bring it on a USB stick, or as
[packages](https://github.com/Retr0dev-jpg/DuffOS/blob/main/docs/sdk/packages.md) says. No package from that page was
installed on a machine yet.

## Licence

The programs of the system are under [GPL-3.0-only](LICENSE). The samples, the C library and `tls` are under
[MIT](LICENSE-MIT). [LICENSING.md](LICENSING.md) says which is which, and that you choose the licence of your own
programs.
