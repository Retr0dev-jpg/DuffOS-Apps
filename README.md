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
| `notepad/`, `explorer/`, `prompt/`, `settings/`, `taskmgr/` | The five programs of the desktop. They go to `/System/Apps` on the volume, and the Menu always lists them. The Command Prompt runs files with commands too: `prompt.app <file>` in a window that stays until Enter, `prompt.app -c <commands>` in one that ends with them. Its language and its commands are in `crates/shell` of the system. In a test build of the system it has the command `crash`, whose words are at the top of `prompt/src/crash.rs` and of the files beside it. The File Explorer shows the disks of the computer as well, and what can be done with one is in `explorer/src/disks.rs`. Settings has twenty-one pages ([A new page in Settings](#a-new-page-in-settings)). |
| `calc/` | The sixth, the Calculator, which the Menu lists too: with the keys of a pocket calculator, with functions, and with whole numbers in four bases. What it works out and what its keys do is in `crates/calc` of the system. |
| `installer/` | The seventh program of the system: installs a program from its package, into the Menu and, unless the user clears the box that offers it, with a shortcut on the desktop. It says who has signed the package, as far as this computer knows, and what the program asks to be allowed. The File Explorer starts it for a file whose name ends with `.duff`. |
| `desktop/` | The eighth: the icons on the background of the screen, which are the files and folders of `/Home/Desktop`. The system starts it with the desktop, behind every window, and starts it again when it ends. It also starts what is due without anybody's asking: a backup, and the look for new versions. The Menu does not list it. |
| `message/` | The ninth: a question of another program, or something the user has to know, in a window of its own. A program starts it with the text and the buttons, and reads the answer from the code it ends with. It is also the panel in which the user chooses a file for a program that is not of the system: such a program cannot see what is in it. |
| `regedit/` | The tenth, which the Menu lists too: the Registry Editor. The registry as folders and values, with the defaults of the system shown where nothing is stored; a value is changed, made or deleted there. |
| `archive/` | The eleventh: shows what is in a ZIP, tar or gzip archive, unpacks all or some of it, makes one and adds to one. The File Explorer starts it for its *Extract here* and *Compress to ZIP*, and works on meanwhile. At the Command Prompt it writes lines and has no window; there it is `zip` and `unzip`. What is opened out of an archive is a copy, which goes with the window; one that somebody has changed is asked about (`archive/src/opened.rs`). What is done with an archive is in `crates/archive` of the system. |
| `pictures/` | The twelfth: shows BMP, PNG, JPEG and GIF files, those that move too, and goes on to the next one of the folder. The File Explorer starts it for them. What reads a picture is in `crates/picture`, what makes it larger and smaller in `crates/gfx` of the system. |
| `curl/` | The thirteenth, which has no window: fetches what an address on the web names, encrypted or not, to the screen or into a file. The command `curl` of the Command Prompt starts it. What it does is in `crates/fetch` of the system; this folder is only its beginning and its end. |
| `pdf-viewer/` | The fourteenth, the PDF Viewer: shows PDF documents, with their outline and their links, finds words, copies text, prints. The File Explorer starts it for a file whose name ends with `.pdf`. The pages are drawn in a thread that can end without the program (`src/desk.rs`; see [Threads](#threads)), since a document can be damaged or made to do harm. What others have written in it is in the file of the system with the licences, which the program shows (see [Packages](#packages)). |
| `player/` | The fifteenth: plays WAV, FLAC, MP3 and Ogg Vorbis, the files of a folder one after the other and without a gap, with title, artist, cover, seeking, repeating and a volume of its own. The keys for music that many keyboards have work whatever window is in front. The File Explorer starts it for them. The way from the files to the sound is in `crates/player` of the system, with its tests; the folder has the window, and the thread that reads the covers. |
| `print/` | The sixteenth: brings what a program has printed to a printer on the network or on a USB cable, in a window that says how far it is and what the printer lacks. The panel to print starts it (`sdk::print`), the user does not. How a printer is talked to is in `crates/print` of the system; this folder has the USB cable (`src/usb.rs`). With `--plugged` it asks those that are plugged in who they are, and prints nothing. |
| `setup/` | The seventeenth, Install DuffOS, which the Menu lists too: puts the system that runs on a disk, for itself or beside the systems that are there, or repairs one. The files and settings of the one who installs can go along, or everybody's with the accounts, and it leaves a note for Welcome of what is still to be asked. The new volume can be encrypted: the program shows the recovery key and asks it back, and the password only the system hears. What it does to a disk, and in which order, is in `crates/setup` of the system. |
| `update/` | The eighteenth, Programs and Updates, which the Menu lists too: says which versions of DuffOS there are, takes a new one from the network or from the file it comes in, checks who has made it, says whether Secure Boot may refuse it, writes it beside the one that runs, has the next start try it, and goes back to the one before. It installs programs from the network with what they need, and brings them up to date. At the Command Prompt, with a file, it writes lines and has no window; with `--check`, as the desktop starts it once a day if the user wants that, it only tells of what is new. What such a file is, is in `crates/pack` of the system, what a list of what there is on the network, in `crates/catalogue`. |
| `disks/` | The nineteenth, Disks, which the Menu lists too: shows the disks of the computer and how they are divided, formats, makes and deletes partitions, makes a new partition table and repairs one, writes an image to a disk and makes an image of one, and looks for damage on a volume. What can be done with a disk, and what is lost by it, is in `crates/disks` of the system. |
| `recovery/` | The twentieth, Recovery: goes back to the version before, has the disk checked, puts the settings back, takes a program off, repairs the start. It opens in place of the icons in a start for recovery; the Menu does not list it. What the repair of the start writes, and in which order, is in `crates/setup/src/mend.rs` of the system. |
| `camera/` | The twenty-first, Camera, which the Menu lists too: shows what a camera on the USB sees and takes pictures, which go to the folder Pictures. How a camera is spoken to, and how its pictures are put together, is in `crates/uvc` of the system. |
| `welcome/` | The twenty-second, the guide of the first start, which no menu lists: on a computer that DuffOS has just been installed on, the system opens it before the icons of the desktop show. It asks for the language, the keyboard, the place, who uses the computer, its name and the look, one page each (`src/pages/`). |
| `backup/` | The twenty-third, Backup, which the Menu lists too: keeps copies of the files of a user on another disk, shows each backup like a folder and puts back what is wanted of it. The Desktop has it make one when one is due. For a disk that is locked the system asks for the password, if somebody is there who wants something of it. What a backup is made of, and how it stays whole, is in `crates/backup` of the system. |
| `choices/` | A library, not a program: what Settings and Welcome have in common. The languages, places and looks there are to choose from, the list they stand in, and how a choice is kept. |
| `tls/` | A library of the system, not a program: encrypted connections, for all programs that fetch something. What it does is in `crates/tls` of the system; this folder is only its beginning. |
| `files/` | A library, not a program: what the File Explorer and the Desktop have in common. The kinds of files and their pictures, what opening a file means, copying, moving and deleting (to the Recycle Bin or for good), also between disks and with one that is gone, a shortcut to a thing put on the desktop, the questions that are asked about it, asking which program a file is opened with (Pictures does that too), and having Archive unpack or make an archive. |
| `drives/`, `check/` | Two libraries, not programs. In the first is what Disks and Install DuffOS have in common: the disks there are, how one is drawn, and the thread that writes to one. In the second is what Disks and the File Explorer have in common: the look for damage on a volume, its questions, and what it says of the findings. |
| `pdf/` | A library, all of the PDF Viewer that needs no window: draws the pages of PDF documents, and reads their text, their outline and their links. Two folders in it are crates of others that were taken over, because they need a standard library as they are (`pdf/TAKEN-OVER.md` says which, from where and what was changed). |
| `hello/` | The first program: says where it runs, prints the files named after it, ends with a code. With `--look` it says how the user wants things to look. Its note asks for no window; with `--windows` it opens three while it runs, a main window, another one and a tool, and says what is done to each ([Several windows](#several-windows)). |
| `copies/` | Starts copies of itself while the memory of the computer is full, with no page left for them, then one, then two, until a copy runs: so memory runs out at every page that a start needs. It does nothing else, and is as small as a program can be. |
| `threads/` | A program that does several things at the same time ([Threads](#threads)). Without a word it goes through what threads can do and says of each whether it came out right; `threads.app load <seconds>` does all of it at once; `eight` ends in a moment, every other time while its eight threads are still at work, `busy` has eight that never end, `alone` has threads that end without the program, and `full-stack`, `fault` and `panic` show what becomes of the program when one of them does what it may not. It has no window. |
| `peek/` | A small program with a window: shows any file as text or as numbers. It draws its own picture and says that it opens every kind of file. Ctrl+O lets the user choose one, and a file can be dropped on its window or pasted there; the arrow keys go to the next file of the folder, which is what it asks a permission for ([Files that the user chooses](#files-that-the-user-chooses)). |
| `knock/` | A small program for the network: sends a line to a port of a machine and shows the answer, over TCP or UDP, or listens on a port and answers who connects. It shows the network of the SDK, and the scenarios of the system use it to hold a connection open while the program is ended. It also fetches a page or a file from the web (`knock.app page <address> [<file>]`) and opens two encrypted connections at once (`knock.app two <machine> <machine>`), which is how a program does it with the SDK, and shows random numbers of the system and the time in universal time. It has no window. |
| `curves/` | Three curves that move: a sine, a cosine, and a wave made of eight sines; `curves.app -1.75` says how fast, and which way. It shows how a program calculates with floating-point numbers (see "Floating-point numbers" below), and with every picture it does one calculation again whose result has to stay the same: another program uses the same registers, and the system keeps them apart. |
| `beep/` | Plays tones ([Sound](#sound)): one as high, as long and as loud as its arguments say, or one until Ctrl+C. The other words show what the system does with a program that does it badly, which is late, stops, ends too soon, does what it may not or wants too many sounds at once; `beep.app list` says what plays and who. The words are at the top of `beep/src/main.rs`. It has no window. |
| `clock/` | A program that is distributed as a package: Clock 2.0.0, which brings a text file along (`clock/files/`). Four pages: the time, alarms, a timer, and a stopwatch with laps. An alarm, and a timer that is over, are told by a notification too; the name of a page as its argument (`clock.app Timer`) opens that one. |
| `clock-seconds/` | Clock 2.1.0: the source of `clock`, built so that the page Clock can show the seconds too. It is there so that a newer version can be installed over an older one. |
| `faults/` | Does on purpose what a program may not do (reads kernel memory, divides by zero, asks the processor where the kernel has its tables, never ends ...), to show that the system ends it and nothing else. Some modes show what a program may do: `vector` keeps numbers in the vector registers while another program does the same, and `registers` in all others while it calls the system, `replace` puts files in the place of others, `notify` tells the user something, and more of it than it may, `level` asks to go before other programs, and `loop-low` works without an end and says first that nobody waits for it. Others try what threads, further windows and disks do not give: one thread takes memory away that another one is just handing to the system, a program ends in the middle of it, windows of somebody else are drawn into, numbers at the edges of what there can be go into every call there is, sounds are asked for that cannot be (`sound`). Two are for what is to stay in front of every program: `windows-flicker` opens a window and closes it again all the time, and `windows-behind` wants a menu and the front although it has lost the keyboard. `read-kernel <address>` reads at a place that the test names. `places` looks whether it is somewhere else each time it is started. `hold` takes all the memory it gets and goes on using it, until the system ends it because others need it (`hold <n>` keeps so many KiB and does nothing with them), and `memory-kept` takes it to the last page and only keeps it. `usb` asks for USB devices, which a program that is not of the system gets only with a permission, and `volumes` looks for a way to the files of the system over another volume. `shared` runs together with copies of itself that come to their ends in every way, and `libraries` opens the library `tls` in every way there is; `libraries-full` does that with hardly any memory left. `permissions` does something with each permission that the program asks for and more, and counts what was open; `hand-on` and `take` hand files to other programs over the clipboard, and read those that nobody has pasted yet; `choosers` and `choose-busy` have the user choose a file. That makes 58 modes, which `faults.app` alone lists. Beside them there are some that take words of their own: `reach <file>` tries seventeen ways to a file that is not its to use, and says which were open, `given <file>` says what it may do with a file and with what lies beside it, `with <program> <words>` has another program do it, `reads-again <file>` reads until its permission is taken away, and `pattern <MiB> <n>` fills more memory than the computer may have and looks whether all of it stays as it was. It also writes damaged copies of itself, a library that is too old (`library older <file>`), and packages that are wrong, for the system and the Installer to refuse. The scenarios of the system run every mode of it but `sse`, for which QEMU does not do what a processor does. |
| `libc/` | The C library, for programs that others have written in C ([Programs in C](#programs-in-c)). It is written in Rust, on the SDK; in C are only its headers, `libc/include`, and `libc/tests/every`, a program that calls every function, for the tests. |
| `ports/` | What DuffOS has to know about a program in C to make a package of it: a folder with a `port.txt` for each. `ports/lua` is the language Lua. The sources are never in here. |
| `languages/` | The texts of the programs in other languages: a folder for each language, a file for each program ([Texts in other languages](#texts-in-other-languages)). |
| `xtask/` | The tool of this folder (`cargo xtask ...`). |
| `programs.txt` | The list of the programs, and where each goes on the volume of DuffOS. |
| `.cargo/config.toml` | How a program is compiled and linked. |

## The programs and their versions

| Program | Version | Folder | Where it is |
|---|---|---|---|
| Notepad | 0.7.0 | `notepad/` | Part of the system: `/System/Apps/notepad.app` |
| File Explorer | 0.7.0 | `explorer/` | Part of the system: `/System/Apps/explorer.app` |
| Command Prompt | 0.7.0 | `prompt/` | Part of the system: `/System/Apps/prompt.app` |
| Calculator | 0.7.0 | `calc/` | Part of the system: `/System/Apps/calc.app` |
| Settings | 0.7.0 | `settings/` | Part of the system: `/System/Apps/settings.app` |
| Task Manager | 0.7.0 | `taskmgr/` | Part of the system: `/System/Apps/taskmgr.app` |
| Installer | 0.7.0 | `installer/` | Part of the system: `/System/Apps/installer.app` |
| Desktop | 0.7.0 | `desktop/` | Part of the system: `/System/Apps/desktop.app` |
| Message | 0.7.0 | `message/` | Part of the system: `/System/Apps/message.app` |
| Archive | 0.7.0 | `archive/` | Part of the system: `/System/Apps/archive.app`. The File Explorer starts it for ZIP, tar and gzip archives |
| Pictures | 0.7.0 | `pictures/` | Part of the system: `/System/Apps/pictures.app`. The File Explorer starts it for BMP, PNG, JPEG and GIF files |
| PDF Viewer | 0.7.0 | `pdf-viewer/` | Part of the system: `/System/Apps/pdf.app`. The File Explorer starts it for PDF files |
| Player | 0.7.0 | `player/` | Part of the system: `/System/Apps/player.app`. The File Explorer starts it for WAV, FLAC, MP3 and Ogg Vorbis files |
| Camera | 0.7.0 | `camera/` | Part of the system: `/System/Apps/camera.app` |
| Disks | 0.7.0 | `disks/` | Part of the system: `/System/Apps/disks.app` |
| Backup | 0.7.0 | `backup/` | Part of the system: `/System/Apps/backup.app`. The Desktop starts it for a backup that is due |
| Install DuffOS | 0.7.0 | `setup/` | Part of the system: `/System/Apps/setup.app` |
| Print | 0.7.0 | `print/` | Part of the system: `/System/Apps/print.app`. The panel to print starts it |
| Programs and Updates | 0.7.0 | `update/` | Part of the system: `/System/Apps/update.app`. Installs programs from the network and brings them up to date, takes a new version of DuffOS from there or from a file, and goes back to the one before. Started at the Command Prompt with such a file it has no window |
| Recovery | 0.7.0 | `recovery/` | Part of the system: `/System/Apps/recovery.app`. Opens in place of the icons in a start for recovery; not in the Menu |
| Welcome | 0.7.0 | `welcome/` | Part of the system: `/System/Apps/welcome.app`. The system starts it on a computer that DuffOS was installed on, until its questions are answered; not in the Menu |
| curl | 0.7.0 | `curl/` | Part of the system: `/System/Apps/curl.app`. The command `curl` of the Command Prompt starts it; it has no window. |
| Registry Editor | 0.7.0 | `regedit/` | Part of the system: `/System/Apps/regedit.app` |
| Clock | 2.2.0 | `clock/` | A package; the image of the system carries it in `/samples` as `clock-2.2.0.duff`. The last one that was released is [`clock-2.0.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-2.0.0). The clock before alarms, timer and stopwatch is [`clock-1.0.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-1.0.0) |
| Clock | 2.3.0 | `clock-seconds/` | A package; the image of the system carries it in `/samples` as `clock-2.3.0.duff`. The last one that was released is [`clock-2.1.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-2.1.0), and the one before [`clock-1.1.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-1.1.0) |
| Peek | 0.7.0 | `peek/` | In the image of the system as `/samples/peek.app`. The last package that was released is [`peek-0.6.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/peek-0.6.0) |
| Hello | 0.7.0 | `hello/` | In the image of the system as `/samples/hello.app`. It has no window, so there is no package of it |
| Faults | 0.7.0 | `faults/` | In the image of the system as `/samples/faults.app`. It has no window, so there is no package of it |
| Copies | 0.7.0 | `copies/` | In the image of the system as `/samples/copies.app`. It has no window, so there is no package of it |
| Threads | 0.7.0 | `threads/` | In the image of the system as `/samples/threads.app`. It has no window, so there is no package of it |
| Knock | 0.7.0 | `knock/` | In the image of the system as `/samples/knock.app`. It has no window, so there is no package of it |
| Curves | 0.7.0 | `curves/` | In the image of the system as `/samples/curves.app` |
| Beep | 0.7.0 | `beep/` | In the image of the system as `/samples/beep.app`. It has no window, so there is no package of it |
| Encrypted connections | 0.7.0 | `tls/` | Part of the system: `/System/Libraries/tls.dlib`, the library that programs open for `https://` |

The twenty-three programs of the system, the library `tls`, Peek, Hello, Faults,
Copies, Threads, Knock, Curves and Beep carry the version of the system they belong to,
which is the version of this workspace (`[workspace.package]` in `Cargo.toml`).
Clock has a version of its own, in the `Cargo.toml` of its folder. `cargo test`
holds this table against those files and against `programs.txt`: a version that
is raised and a program that is added each want their row here.

## Building

Once, the Rust target for code without an operating system underneath, and the
one for programs that calculate with floating-point numbers:

```
rustup target add x86_64-unknown-none x86_64-unknown-linux-musl
```

Then, in this folder:

```
cargo xtask build
```

builds every program listed in `programs.txt` and says where the files are
(`target/x86_64-unknown-none/release/<package>`, or in the folder of the other
target), and makes the packages of the programs that go on the volume as one
(`target/packages/`). A plain `cargo build` does not build the programs: they
are built for DuffOS, not for this machine. `cargo test` runs the tests of what
does run here.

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
  Installer read the note without starting the program. The macro adds the
  version of the system calls the program was built against. A program goes
  on running when the system gets newer, as the file it is (the promise of
  DuffOS 0.7, in `crates/abi/src/lib.rs` of its repository); one that was
  built for a newer system than the one at hand is refused, by the system
  and by the Installer, and the words say so.

  | Line | What it says |
  |---|---|
  | `main` | The function the program begins with. It returns nothing, or the code the program ends with. |
  | `id` | The name the system knows the program by: small letters, digits and `-`. Its keys in the registry are under `apps/<id>/`. |
  | `name` | What people read: in the Menu, on the title bar, in the Task Manager. |
  | `version` | Usually `env!("CARGO_PKG_VERSION")`, the version in `Cargo.toml`. |
  | `window: "640x400"` | The program has a window, of this size at first. Without this line it writes to whoever started it and has no window, unless it opens one while it runs ([Several windows](#several-windows)). |
  | `window_min: "320x200"` | The window cannot be made smaller than this. |
  | `window_when_read: "no"` | No window when the program is started by one that reads its output, as the Command Prompt does. `Window::open()` is `None` then. `archive` is the example: a window from the File Explorer, lines at the prompt. |
  | `window_unless: "-c"` | No window when the first argument is this word and the program is started with something to read, or by one that reads what it writes. `Window::open()` is `None` then. `prompt` is the example: `prompt.app -c "..."` is what `sh -c` is elsewhere. |
  | `prompt: "yes"` | A program without a window that belongs into the Command Prompt. It can be packed and installed, and is started at the prompt by its `id`; chosen in the Menu, on the desktop or in the File Explorer it opens a prompt in which it runs. |
  | `icon` | The picture of the program, in the Menu, on its button of the taskbar, in the File Explorer and on a shortcut to it on the desktop: the name of one of the system's pictures (`"gear"`, `"notepad"`, `"package"` ...), or a drawing on a grid of 64 by 64, as in `clock`, `peek` and `pictures`: layers of one colour (`#RRGGBB`, or `tint` for the colour of text) made of `disc x y r`, `ring x y r w`, `line x1 y1 x2 y2 w`, `block x y w h r` and `outline`. Never an emoji: see the rule below the table. |
  | `single: "yes"` | There is one window of the program at a time: starting it again brings that window to the front. |
  | `opens: "txt, md"` | The endings of the files the program opens; `"*"` for every file. The File Explorer offers the program under "Open with" for them, and hands it the path of the file as its first argument. |
  | `needs: "clock >= 2.1.0, system >= 0.7.0"` | What has to be there before the program can be installed: other programs by their id, each with the first version that will do or without one, and `system` for DuffOS itself; 32 at most. See [What a program needs](#what-a-program-needs). |
  | `asks: "network, files-read"` | What the program may do beyond its window, its settings and its own folders. The user is asked once whether he allows it, and a call that needs a word he has not allowed, or that is not named here, answers `Error::NotAllowed`. The words: `files`, `files-read`, `documents`, `pictures`, `network`, `network-listen`, `programs`, `printer`, `camera`, `usb`, `microphone`. Without the line the program asks for nothing. See [What a program may do](#what-a-program-may-do). |
  | `reaches: "api.example.com, *.example.com:443"` | Which servers the program uses, 16 at most. The user allows them when he installs it; about any other one he is asked. See [Which servers a program uses](#which-servers-a-program-uses). |
  | `share: "no"` | The program shares nothing with a copy of itself. Without this line its code and its constants are in memory once, however often it runs, and every run is at a place of its own all the same. For a program that is told secrets, such as a password: a copy that somebody else has started could find out otherwise, by measuring how fast its own code is there, which part of it was used last. |
  | `about` | A sentence about the program. It goes into the package, and the Installer shows it, translated if the program has it in the language of the user. |

  **No emoji as icons** (a rule of the project). The picture of a program
  and every picture inside its window (on a button, in a list, beside an
  item of a menu) is one of the system's pictures (`gui::icons`, by name)
  or a drawing of the program's own, made of the shapes above. No emoji,
  and no other character, stands in for an icon; the font of the system
  has none of them. A picture the system lacks is drawn: as the program's
  own, or, for a program of the system, as a new picture in
  `crates/gfx/src/icons.rs` of the DuffOS repository.

* What the SDK offers: `env` (arguments, the path of the program, its current
  folder), `io` and the macros `print!` and `println!` (the output goes to
  whoever started the program: the window of the prompt, or the file after
  `>`), `fs` (whole files and parts of them, folders, the volume; `replace`
  puts a file in the place of another one in one step, so that a power cut
  leaves the old one or the new one whole; `sync` waits until everything is on
  the disk), `time`, `random` (see "Random numbers and universal time" below),
  `appearance` (how the user wants things to look) and `lang` (the texts in the
  language of the user; see "Themes" and "Texts in other languages" below),
  `notify` (telling the user something when the window is not in front; see
  "Notifications" below), `sound` (playing; see "Sound" below), `power` (the
  battery, the plug, the temperature and the brightness; see "The battery and
  the brightness" below), `mem`, `system` (the computer: its version, its
  processors, how its memory is used, `system::memory()`, how many touchpads
  there are), `cpu` (what the processor can do that not every one can),
  `process` (ending, starting another program, reading what it writes, waiting
  for it, and `set_level`, by which a program says that nobody waits for its
  work), `thread` and `sync` (several things at the same time; see "Threads"
  below), `registry` (the program's own keys, `apps/<id>/...`, and reading the
  settings of the system), `programs` (what a file says about its program, the
  programs the system knows, the kind of a file), `packages` (reading,
  installing and removing packages, who has signed one, and which programs need
  another: only a program of the system may write where they go; checking a
  signature takes the feature `signatures`), `library` (opening a library of the
  system; `web` does it by itself), `net` (the network; see "The network"
  below). With the feature `float` also `float::math`, and with the feature
  `web` also `web`, which fetches from the web (see "From the web" below). With
  the feature `catalogue` also `catalogue`, which fetches the list of what there
  is on the network, checks who has signed it and says what is newer than what
  is installed; `update/src/programs.rs` is the example.
* With the feature `gui` of the SDK: `gui::window` (the windows, their events,
  drawing into them, menus; see "Several windows" below), `gui::canvas`,
  `painter`, `font`, `theme` and `icons` (the drawing code the desktop itself
  draws with), `gui::resize` and `gui::view` (a picture made larger and
  smaller, and how it lies in a part of a window), `gui::widgets` (buttons,
  text fields, scroll bars, dialogs, which can carry a box to tick under their
  text, ask for a password (`Dialog::masked`) or stay with a bar for as long as
  something goes on (`Dialog::run_while`), the file picker, which reaches every
  disk and opens one that is closed, the chooser of "Open with", the panel to
  print, and `Slider`, a knob on a line for how loud, how bright or how far
  something is), `print` (see "Printing" below), `gui::text` (text that is
  being edited), `gui::keyboard` (the layouts the keyboard can have),
  `clipboard`, `drag` (things carried from one window to another with the
  mouse; see "Dragging" below), `files` (copying, moving and deleting with a
  report of what was done), `volumes` (sticks and other disks; see "Other
  volumes" below), and some that are for the programs of the system only:
  `boot` (how this system was started, in safe mode for instance, whether
  Secure Boot is on and who has signed the kernel, which version one could go
  back to, what the next start can be asked for and `set_next_start`, which
  asks for it once, and what the computer starts, as its firmware has it),
  `disk` (the disks as such: a program can read any sector, and write to the
  part it has claimed; Install DuffOS works with it), `usb` (devices on the USB
  that no driver of the system wants: a program takes an interface for itself
  and moves bytes over it, or takes the packets of a stream as they come
  (`Interface::stream`), each with its length and whether something was lost before
  it; the list is for every program, and one that is not of
  the system takes a device with the word `printer`, `camera` or `usb`;
  `prompt/src/usb.rs`, `print/src/usb.rs` and `camera/src/eye.rs` are the examples), `users` (who uses
  the computer, making and changing them, locking the screen, signing out; whoever is needed
  for it is asked by the system, and no password comes by the program),
  `bluetooth` (how the adapter stands, the devices that are paired and those
  that are near, looking for some, pairing, connecting and forgetting one;
  `settings/src/pages/bluetooth.rs` is the example, and it needs no `gui`),
  `rights` (having an administrator asked; see below), `update` (reading,
  checking and writing a new version of the system, `prepare`, which says
  whether the next start can try one that lies in `/System/Versions` and what
  it would cost, `enter`, which has it do so, `versions` and `go_back`, which
  name the ones that are there and return to the one before; `update/` is the
  example), with the feature `permissions`, `permissions` (what each
  program asks for and what was said to that; Settings and the Installer work
  with it), and, with the feature `disk-lock`, `disklock` (whether the disk of
  the system is encrypted, having its password or its recovery key changed, and
  the lock of a new encrypted volume; a recovery key as it is written down and
  typed back. The passwords are asked for by the system; Settings and Install
  DuffOS work with it).
* The keys a program is told of are those of the layout the user has chosen:
  `Key::Character` is the letter that came out, whatever key it is on, and
  Ctrl+Z is the key that says Z. The right Alt key, where it brings the third
  sign of a key, is no Alt for a program.
* A path that does not begin with `/` is read from the current folder of
  the program, which is the folder the prompt was in when it started it.
* A program begins with one thread and can start more, which run on as many
  processors as the computer has. Each may use the floating-point and vector
  registers, and finds in them what it left there, whatever other threads and
  programs do and whichever processor it goes on with; the scenarios of the
  system show that. The compiler does without them unless the program asks for
  them; see "Floating-point numbers" below.
* What a program writes to a file is on the disk some seconds later by
  itself. One that tells the user that something is safe calls `fs::sync`
  first, as Notepad does before it says "Saved".
* A program that panics, in whichever thread, prints where and why and ends
  with code 101, but for a thread that was begun to end alone (see "Threads"
  below). A program that does what it may not (touches memory that is not its
  own, runs an instruction that is the kernel's) is ended by the system, which
  writes the reason to the log and hands it to whoever started the program. If
  the program had a window, the desktop says so in a notification.
* **A program can be ended without having done anything wrong**, when the memory
  of the whole computer runs out. It is not asked, and what is not saved is
  lost. One of others goes before one of the system; among those one without
  unsaved work (`set_unsaved`) before one that has some, one that is behind
  before the one the user works in, and then the one that has the most memory.
  Before it comes to that, programs that want more memory get none, and what
  programs have not used for a while is moved to the disk, encrypted, if the
  computer has a partition for it (`system::memory()` says how much room there
  is and how much is taken). A program need not know of that; its memory comes
  back when it touches it, only later than usual.
* A program that is not of the system may do little without being allowed to:
  see [What a program may do](#what-a-program-may-do).
* **A computer can have users**, and a program need not know. `/Home` is the
  home of whoever is signed in, in every path that a program names or is told,
  and `/System/Recycle` the bin of that one; the keys under `apps/<its id>/`
  are that user's too. So nothing of one user is found under these names by a
  program that another one has started, and what belongs to all users of a
  program has no place yet. Where the files really are (`/Users/anna`) is not
  worth writing down anywhere: it changes when the first user comes and when
  the last one goes. When a user signs out every program is asked to end as at
  a shutdown.
* **Files have an owner and rights** on a volume with DuffFS, which is what the
  system runs from unless it was installed with FAT32. A file that a program
  makes belongs to whoever is signed in, and in most programs that is all there
  is to it. `fs::access` says whose a file is and who else may read or change
  it, and `fs::set_access` changes that, for its owner or an administrator;
  both answer `Error::Unsupported` where nothing of the kind is kept, on FAT32
  and on every volume but the one of the system. `files/src/owners.rs`, with
  the boxes in *Properties*, is the example.
* **A program of the system that changes something for everybody**, or a file
  outside the home and `/tmp`, gets `Error::NotAllowed` on a computer with
  users. `rights::with_administrator(&said!("Change the size of the screen"),
  || ...)` does it, and if an administrator is what is missing has the system
  ask for one, with that reason, and does it again. The password goes to the
  system and to no program, a yes holds until the program ends, and what comes
  back after a no is `Error::Cancelled`, about which nothing is to be said. On
  a computer without users nobody is asked. A program from elsewhere cannot ask
  at all, and one that opens files of others for the user, as Notepad does,
  should not. A setting that is a matter of taste belongs to the user:
  `registry::settings_key(system::THEME)` says where it is to be written, and
  `system::read` looks in both places.

### What a program may do

The programs in `/System/Apps` may do what the user may do. Every other
program, whether it was installed or is started from its file, has this without
asking:

* its window, sound that it plays, the time, notices, and having the system
  print or show something;
* the clipboard, while the keyboard is with one of its windows;
* its keys in the registry, `apps/<its id>/`, and a folder for its data,
  `/Home/AppData/<its id>`, which is made when it first writes something there.
  Of the registry it can read `system/...` and `types/...` besides; the keys of
  another program it does not even see;
* its own file, and the folder it was installed in;
* `/docs`, `/samples` and most of `/System` and `/Apps` to read, and `/tmp` to
  read and to change;
* the files that the user has given it ([Files that the user
  chooses](#files-that-the-user-chooses)).

For anything else the line `asks` has to name one of these words:

| Word | What it is for |
|---|---|
| `files` | To read and to change all files of the user, those on a stick and on other volumes too. |
| `files-read` | To read them, and no more. |
| `documents`, `pictures` | To read and to change what is in this folder of the user. |
| `network` | To connect to other computers. |
| `network-listen` | To have others connect to this one. |
| `programs` | To start other programs. |
| `printer` | To use a printer on the USB directly. Printing over the system takes no permission. |
| `camera`, `usb` | To use a camera, or another device on the USB. |
| `microphone` | To hear what is said in the room. The system does not record sound yet. |

The user reads your `asks` line in the Installer before he installs the program,
as sentences, and again when a new version asks for more. A program that is
started from its file, or that *Programs and Updates* has installed from a
catalogue, asks when it first does something of the kind: the panel of the system
names all its words at once, and the call waits until there is an answer. Ask
for as little as you can: files that the user opens, drops, pastes or chooses
need no permission at all. Whatever you ask for can be switched off in Settings
while the program runs. So treat `Error::NotAllowed` like any other error, at
every call and not only at the first: say what does not work without it, and go
on with the rest. `fs::describe` puts the reason behind it, in the language of
the user.

* A word that does not exist is found when the program is built: `cargo xtask`
  says which ones there are. A program that was built before there were
  permissions counts as one that asks for `files`, `network`, `network-listen`
  and `programs`.
* A program that another one has started has at most the permissions of the one
  that started it. If a script or the Command Prompt stands between the two,
  that changes nothing.
* The answer belongs to the program and not to its name. What was allowed to a
  signed program holds for its next version, if that has the same key. One that
  nobody has signed is another program as soon as its file has changed, unless
  the Installer puts it in the place of the one before.
* Where nobody can answer, in safe mode for instance, nothing is allowed, and
  nothing is remembered.
* No permission lets a program change `/System`, `/Apps`, the settings of the
  system or the keys of another program, or leads it to the files of another
  user. Those are for the programs of the system.

### Which servers a program uses

The firewall of DuffOS asks the user about every server that a program wants to reach for the first time. If your
program uses the network, say in its note which ones it needs, below `asks`:

```rust
asks: "network",
reaches: "api.example.com, *.example.com:443",
```

Whoever installs the program sees these servers and allows them with it, and is not asked while it runs. About any other
server he is asked the first time. Without the line he is asked about each.

* At most 16, with commas between them: a name, an address, or `*.` before a name with at least two parts, for all that is
  below it. Behind it, if you want to be that precise, a port, a range (`5000-5010`) or `web` (80 and 443).
* `*` alone cannot be asked for, nor can a device in the network of the user, such as `192.168.1.20`: nobody
  can know that one beforehand, so he is asked.
* A version that names more servers shows the new ones when it is installed.
* `cargo xtask pack`, `cargo xtask release` and `cargo xtask port` say what is wrong with the line. In a `port.txt` it is
  `reaches = ...`.
* Treat `Error::Blocked` like `Error::NotAllowed`: the user has said no, or takes back what he had allowed while the
  connection stands. A program that listens is not told that nobody may come in.

### Files that the user chooses

Most programs need no permission for files. The user gives a program the files
he points at: those that are named behind it when it is started
(`env::arguments()`), those he lets go over its window (`drag`), those he
pastes into it (`clipboard::files()` after Ctrl+V, Shift+Insert or an item of
its menu), and what he chooses in the panel of the system:

```rust
use duffos_sdk::gui::widgets::{pick_file, pick_folder};

// "Open". With `true` and a name it is "Save as". The closure paints the
// window behind the panel.
if let Some(path) = pick_file(&window, &mut |canvas| app.paint(canvas), false, "/Home/Documents", "") {
    app.open(&path);
}
// All that is in the folder comes with it.
if let Some(folder) = pick_folder(&window, &mut |canvas| app.paint(canvas), "/Home") {
    app.show(&folder);
}
```

The program may read and write such a file for as long as it runs, if the user
himself may. Write to exactly the path that you were given, or to that path with
`.part` behind it, and then rename it: any other name beside it is closed.
While files are only carried over the window, you can read their names, and
open them after they were let go. If you keep a path for the next start
("Recent files"), ask for `files-read` or have the user choose the file again.
A name that the user has given in "Save as" can become a folder as well, with
all that the program puts into it.

The panel is a program of the system and no part of yours: nobody but the user
can choose something in it. `peek` is the example.

### Other volumes

A stick, or another disk, has its files in `/Volumes/<name>` as long as its
volume is open, and `fs` works with them as with all others. A stick that is
plugged in is opened by the system; the program need not know. What it may want
to know is in `volumes`, with the feature `gui`:

```rust
use duffos_sdk::{println, volumes};

for volume in volumes::list()? {
    if volume.can_be_opened() {
        volumes::open(volume.id)?;
    }
}
println!("{}", volumes::of("/Volumes/STICK/notes.txt")?.name);
```

* **One that DuffOS has encrypted needs its password** (`needs_password`). A
  program does nothing about that: `open` has the system ask the user, however
  long he takes, and answers `Error::Cancelled` if he leaves the question. So a
  program does not open such a one when nobody is there who has asked for it. It
  is closed when it is ejected and when the user signs out.
* **A file cannot be renamed from one volume to another**: `fs::rename` and
  `fs::replace` answer `Error::OtherVolume`. Whoever moves something copies it,
  waits with `fs::sync` until the copy is on its disk, and removes the first
  one only then; the library `files` and `mv` at the prompt do that.
* **A stick can be gone at any moment.** Every call says so with an error, and
  the path is not there any more later on. A program that has read a file whole
  notices nothing.
* A program that is not of the system sees the files there only with the
  permission `files` or `files-read`, or where the user has pointed at one of
  them ([What a program may do](#what-a-program-may-do)).
* `volumes::eject` closes one and has its disk ready to be taken out, if no
  other volume of it is in use, and is refused while somebody uses it;
  `take_out` closes all of them. `check` looks for damage and comes back at
  once; `Volume::progress` says how far it is, `report` what was found.
  `repair` and `look_again` are for the programs of the system, and a repair
  takes an administrator where there are users (`rights::with_administrator`).
  `close` closes a volume and leaves its disk where it is, for one that writes
  to the disk itself.
* **People see disks and not `/Volumes`.** `for_people` gives the volumes to be
  shown, in the order of the File Explorer; `title` says what one is called,
  `remark` in a few words why it cannot be opened or written to, `place` on
  which disk it is, and `can_be_taken_out` whether *Safely remove* makes sense.
  A program that shows folders takes that one out of the top with
  `hide_their_folder`. One that only opens and saves files needs none of this:
  the file picker does all of it.
* **A disk can take many seconds to answer**, and a window should not stand
  still meanwhile. `Asked::send` has a thread ask, `list` or `open` for
  instance, and call something when the answer is there, which wakes the window
  (`Window::poster`); `answer` waits for it for as many milliseconds as one
  says. The File Explorer waits for 150, so that nothing flickers with a disk
  that is quick.
* The Recycle Bin is on the volume of the system, and nothing from another one
  goes into it: `files` asks whether it is to be deleted for good.
* `explorer/src/disks.rs` is the example with a window; the commands `disks`,
  `eject` and `check` (`crates/shell` of the system) are those without.

### Threads

```rust
extern crate alloc;

use alloc::vec::Vec;

use duffos_sdk::sync::channel;
use duffos_sdk::{println, thread};

fn main() -> i32 {
    // One thread for each processor, and a list of work for all of them.
    let (jobs, to_do) = channel::<u64>();
    let mut workers = Vec::new();
    for _ in 0..thread::available() {
        let to_do = to_do.clone();
        match thread::spawn("adding up", move || to_do.iter().sum::<u64>()) {
            Ok(worker) => workers.push(worker),
            // As many as there can be: the others do the work.
            Err(error) if workers.is_empty() => {
                println!("no thread: {}", error.message());
                return 1;
            }
            Err(_) => break,
        }
    }
    for number in 1..=1000 {
        let _ = jobs.send(number);
    }
    // Nothing more will come: each worker ends when the list is empty.
    drop(jobs);
    let sums = workers.into_iter().map(|worker| worker.join());
    println!("{}", sums.sum::<u64>());
    0
}
```

* A program has 32 threads at most, the one it begins with among them, and all
  programs together 104. A program should be able to go on without one that it
  does not get.
* `thread::spawn` wants a name, which stands in what is said about the thread
  when something goes wrong, and what the thread is to do; what it uses goes
  into the closure with `move`. `join` waits for the thread and hands out what
  it has come to. `thread::Builder` says more: how large the stack is (64 KiB,
  if nothing is said; 3 MiB at most) and how urgent the work is.
* **The program is over when `main` comes back**, whatever its other threads
  are doing, and when any of them does what a program may not do or panics (but
  for one that may do so alone, see below). No thread can be ended from outside:
  one that is to stop has to look whether it is.
* **One thread may panic alone:
  `Builder::spawn_alone(leaves, work, last_words)`.** It is for work on a file
  from outside with code that asks for memory as if there were always enough.
  The thread gets no more once less than `leaves` bytes are left of what the
  program may have. If it panics, it calls `last_words`, which tell the others
  and may neither ask for memory nor wait for a lock nor panic; what it had is
  lost until the program ends, so look at `mem::info` before the next one is
  started. Nobody can wait for such a thread, and it must hold no lock of
  `sync` while it does what can panic, asking for memory among it: the lock
  would stay taken. What a program may not do, and a stack that is full, still
  end the program. `pdf-viewer/src/desk.rs` is the example.
* `sync` has what they get along with: `Mutex`, `Condvar`, `Once` for a value
  that is made when it is first wanted, and `channel` and `bounded`, whose two
  ends can both be cloned. Whoever waits takes no time of a processor. A
  `static` of a program is a `Mutex` or a `Once`: there is no `thread_local!`,
  and no thread that can borrow from the one that has started it.
* A program that starts no thread asks the system for nothing of all this.
* What several threads print is not mixed within a line, as long as that has no
  more than 512 bytes.
* `threads/` is the example.

### Several windows

The window that the note of a program asks for is its main window. It can open
more while it runs, seven at most beside that one:

```rust
use duffos_sdk::gui::window::{Spec, Window, WindowEvent, next_event};
use duffos_sdk::lang::tr;
use duffos_sdk::thread;

let Some(main) = Window::open() else { return 1 };
let spec = Spec::new(tr("Colours"), (200, 320)).tool();
let Ok(colours) = Window::open_new(&spec) else { return 1 };

// Any thread can tell a window something: a number, which means what the
// program wants it to.
let done = main.poster();
let _ = thread::spawn("reading", move || {
    read_everything();
    let _ = done.post(1);
});

loop {
    match next_event(&[&main, &colours], None) {
        // The program is to end, whichever window hears of it.
        Some((_, WindowEvent::Close)) => return 0,
        Some((window, event)) if window == colours.id() => {
            // `CloseRequest` is about this window alone: let go of it.
        }
        Some((_, WindowEvent::Posted(what))) => { /* the thread is done */ }
        Some((_, event)) => { /* the main window */ }
        None => {}
    }
}
```

* A window is closed when the program lets go of it (`Window::open_new`
  returns an `Rc`). The main window stays until the program ends; whoever
  closes that one means the program.
* `Spec` says how a window is to be: its title and its size, `min_size`, and
  `tool` for one that belongs to the main window. A tool stands in front of
  it, goes away and comes back with it, and has no button of its own in the
  taskbar. Any other window is a window like all others.
* All programs together can have 24 windows beside their main windows, so
  `Error::TooManyWindows` is something to be ready for.
* `next_event` hears of all windows of the program, what happened first first.
  Whoever has a thread for each window calls `Window::next_event` in each; both
  at once does not work, because an event is taken once. A window belongs to
  the thread that has opened it, and the compiler sees to that; everybody else
  has its `Poster`. 32 numbers can wait in a window, and none gets lost: `post`
  says `Error::Busy` instead. `u64::MAX` is taken: the window that shows how
  far a printing is hears by it, and it can still come when that is over.
* A dialog, the panel in which the user chooses a file and the chooser look
  after the window that they are in. What happens in the others meanwhile waits, and so does what a
  thread has posted.
* Menus, work that is not saved (`set_unsaved`), Ctrl+C and dragging belong to
  each window: `Window::begin_drag` and `Window::carried` are for a window what
  `drag::begin` and `drag::carried` are for the main one.
* `hello.app --windows` is the example (`hello/src/windows.rs`).

### Printing

A program draws a page as it draws its window, only larger: 300 dots to an
inch. A panel asks the user what to print on, which paper and which pages, and
another thread draws them, so that the window goes on meanwhile.

```rust
use duffos_sdk::gui::widgets::{PrintPanel, show_progress};
use duffos_sdk::print::{self, Colours, Page, Plain, Progress};
use duffos_sdk::thread;

// How many pages there are can depend on the paper. The folder is where the
// user begins to choose a place for the file.
let pages_on = |paper| Plain::new(text.clone(), Page::new(paper)).pages() as u32;
let panel = PrintPanel::new(&name, &pages_on, "/Home/Documents").run(&window, &mut paint);
let Some(order) = panel else { return };

let progress = Progress::new(&window, &order);
let theirs = progress.clone();
let work = move || {
    let plain = Plain::new(text, Page::new(order.paper));
    print::run(&name, &order, &theirs, &mut |job, number| {
        // Called for each strip of the page: `top` is the line of the page
        // that the canvas begins with. The canvas is white.
        job.page(Colours::Grey, &mut |canvas, top| plain.draw(number as usize - 1, &name, canvas, top))
    });
};
if thread::spawn("printing", work).is_err() {
    // Nobody prints, so nobody would ever say that it is over.
    return;
}
// Until it is over, or the user has cancelled it. What went wrong is told.
let printed = show_progress(&window, &mut paint, &progress);
```

* **The panel offers "Save as PDF" and the printers of the page *Printers* of
  Settings** (`print::printers`), those on a USB cable among them as long as
  they are plugged in, with copies, both sides and colour as far as each has
  them. A program has nothing to do for one or the other: it draws pages, and
  `run` does the rest, without a permission. For a printer they go into a file
  among the data of the program, `/Home/AppData/<its id>/print` (those of a
  program of the system into `/tmp/print`, or on a computer with users into
  `/Home/AppData/print`, where the others cannot read it), and `print.app` sends
  that, in a window of its own; so `show_progress` is over when the pages are
  drawn, and the program may end while the paper is still coming.
* A program that has a PDF document already hands it over whole with
  `print::run_pdf`, if the user wants all of it on a printer that reads PDF
  (`Printer::pdf`); the PDF Viewer does.
* A page is a `Page` of a paper (A4, A5, Letter, Legal) and has its size in dots
  and its margins. It is asked for in strips of 256 lines, so nobody needs the
  35 MB of a whole one (the PDF Viewer takes them all the same, because its
  library draws whole pages). `Painter::with_origin` draws at the places of the
  page.
* `Plain` is a plain text on pages, with its name and the number of the page
  above; Notepad prints with it. `Text` writes a line of the same letters at
  any place of a page.
* `print::Place` says where a picture lies on a page and draws a band of it, however large the picture is; Pictures prints with it.
* If something could not be drawn on a page, call `Job::is_incomplete` after it: the user is asked before anything is printed.
* The colours of `theme` do not belong on paper: in the dark theme they are
  light.
* The file is there when all of it is on the disk, and not before. If a `Job`
  answers with an `Unfinished`, hand it on, as above; whoever takes long over a
  page looks at `Progress::is_over` now and then.
* A thread that ends alone says so with `Progress::abandon` as its last words,
  as in `pdf-viewer/src/printing.rs`.
* Notepad (`notepad/src/main.rs`), the PDF Viewer and Pictures are the examples.

### Dragging

Files and folders are carried from one window to another by the system
(`duffos_sdk::drag`), and a program takes part with a few lines. Notepad, the
Command Prompt, Pictures, the PDF Viewer and Archive take what is let go on
them (Archive copies it into the archive that it shows); the File Explorer and
the Desktop begin drags as well. Their sources show all of it.

**Taking what is let go on the window.** While something is carried over
the window the program gets `DragOver`, and says what letting go would
do; the system shows the sign for the answer beside the pointer. Until
the program answers, and again each time the pointer comes over the
window, the answer is "nothing": a program that knows nothing about
dragging takes nothing.

```rust
use duffos_sdk::drag::{self, Carried, Effect};

match event {
    // Something is carried over the window. The event has the place of
    // the pointer in the client area and the keys that are held:
    // `modifiers.ctrl` is how the user asks for a copy, and
    // `modifiers.shift` for a move, which counts from disk to disk.
    WindowEvent::DragOver { .. } => {
        let takes = matches!(drag::carried(), Some(Carried::Files(_)));
        window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
    }
    // The button was let go here. The window is in front by now, and
    // the work is the program's.
    WindowEvent::Drop { .. } => {
        if let Some(Carried::Files(paths)) = drag::carried() {
            // Open them, write their names down, move them here ...
        }
    }
    // The pointer has left the window, or the drag is over.
    WindowEvent::DragLeave => {}
    _ => {}
}
```

* The answers are `Effect::Nothing`, `Move`, `Copy`, and `Use` for what
  leaves the things where they are: they are opened, or their names are
  written down. A program that answers `Move` or `Copy` moves or copies
  the things itself when `Drop` comes. The library `files` of this
  folder (`act::would_drop`, `act::drop_into`) is what the File Explorer
  and the Desktop do it with, so that a drop asks the questions and says
  the words that Paste does. What the keys mean is there, too: without one
  a move on one disk and a copy to another.
* `drag::carried()` says what is carried only to the program whose window
  the pointer is over, and after `Drop` to the program that was given
  the things. To every other program nothing is carried.
* `Drop` is decided again from its own place and keys: the last answer
  may be older than the last move of the pointer.
* While a `Dialog` or a `Chooser` of the SDK, or the panel in which the user
  chooses a file, is on the screen, the window takes nothing.
* A file that is let go on the window may be read and changed by the program
  from then on, with or without a permission. While it is only carried over the
  window its name can be read, and nothing else.

**Beginning a drag.** `drag::Start` remembers where the left button went
down, and says when the pointer has gone six pixels from there:

```rust
WindowEvent::MouseDown { x, y, .. } if on_a_thing => self.start.press(x, y),
WindowEvent::MouseMove { x, y } if self.start.moved(x, y) => {
    let carried = Carried::Files(vec![path]);
    if drag::begin(&carried, Icon::TextFile, "notes.txt") {
        // The system carries it, and shows the picture and the line
        // beside the pointer.
        self.carrying = true;
    }
}
WindowEvent::MouseUp { .. } if !self.carrying => self.start.release(),
// How it ended: a window took the things, or none did.
WindowEvent::DragEnd { taken } => self.carrying = false,
```

* The system takes a drag only while the user holds the left button down
  in the window of the program, and `begin` says whether it did. What is
  carried is `Carried::Files`, absolute paths, or `Carried::Text`, 64 KiB
  at most.
* From then on the window hears no more of the mouse for this hold. A
  `MouseMove` or a `MouseUp` that was on its way before may still
  arrive: pass over both until `DragEnd`, which comes exactly once.
* The window the drag began in gets `DragOver` and `Drop` like any
  other, with `own: true`, and it gets `Drop` whatever it answered: a
  program moves things inside its own window with the same code. With
  that `Drop` its drag is over.
* No program of this folder begins a drag of text or takes one yet, and
  Peek and the template of `cargo xtask new` take nothing.

### Floating-point numbers

Every program may calculate with `f64` and `f32`. Usually each sum and each
product is then a call of a function that puts it together out of whole
numbers, because the target the programs are built for has no registers for
such numbers. A program that draws curves or works on pictures or sound asks
for the registers, in two places:

```
stopwatch float /samples/stopwatch.duff       in programs.txt
```

```toml
duffos-sdk = { workspace = true, features = ["gui", "float"] }    # in its Cargo.toml
```

```rust
use duffos_sdk::cpu::{self, Feature};
use duffos_sdk::float::math;

let height = math::sin(angle) * math::sqrt(size);
if cpu::has(Feature::Avx2) { /* a function with #[target_feature(enable = "avx2")] */ }
```

* `float::math` is the crate `libm` of the Rust project: `core` has no sine
  and no square root.
* The registers of SSE and SSE2 are on every processor DuffOS runs on, and the
  compiler uses them by itself. Wider ones are there where `cpu::has` says so.
  The system keeps all of them apart for each program.
* The program is built for the Rust target `x86_64-unknown-linux-musl`, the one
  of the ready-made targets with these registers that fits. Nothing of Linux
  gets into it, and there is no standard library: the crates it uses have to be
  `no_std`, like those of every program here. `.cargo/config.toml` says more.
* `curves/` is the example, and the PDF Viewer and Player are the programs of
  the system that are built like this.

### Themes

The user chooses a light or a dark theme and one of seven accents (Settings,
*Appearance*; in the registry, `system/appearance/theme` and `accent`). A
program with a window has nothing to do for it but draw with the colours of
`gui::theme`:

* `theme::TEXT`, `theme::SURFACE`, `theme::ACCENT` and the others are not
  colours but what a colour is for. What they look like is looked up when
  something is drawn. A colour written as a number stays what it is, also on
  a dark ground.
* When the user changes one of them, the window gets `WindowEvent::Resized`,
  although its size is the same, and draws everything again. Whoever keeps
  something that was made with the old look (a picture, a row of coloured
  letters) compares `appearance::changes()`.
* `appearance::look()` says what is chosen: `theme`, `accent`, `language`,
  and also `scale`, which is kept and told already and changes nothing yet.
  A program without a window calls `appearance::refresh()` first. `hello.app
  --look` is the example.
* A program that was built before there were themes gets a light window in
  either theme.
* The font shows the letters of Western and Central Europe, of Turkish and of
  the Baltic languages, and signs such as `€`, `–` and `…`. A program needs
  nothing for it: where a letter is not built in, the SDK reads the font file
  of the system. What the font does not have (Greek, Cyrillic) is a `?`.

### Texts in other languages

**Every text is written in English in the source, and marked**:
`tr("Close")` for one that is shown as it stands, `tf!("{name} is full.",
name = ...)` for one with values, both of `duffos_sdk::lang`. A marked text
is looked up among the translations when it is drawn, so a program that
draws when it is told to follows a change of the language by itself. What
the system or the SDK has to say about an error is there in the language of
the user with `shown(&error)`; `{error}` alone is English, for the log and
for the tests, which stay English in every language.

A text that is written down in one place and shown in another (in a table, in
a `const`, as an argument) is marked with `t!("...")` where it is written, and
looked up with `tr` where it is drawn. So is what a program hands to a library
in the middle of a sentence: `files::act::paste` wants `t!("on the desktop")`,
in English, and puts the translation into its own sentence.

The translations of the programs here are kept in `languages/<language>/<id
of the program>.txt`; what several of them say is in `common.txt` beside those.
On the volume they are in `/System/Languages`. **A program that is installed
from a package brings its own**, as `languages/<language>.txt` in its folder:
`cargo xtask pack` takes the file with its id along, and Clock is the example.
Its name is in `common.txt` of the system all the same, for the Menu shows it
and does not look into the packages.

The user chooses the language in Settings, on the page *Language* (in the
registry, `system/language = it`), and every window that is open follows.
Italian is the only other language so far. These programs speak it: the File
Explorer, Notepad, the Command Prompt, the Calculator, Settings, the Task
Manager, the Registry Editor, the Desktop, the Installer, Message, Archive,
Pictures, the PDF Viewer, Player, Print, Install DuffOS, Update, Clock, and
`curl` in what it says about an address or a server: all programs of the system. At the
prompt that goes for what a command tells the user; what it finds is the same
in every language, so that a script can go by it. Hello greets in Italian and
has its windows in Italian, which shows how it is done, and Beep says in
Italian what a user reads of it; Peek, Curves, Knock, Threads and Faults stay
English, for they are there to be read and to be tested with.

The names of the keys beside the items of a menu are given in English
(`"Ctrl+Shift+S"`, `"Delete"`), and the system shows them as the keyboard of the
language calls them.

Italian is mostly longer than English. A text that is painted into a place of a
fixed width wants a second look at 640x480: what does not fit is cut, and
mostly nothing but an eye notices.

```
cargo xtask words
```

says which marked texts of the programs and of the system have no
translation, and what is wrong in the files of a language; `cargo test`
fails for the same reasons. (It does not look at files that lie in the folder
`files/` of a package.) `../DuffOS/languages/README.md` explains the files.

### Notifications

```rust
use duffos_sdk::notify::{self, Kind, Notification};

let told = notify::show(&Notification {
    title: "The copy is done",
    text: "All 24 files are in /Home/Backup.",
    kind: Kind::Info,
    argument: Some("/Home/Backup"),
});
// Later, if the user has seen it in the window: notify::withdraw(number).
```

* What is told stands at the lower right of the screen for eight seconds,
  with the name and the picture of the program, and then in the list above
  the clock. One of `Kind::Problem` stays until the user has answered it, so
  it is for what must not be overlooked.
* A click brings the window of the program to the front. If there is an
  `argument`, the window gets the event `Again`, and `Window::asked` gives the
  program that text. If the program has ended meanwhile it is started again,
  with the `argument` as its first one. An `argument` that is a path gives the
  program no permission for that file: the program has written it, and not the
  user. A program without a window is started that way as well, if it has given
  an `argument`; without one, what it has told only goes away.
* A program can tell five things in ten seconds; what is more is refused
  with `Error::Busy`. The user can want not to be disturbed, and finds
  everything in the list only. So what has to be known for certain belongs
  into the window.
* Clock and the Installer are the examples, and `faults.app notify` does
  everything that is refused.

### Sound

```rust
use duffos_sdk::sound::{Output, RATE};
use duffos_sdk::{Error, println};

fn play(samples: &[i16]) -> Result<(), Error> {
    // 44,100 numbers a second for each of two channels, left and right in turn.
    let mut output = Output::open(44_100, 2)?;
    output.write(samples)?;
    // Waits until the last of it was heard.
    output.finish()?;
    let state = output.state()?;
    println!("{} ms were heard.", state.heard * 1000 / u64::from(RATE));
    Ok(())
}
```

* An `Output` is one sound. A program can have eight at once, and what other
  programs play is heard with them. The next one is refused with
  `Error::TooManyOpen`.
* It takes what a file has: any number of numbers a second from 4,000 to
  384,000, one channel to eight, whole numbers (`write`, or `write_bytes` with
  the form they have in the file) and floating-point ones (`write_floats`). The
  system plays 48,000 frames a second with two channels, and `write_frames`
  takes those as they are.
* `write` waits while there is a third of a second still to be heard, so a
  program can write as fast as it likes. It is heard as soon as 40 ms are
  there. **Whoever comes too late is silent until a tenth of a second is
  ready**, one gap instead of many, and `State::missed` counts what was
  lacking. A program that has other things to do as well plays in a thread of
  its own.
* **A computer without a device is no error**: the sound takes as long as it
  would be heard, and `State::is_heard` is for whoever wants to tell the user.
* `pause` and `go_on`, `throw_away` for a jump to another place, and
  `set_level` (0 to 100) below the volume of the user, which no program changes
  with this. What is shown while something plays goes by `State::heard`.
* An `Output` that is dropped is played to its end, also when the program ends
  by itself meanwhile. One that is still open when a program ends fades out at
  once.
* **The keys for music that a keyboard has** come as `WindowEvent::Media`
  (`PlayPause`, `Next`, `Previous`, `Stop`) to the program that has played
  something last, whichever window is in front. A program that has nothing to
  stop or to go on with passes over them.
* `sound::tone` makes tones, and `sound::list` says which devices there are and
  what plays: to a program of the system what all play, to any other its own.
  Of a device it says whether it is the one in use, whether nothing is plugged
  into it (`is_empty`), and whether it has the volume for headphones
  (`is_headphones`). Its name is English; `sound::device::shown` has it in the
  language of the user. How loud everything is and which device is used are
  keys of the registry, `system/sound/...`, which only a program of the system
  may write. A headset or a loudspeaker on a USB port comes and goes while
  something plays; the program that plays hears nothing of it.
* Nothing can be recorded yet. `beep.app` is the example, and `player/` a
  program that plays files in a thread of its own.

### The battery and the brightness

```rust
use duffos_sdk::lang::shown;
use duffos_sdk::power::{self, Level};
use duffos_sdk::println;

fn main() -> i32 {
    let status = power::status();
    if status.has_battery {
        println!("Battery: {}", shown(&Level(status)));     // 87 %, 2 h 55 min left
    }
    for battery in power::batteries() {
        println!("{} by {}", battery.model, battery.maker);
    }
    0
}
```

* The system reads the battery twice a minute, and at once when the plug or the
  battery says that something is new. Whoever asks gets what was read last, and
  waits for nothing. **What a computer does not have, or does not say, is not
  there in the answer**, so a program shows what there is and has no empty
  lines.
* `Level`, `Contents` and `Degrees` are the words for it, the same ones the
  taskbar, Settings and the command `power` have.
* `power::set_brightness` (per cent) and `power::step_brightness` (one level, as
  the keys do) are for the programs of the system, and so is `power::read_now`,
  which waits until everything was read anew. `Error::NotOffered` is the answer
  of a computer whose brightness DuffOS cannot change.
* The user is warned by the system, and the computer is shut down by it when the
  battery is empty. A program has nothing to do for that but to say with
  `set_unsaved` when there is something to save.
* The command `power` (`crates/shell` of the system) and the page *Power* of
  Settings are the examples.

### Random numbers and universal time

```rust
use duffos_sdk::time::{self, Date};
use duffos_sdk::{println, random};

fn main() -> i32 {
    let mut key = [0u8; 32];
    if let Err(error) = random::fill(&mut key) {
        println!("no random numbers: {}", error.message());
        return 1;
    }
    if let Some(date) = time::utc().and_then(|seconds| Date::from_seconds(seconds as i64)) {
        println!("it is {date} in universal time");
    }
    0
}
```

* `random::fill` gives numbers nobody can guess, as many as wanted. All of
  them come from one source in the system. It can fail: on a computer that
  has no generator of its own, and has not collected enough yet, it waits
  three seconds and answers `Error::TimedOut`. What is in the buffer then
  is not random; say so, and do not make a key from the clock instead.
* `time::utc` is the seconds since the start of 1970 in universal time,
  from a time server if one has answered, else from the clock of the
  computer and the place or the zone that is set. `time::now` stays what it was: the
  time as the user reads it. **It jumps**: where there is summer time, an hour is
  missing in one night of the year and comes twice in another. So measure how long
  something takes with `time::uptime_ms`, and keep a moment as `time::utc`.
* `knock.app random` and `knock.app time` show both.

### The network

Since DuffOS 0.6 a program reaches the network through the module `net`
of the SDK. It needs no feature and no window, but a permission: `network` to
ask for a name and to connect, `network-listen` to have others connect ([What a
program may do](#what-a-program-may-do)). `knock/` is the example:

```rust
use duffos_sdk::net::Tcp;
use duffos_sdk::println;

fn knock(machine: &str, port: u16, words: &str) -> Result<(), duffos_sdk::Error> {
    // Ten seconds for the name servers, and ten for all addresses of the machine together.
    let mut connection = Tcp::connect_by_name(machine, port, 10_000)?;
    connection.send_all(words.as_bytes(), 5000)?;
    let mut answer = [0u8; 512];
    let read = connection.receive(&mut answer, 5000)?;
    println!("{machine} answered {read} bytes");
    Ok(())
    // The connection is closed here, where it goes out of scope.
}
```

* `net::status()` says how the network stands: whether there is an
  adapter DuffOS knows, whether the cable is in, the address with its
  mask, gateway and name servers and who gave it, the time from the
  network, and what was sent and received. `net::resolve_for` asks the name
  servers (an address in writing is answered without asking), and
  `net::resolve` does so for whoever does not say which port he wants to go to;
  the firewall asks the user before, and can name the port with the first one.
  A server that he has refused answers `Error::Blocked`.
  `net::ping` sends one echo request, `net::neighbours` and
  `net::sockets` are the lists `arp` and `netstat` show. `net::renew` and
  `net::release`, which `ipconfig` and Settings use, are for the
  programs of the system.
* `Tcp`: `connect`, or `open`, `listen` and `accept`; then `send`,
  `send_all` and `receive`, which gives 0 when the other side has closed.
  A listening socket takes one connection and becomes that connection;
  to take the next, the program listens again with a new one.
* `Udp`: `open`, `bind` (port 0 lets the system choose one), `send_to`
  and `receive_from`. A datagram carries `net::MAX_DATAGRAM` (1472)
  bytes at most, and `net::MAX_DATAGRAM_SIX` (1232) to an address of IPv6.
* **Two kinds of addresses.** The system speaks IPv4 and, where a router offers it, IPv6. `Tcp::connect_by_name`
  tries whatever addresses a name has, and one that does not answer costs two seconds at most if another one follows. A
  program that names the other computer needs no more than that, and the modules `web` and `tls` do it for you. If your
  program shows or keeps addresses, use `net::IpAddress`: `net::resolve_all` gives all addresses of a name in the
  order to try them, `Tcp::connect_first` connects to the first one that answers and says which one it was,
  `Tcp::connect_any` to the one you give. `IpAddress::parse` reads both kinds. `Tcp::connect`, `net::resolve`,
  `Udp::send_to` and the others with an `Ipv4` stay, and know that kind only: a program that uses them has no way to a
  server that has IPv6 alone.
* **To be reached over IPv6** open the socket with `Tcp::open_for_both()` or `Udp::open_for_both()`, and ask who
  has come with `accept_any` and `receive_any`. (`accept` and `receive_from` answer `BadArgument` on such a socket, for they
  could not say who it is.) With `Tcp::open` and `Udp::open` your program hears IPv4 only. The user is asked the same question in
  both cases, once. `knock.app listen <port> both` is the example.
* `net::status()` says `Connected` with an address of either kind; `address` is empty if there is IPv6 only, and
  `net::status6()` has those addresses. `Error::NoNetwork` from a connection means that there is no way to an address of
  that kind now.
* Everything that waits takes the longest it may wait, in milliseconds,
  and fails with `Error::TimedOut` after that. A wait also ends, with
  `Error::Interrupted`, when the program is being ended, and in a
  program with a window when the user presses Ctrl+C or closes the
  window. `net::describe(error)` gives the sentence the system has for
  an error ("the other computer refused the connection").
* A program has `net::MAX_SOCKETS` (8) sockets at most. What it has open
  is closed when it ends, however it ends: by returning, by a panic, or
  ended by the system. A `Tcp` or a `Udp` that goes out of scope is
  closed at once.
* What a `Tcp` carries is not encrypted; for the web
  there is the module of the next section. Without an adapter, a cable or an
  address every call fails at once with the error that says which of them is
  missing.
* `net::words` has amounts of bytes and spans of time in the words the
  system uses ("2.4 MB", "1 h 59 min"), and `net::Manual` checks an
  address that a user typed against its mask and its gateway, with a
  sentence for what is wrong. Settings uses both.

### Pipes, other programs, and waiting for several things

`process::Command` starts a program with what it reads, where it writes, its folder and its variables;
`stream::pipe()` makes a pipe whose ends can be given to it; `io::stdin()` reads what somebody types at the
prompt, or what comes out of a `|`. `poll::wait` waits for pipes, connections, programs, windows and
sounds in one call, and says which of them has something. `knock.app all` is the example: it waits for
machines that connect, for datagrams and for lines that are typed, all at once. `fs::File` is a file that
stays open: `Options` says for what, `Keep` keeps a part of it from others.

### From the web

With the feature `web` a program fetches what an address on the web names,
into memory or into a file. Its note asks for `network`:

```toml
duffos-sdk = { workspace = true, features = ["web"] }    # beside "gui" and "float", if it has them
```

```rust
use duffos_sdk::lang::shown;
use duffos_sdk::web::{self, Options};

let options = Options::up_to(64 * 1024);
match web::to_memory("https://example.org/news.txt", &options, &mut |_| true) {
    Ok((_, news)) => show(&news),
    Err(error) => println!("{}", shown(&error)),
}
```

* The program says how long the thing may be. It follows a server that points
  elsewhere, five times at most, and never from an encrypted address to one
  that is not.
* `web::to_file` writes to `<file>.part` and gives the file its name when all
  of it is there. What was cut off is gone on with the next time, if the server
  can do that and still has the same.
* The function that is handed over is asked at least ten times a second whether
  to go on, but for the time in which the server is looked for and connected
  to, twenty seconds at most. A program with a window handles there what waits
  for it, and stands still for about a tenth of a second when an encrypted
  connection begins. One that fetches in a thread of its own, while another one
  looks after the window, says so with `Options::beside`: then closing the
  window or Ctrl+C does not end the fetching by itself, and the program can ask
  first (`update/src/fetch.rs`).
* **An `https://` address is read from a server that shows who it is, or not at
  all.** Trusted is whom Mozilla trusts, and whoever has a certificate in
  `/System/Certificates`, where only the user and the programs of the system can
  put one. The error is a sentence that says what is wrong, and there is no
  option to go on anyway. A certificate that was taken back by whoever signed it
  is not noticed. The clock of the computer has to be right to the day.
* **Most of the cryptography was never audited.** It is that of the project
  RustCrypto, under `rustls`, and right in its tests and in ours; the README of
  the system says of each crate what is known about it.
* A program with the feature is less than 100 KB larger. `curl`, `knock.app`,
  Print, Programs and Updates and the Desktop have it. What encrypts is the library `tls` of the system, which is
  opened with the first `https://` and is in memory once for all who use it. If
  it is missing or too old, only addresses without encryption can be fetched,
  and the error says so.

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

builds the program and writes `target/packages/clock-2.0.0.duff`; a
second argument names another file to write. What goes in:

* the program, as `<id>.app`;
* every file in the folder `files/` of the package, if there is one, with
  its folders (three deep at most). `clock/files/readme.txt` ends up as
  `/Apps/Clock/readme.txt`;
* the texts of the program in other languages, if it has any:
  `languages/it/clock.txt` of this folder ends up as
  `/Apps/Clock/languages/it.txt`;
* `licences.txt`: which crates of others are in the program, and the texts of
  their licences, which most of them want beside it. The tool collects them from
  the folders of the crates (`../DuffOS/crates/licences`). If one has no licence,
  one that nobody has looked at, or no text of it, there is no package, and
  `cargo test` says so as well. The programs that are on the volume of the system
  have theirs in the file of the system, `/System/Apps/licences.txt`. What is
  taken over into this folder keeps its text beside its `Cargo.toml`, which
  names the licence.

Nothing about the package is written down twice: its id, name, version
and the sentence about it are read from the note of the program, which is
why a program without `id` cannot be packed. A program whose note asks for no
window cannot be either, unless it says `prompt: "yes"`: what is installed goes into the Menu, and
the Menu starts windows, or a Command Prompt for such a program.

The file is not compressed. It begins with a signature and the version of
the format; then come a short text that describes the program, the list
of the files with the length and the SHA-256 sum of each, a sum over all
of that, and the files themselves. The crate `duffos-pack` of the system
(`../DuffOS/crates/pack`) is the one place that knows the format: this
tool makes packages with it, the Installer reads them with it, and the
system uses it when it starts, to undo an installation that was cut off.

The sums show that a package arrived as it was made: one that was damaged on
the way is refused. They do not show who made it, and whoever can make a
package can make its sums. That is what a signature is for (below). What the
Installer installs, signed or not, can do what any program outside
`/System/Apps` can do: what the user allows it, of what its note asks for
([What a program may do](#what-a-program-may-do)).

A line of `programs.txt` whose path ends with `.duff` puts the package of
a program on the volume instead of its file:

```
clock         /samples/clock-2.0.0.duff
clock-seconds /samples/clock-2.1.0.duff
```

In DuffOS, opening a package starts the Installer. It reads the whole package,
checks every sum, every name and every signature, says what the package holds,
who has signed it and what the program will be allowed to do if it is
installed, and asks, in its own window, with the buttons at the lower right;
then the program is in `/Apps/<its name>` and in the Menu. When
the question is about a program that is new there is a box at the lower left,
"Put a shortcut on the desktop", which is ticked: the program gets an icon
there, with the picture its note asks for. The shortcut is a text file that
names the program by its id (`program = clock`), so nothing in it has to change
when the program does. A version that is installed already is replaced after a
question, and what the program kept in the registry stays, and so does what the
user has allowed or refused it; only what the new version asks for beyond that
is shown again. The desktop is left as it is. Settings, on the page "Apps", lists what was installed, with its
version and what it holds on the volume, puts a shortcut to a program on the
desktop, and takes a program off the system again: its folder, its line in the
Menu, its shortcuts on the desktop, and its keys.

### Signing a package

A signature says that a package comes from whoever has a certain key, and that
nothing in it has changed since. It says nothing about whether the program is
any good.

```
cargo xtask keygen anna.key                                 in ../DuffOS, once
DUFFOS_SIGNING_KEY=/home/anna/keys/anna.key cargo xtask pack clock
```

* `keygen` asks for a passphrase and writes the secret half of the key into the
  file, which nobody can use without it. It refuses a folder that is in a
  repository. It names the fingerprint of the key, which is what others can
  compare. The README of the system has more about it, and about what the keys
  of DuffOS itself are for.
* `pack` and `release` sign what they make if the variable is set, and say so
  if it is not. A package that is there already is signed with `cargo xtask
  sign <file> --key <file of the key>` in `../DuffOS`. Several can sign one
  package.
* **The Installer says who it was**: by name if the computer knows the key,
  otherwise as somebody unknown, with the fingerprint, and offers to trust that
  maker from now on, under a name the user gives. A package that nobody has
  signed can be installed as well, after a question that says so.
* **From then on only the same key replaces the program.** An unsigned package,
  or one of somebody else, is refused until the user has taken the program off.
  So whoever loses the key cannot make a newer version any more for those who
  have the program: keep a copy.
* A signature that is wrong is worse than none: such a package is refused,
  whoever has made it.
* The key `tests/keys/test-maker.key` of the system is for its tests. Everybody
  has it, and only a test build believes it.

### What a program needs

```rust
duffos_sdk::program! {
    main: main,
    id: "words",
    name: "Words",
    version: env!("CARGO_PKG_VERSION"),
    window: "480x320",
    needs: "dictionary >= 1.0, system >= 0.7.0",
}
```

The line goes from the note into the package. The Installer refuses it as long
as something of that is missing or too old, names what it is, and fetches
nothing: the user installs the other program first. *Programs and Updates* does
fetch it: a program that is installed from a catalogue on the network brings
what it needs along, if the same catalogue has it, and the user is told before.
An older version of a
program can take the place of a newer one, and a program can be taken off,
although others need it; whoever does that, in Settings, with the Installer or
with `uninstall` at the prompt, is told which ones they are. When a program
starts nobody looks, so it should be able to say in words that the other one is
not there.

### How a package reaches a machine

The Installer takes a package from wherever a file can be: the disk DuffOS runs
from, or a stick.

* **With the image.** A line in `programs.txt` (above) puts the package into
  the image that `cargo xtask` builds in `../DuffOS`; a package that was built
  elsewhere is a file like any other, and a file put under `../DuffOS/rootfs/`
  is on the volume of the next image, in the same place.
* **On a stick.** Another system copies it onto one with FAT32, and DuffOS
  opens that when it is plugged in; a double click on the package there is
  enough. The stick has to be another one than the one DuffOS starts from: the
  volume of the image has DuffFS, which no other system reads. `cargo xtask
  volume write`, in `../DuffOS`, puts a file into that volume all the same. In
  the scenarios of the system files come and go on sticks that way, and a
  program was started from one; **a package was not installed from one yet**,
  and no real stick was tried at all.
* **Onto the disk, from another system.** A computer on which DuffOS was
  installed with FAT32, which is one of the ways of Install DuffOS and not the
  one that it offers, shows its volume to other systems as a drive, so a
  package can be copied onto it while DuffOS is not running from it. That has
  not been tried.
* **From a catalogue.** *Programs and Updates* shows what a catalogue on the
  network offers, installs it with what it needs, and brings it up to date. A
  catalogue is a file with a signature that names the packages and their sums;
  `cargo xtask catalogue` in `../DuffOS` makes one, and the README there says
  how. The scenarios of the system install from one that the build tool serves.
  **There is none for these programs yet**: which address it has, and with
  which key it is signed, is not decided.
* **Over the network by hand.** `curl -o /Home/clock.duff <address>` at the
  Command
  Prompt writes what a server has to a file: another computer on the same
  network that serves a folder, or, since the system can do HTTPS, the page of
  a release here, with the address of its `.duff` file. DuffOS 0.6.0 had no
  HTTPS and cannot do the second. A fetching that was cut off is gone on with
  by the same line and `-C`. The scenarios of the system fetch files this way,
  encrypted and not, and compare them byte for byte, from a server of the build
  tool; **a package was not fetched this way yet, and nothing was ever fetched
  from GitHub**. The Installer checks the sums and the signatures of a package
  wherever it came from.

On a live system (the ISO image) the volume is kept in memory: what is
installed there is gone when the machine is switched off.

## Programs in C

A program that somebody has written in C can be made into one of DuffOS:

```
cargo xtask port                      # the ports there are, and whether clang is there
cargo xtask port lua                  # makes lua-5.4.7.duff
cargo xtask port lua --tests <folder> # fetches the tests of its authors
```

It fetches the sources from their authors, once, holds them against the sum in `ports/<name>/port.txt`,
compiles them with clang and links them with the library in `libc/`. **It needs clang**, and `curl` for
the sources; everything else here needs neither. `cargo xtask help` says what can stand in a `port.txt`.
The package has the licence of the authors in it, and `licences.txt` for what is in the library.

**What there is**: 298 functions in twelve headers, all of them from the C standard but for `popen`, `pclose`
and `isatty`. Dates know summer time. What is not there is not
declared, and `cargo xtask port` names all that a program misses in one line.

**What is not like elsewhere** stands at the head of `libc/src/lib.rs`. In short: `long double` is `double`; there is one
thread, one locale and a stack of 1 MiB; no signal comes from outside, and writing into a pipe that nobody
reads is the error `EPIPE`; a file that is open can be neither removed nor renamed; a command that was
started with `popen` is ended with its program if that is ended from outside. There is no `scanf`, and nothing for
the network. `system` and `popen` need the permission `programs`, and files outside the folder of the
program `files`, as for every program (`asks` in `port.txt`).

## Releases

What is released here are single programs. A
[release](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases) is one program in one version, and the file to download
is its package. The release, its tag and the package are called by the id
and the version of the program, as the program says them of itself:
`clock-1.1.0`, `clock-1.1.0.duff`.

There is a release of every program that has a window and is not part of the
system: Clock, in both versions, and Peek. (Curves is newer than those releases
and has none yet.) There is none of the twenty-three programs of the system: they
come with the system, in every image of it, and the Installer refuses a package
whose program has the id of one of them. Hello, Faults, Copies, Threads, Knock and Beep
ask for no window and do not say that they belong into the prompt, so they cannot be packed. The
releases `clock-1.0.0` and `clock-1.1.0` are the clock before it had alarms, a
timer and a stopwatch; `clock-2.0.0` and `clock-2.1.0` are the one of DuffOS
0.6.0. **The Clock of today has the same two numbers and more in it** (Italian,
a notification for an alarm, the dark theme), so it needs new ones before it is
released. And no package that is built today runs on DuffOS 0.6.0, which takes
only programs that are linked to its one address ([How a program is
linked](#how-a-program-is-linked)).

A package from that page has not been installed on a machine yet. The
installations that were tried began with a package that the image carried or
that a server of the build tool had, built on the same machine (see "How a
package reaches a machine" above).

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

which builds the programs, makes the package of the one that says this id and
this version of itself, and stops if none does. The package is published with
its SHA-256 checksum, and with a few words that the tool writes from the note
of the program: what it is, what it needs, and whether it is signed.

What the workflow makes is not signed: a key belongs neither into this
repository nor into its secrets, but to whoever holds it, at home. To publish a
signed package, run the same command there with `DUFFOS_SIGNING_KEY` set, and
put the package, its checksum and its words on the page in the place of those
of the workflow. The checksum has to be made after signing, because that
changes the file. No package of the releases is signed so far.

The tag that `SYSTEM` names is that of DuffOS 0.7.0: a program can be released
as soon as that version of the system is.

The same workflow can be started by hand with the name of a release (on
GitHub: Actions, "Release of a program", "Run workflow"). It then builds
the package and keeps it with the run, and publishes nothing: a way to
see what a tag would publish.

## A new page in Settings

Each page of Settings is a file in `settings/src/pages/` with a type that has
the trait `Page`: what it is called, its picture, what it paints, what the
keyboard can be on (`type Part`) and what happens there, and the line the
scenarios read. What all pages have in common, such as the list at the left,
Tab and a button that acts when it is let go, is in `page.rs` and `frame.rs`; a
row that is on or off is in `switch.rs`, and a list to choose from in
`list.rs`. A new page is such a file and one line in the list `pages!` of
`pages/mod.rs`, at the place where it is to stand. What Welcome asks as well, the
language, the place and the look, is in the library `choices`, so that both have
the same lists and keep a choice in the same way. A page has to fit into the
smallest window. Three can have more than fits: *Power* moves by whole blocks
(`pages/power.rs`), and so does *Mouse and touchpad* (`pages/pointer.rs`), with
a bar, as *Network* has one (`pages/network.rs`). A page that shows what changes
by itself says how often it wants to look (`every_ms`); its `tick` gets the
`Place`, so it can ask something when an answer has come, as *Printers* does.
What it stores goes to `registry::settings_key(key)`, so that a matter of taste
is the user's own. A page that stores nothing and asks the system at the click
is *Start* (`pages/start.rs`). One that starts something which takes its time
and shows what has come of it is *Bluetooth* (`pages/bluetooth.rs`), and one
that has the system ask for a password *Encryption* (`pages/encryption.rs`). A
new page stands below those there are, so that each keeps its row.

## How a program is linked

`.cargo/config.toml` holds the options. The linker makes a position-independent
executable (`--pie`): every program is loaded somewhere else each time, in its
own address space. Its code finds everything from where it runs. In its data
stand addresses all the same, such as those of its texts and functions; the
linker writes down where they are (`--pack-dyn-relocs=relr`, one bit for most
of them), and the system puts them right before it loads the program. There is
nothing else it does at the start, and no names are looked up. A library of the
system is something a program asks for while it runs.

The file is an ELF executable with four parts to load (constants, code, tables
of addresses that are read-only once loaded, data). The system refuses a file
whose parts overlap, lie outside the memory of a program, or are writable and
executable at once, and one that wants an address written where it has no data.
Where the system ends a program, the log names the instruction twice: where it
was this time, and behind a plus where it is in the file
(`0x43b6328eb7e7 (+0x107e7)`), which is what `llvm-objdump` and `addr2line`
want.

A program that is linked to a fixed address, as all of them were up to DuffOS
0.6.0, still runs, and is always there. `cargo xtask` of the system puts none on
the volume. The other way round it does not work: DuffOS 0.6.0 refuses the
programs of today.

## Licence

The programs of the system are under the [GNU General Public License, version
3](LICENSE); the samples, the C library and the library `tls` are under the [MIT
licence](LICENSE-MIT), to be learned from and built with. A program that only
uses DuffOS may have any licence. [LICENSING.md](LICENSING.md) says it for each part.
