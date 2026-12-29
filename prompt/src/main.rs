//! The Command Prompt: the program behind the "Command Prompt" window.
//!
//! What the commands do is decided in the `duffos-shell` crate, which knows
//! nothing about the system and is tested on the machine it is built on.
//! This program connects it to the real system: the terminal in the window,
//! the key presses that arrive at the window, the files, the registry, the
//! other programs and the power control.
//!
//! Without arguments it is a prompt. It can also run one thing and be over:
//!
//! * `prompt.app <script> [argument]...` runs the commands in a file, and
//!   leaves the window open until somebody has read what is in it,
//! * `prompt.app -c <commands> [argument]...` runs these commands and ends.
//!
//! What they write goes to the window, and to the program that has started
//! this one; the code it ends with is theirs. If that program gives something
//! to `-c`, or reads what it writes, there is no window: then this is what `sh -c`
//! is on other systems.
//!
//! `prompt.app <program>.app [argument]...` is a prompt at which this is entered already. That is how
//! a program that has no window and belongs in here (`prompt = yes` in its note) is opened from the Menu, the
//! desktop and the File Explorer. When it is over the prompt stays.
//!
//! A program that is started here reads what is typed for it, line by line. It
//! is only asked for when the program wants to read: then a line can be typed
//! as at the prompt, and Ctrl+D says that no more comes. Everything that is typed
//! while no program wants it waits for the prompt.
//!
//! Several programs can run at the same time. The shell knows what each of
//! them needs next, and this program waits for all of that in one place: while
//! something runs, and while the prompt waits for a line. What a program in
//! the background writes then appears above the prompt.

#![no_std]
#![no_main]

extern crate alloc;

mod crash;
mod disks;
mod firmware;
mod held;
mod memory;
mod mounts;
mod programs;
mod terminal;
mod update;
mod usb;
mod users;
mod way;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::boot::{self, NextStart};
use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::firewall::{self, Connection, Here, KeptOut, Traffic};
use duffos_sdk::files::{self as fs, Access, FsError, Listing, Metadata, Timestamp, WriteMode};
use duffos_sdk::gui::grid;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Name, Plain, Say, Word, said, shown, t, tf, tr};
use duffos_sdk::poll::{self, FOREVER, Wait};
use duffos_sdk::process;
use duffos_sdk::programs::types;
use duffos_sdk::registry::{self, Value, key};
use duffos_sdk::net::{self, IpAddress, Neighbour, Pong, SocketInfo, Status, Status6};
use duffos_sdk::packages::{self, Installed, Kept};
use duffos_sdk::fs::{File, Options, Seek};
use duffos_sdk::{Error, clipboard, env, io, mem, power, println, rights, system, time, volumes};
use duffos_shell::editor::{Edit, LineEditor};
use duffos_shell::net::NetError;
use duffos_shell::{
    Await, Awaited, Ends, Env, Jobs, Outcome, ProgramEnd, Shell, Start, Started, Stream, Volume, Woken, typed_path,
};
use files::installed;

use programs::{Known, Open, Programs};
use terminal::Terminal;

// The window holds 80 columns and 25 rows of text when it opens, and four
// short rows at least. The note of a program is text, so the sizes are
// written out; what follows keeps them true to the measures of a terminal.
duffos_sdk::program! {
    main: main,
    id: "prompt",
    name: "Command Prompt",
    version: env!("CARGO_PKG_VERSION"),
    window: "656x416",
    window_min: "208x80",
    window_unless: "-c",
    icon: "terminal",
}

const _: () = {
    let (width, height) = grid::client_size(80, 25);
    assert!(width == 656 && height == 416, "the note above names the size of 80 columns and 25 rows");
    let (width, height) = grid::client_size(24, 4);
    assert!(width == 208 && height == 80, "the note above names the size of 24 columns and 4 rows");
};

/// The file of Notepad, which the command `notepad` opens.
const NOTEPAD: &str = "/System/Apps/notepad.app";

/// Rows that one notch of the mouse wheel scrolls.
const WHEEL_ROWS: isize = 3;
/// The argument that says that the next one is commands and no file.
const COMMANDS: &str = "-c";
/// The code this program ends with if it was started the wrong way. Every
/// command of the shell says it with the same number.
const WRONG_CALL: i32 = 2;

/// How long the prompt waits for a program before it looks at its window all
/// the same, in milliseconds: whoever does not for long counts as one that does
/// not answer. Nothing else waits for this: what a program writes, what it wants to
/// read and Ctrl+C all end the wait.
const PROGRAM_WAIT_MS: u64 = 1000;
/// How long it waits before it asks again after a program that it has told to end, while its own window
/// is to be closed.
const INTERRUPTED_WAIT_MS: u64 = 10;
/// How often it is looked at whether the computer is still being turned off.
const SHUTDOWN_WAIT_MS: u64 = 100;

// The items of the menu that a right click shows.
const MENU_COPY: u16 = 1;
const MENU_PASTE: u16 = 2;
const MENU_SELECT_ALL: u16 = 3;

/// So many bytes of a line are told, and the rest is left out: the system
/// takes no line for the tests that is longer than 4 KiB, and a file can have
/// lines of any length. The whole window can be copied, too.
const MAX_TOLD: usize = 4000;

/// Test builds of the system only: copies what happens in the terminal to
/// the serial port, so that the automated tests can follow it without
/// reading the screen. Every line starts with a marker:
///
/// * `shell| ` — a line of output,
/// * `shell? ` — the prompt is shown and the program waits for a command,
/// * `shell! ` — the command line that was entered,
/// * `shell# ` — something else that happened, such as text being copied,
///   or files being let go over the window.
struct Mirror {
    /// Whether the system takes such lines at all.
    on: bool,
    /// Output that has not been ended by a line break yet.
    line: String,
}

impl Mirror {
    fn new() -> Self {
        Self {
            on: env::is_test(),
            line: String::new(),
        }
    }

    /// Tells a line, or the beginning of a long one.
    fn tell(marker: &str, line: &str) {
        io::test_line(&format!("{marker} {}", &line[..line.floor_char_boundary(MAX_TOLD)]));
    }

    fn output(&mut self, text: &str) {
        if !self.on {
            return;
        }
        for ch in text.chars() {
            if ch == '\n' {
                Self::tell("shell|", &self.line);
                self.line.clear();
            } else if !ch.is_control() && self.line.len() < MAX_TOLD {
                self.line.push(ch);
            }
        }
    }

    fn prompt(&mut self, prompt: &str) {
        if self.on {
            // A question can stand in the line in which it is answered.
            if !self.line.is_empty() {
                self.output("\n");
            }
            Self::tell("shell?", prompt);
        }
    }

    fn entered(&mut self, line: &str) {
        if self.on {
            Self::tell("shell!", line);
        }
    }

    fn copied(&mut self, text: &str) {
        if self.on {
            // No more of it than is told: it can be all that was shown.
            let shown: String = text.chars().take(MAX_TOLD).map(|ch| if ch == '\n' { '|' } else { ch }).collect();
            Self::tell("shell# copied:", &shown);
        }
    }

    fn dropped(&mut self, written: &str) {
        if self.on {
            Self::tell("shell# let go here:", written);
        }
    }
}

/// One running command prompt: what the shell sees of the system.
struct Session {
    terminal: Terminal,
    mirror: Mirror,
    /// The left mouse button is held and draws a selection.
    selecting: bool,
    /// Whether what is shown is also handed to the program that has started
    /// this one.
    hands_on: bool,
    /// The window was to be closed while a command waited for a line.
    closing: bool,
    /// Whether what is carried over the window is files, whose paths the
    /// prompt takes: asked once, when they come. `None` while nothing is
    /// carried over it.
    takes: Option<bool>,
    /// Ctrl+C was pressed while a line was typed for a program.
    cancelled: bool,
    /// The programs that were started and are not over yet.
    programs: Programs,
    /// A line is typed for the prompt or for a command, and output that comes
    /// takes its place until the next line begins.
    is_typing: bool,
    /// What stood in front of that line when output has taken its place.
    in_front: Option<String>,
    /// What the next start was asked for before a command asked for something else. `None`
    /// if none has.
    next_before: Option<Option<NextStart>>,
}

/// An error of the network as the commands tell them apart.
fn net_error(error: Error) -> NetError {
    match error {
        Error::NoNetwork => NetError::NoNetwork,
        Error::NameNotKnown => NetError::NameNotKnown,
        Error::NoNameServer => NetError::NoNameServer,
        Error::TimedOut => NetError::TimedOut,
        Error::Refused => NetError::Refused,
        Error::ConnectionClosed | Error::NotConnected | Error::NoSuchSocket => NetError::Closed,
        Error::Interrupted => NetError::Interrupted,
        // It is not about the address: somebody has to be asked first.
        refused if rights::needs_administrator(refused) => NetError::Other(registry_words(refused)),
        Error::NotAllowed => NetError::NotAllowed,
        other => NetError::Other(words(&other)),
    }
}

/// The paths of files, or other words, as they are written at the prompt: one after the
/// other with a blank between, and in quotes where that is needed for the
/// command to take one as one word.
fn written(paths: &[String]) -> String {
    let words: Vec<String> = paths.iter().map(|path| typed_path(path)).collect();
    words.join(" ")
}

/// What an error says, in the language of the user.
fn words(error: &dyn Say) -> String {
    format!("{}", shown(error))
}

/// The words of the registry for a call that the system refused.
fn registry_words(error: Error) -> String {
    match error {
        Error::BranchFull => words(&duffos_registry::Error::BranchFull),
        // What is behind some words: why something is not allowed.
        other => words(&duffos_sdk::fs::describe(other)),
    }
}

/// Whether the registry itself refused: the key or the value is wrong, or
/// there is no room. Every other error is one of the disk, and says that
/// the change was made and could not be written down.
fn registry_refused(error: Error) -> bool {
    matches!(
        error,
        Error::BadKey | Error::BadValue | Error::BranchFull | Error::NotAllowed | Error::BadText | Error::BadArgument
    )
}

impl Env for Session {
    fn print(&mut self, text: &str) {
        if self.terminal.window().is_none() {
            // What has another place goes there. This is about a program that nobody waits for.
            let _ = io::stderr().write_all(text.as_bytes());
            return;
        }
        if self.is_typing && self.in_front.is_none() {
            self.in_front = Some(self.terminal.take_line());
        }
        self.terminal.write(text);
        self.terminal.render_if_due();
        self.mirror.output(text);
        if self.hands_on {
            io::print(text);
        }
    }

    fn clear_screen(&mut self) {
        self.terminal.clear();
    }

    fn interrupted(&mut self) -> bool {
        // Commands ask this regularly while they work, which makes it the
        // place to keep the window up to date.
        self.terminal.render_if_due();
        // That the window is to be closed is only heard once, and it holds
        // for everything that would still run.
        let is_told = core::mem::take(&mut self.cancelled) || self.closing;
        // What is typed for a program goes to its line, and Ctrl+C can copy a text there.
        let is_typing = self.programs.typing.as_ref().is_some_and(|typing| typing.is_wanted);
        is_told || !is_typing && self.terminal.window().is_some_and(|window| window.take_interrupt())
    }

    fn kernel_log(&mut self) -> String {
        system::log().unwrap_or_else(|error| tf!("The log of the kernel cannot be read: {error}", error = words(&error)) + "\n")
    }

    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        fs::list(path)
    }

    fn list_readable(&mut self, path: &str) -> Result<Listing, FsError> {
        fs::list_readable(path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        fs::metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        fs::read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        fs::write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        fs::create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        fs::remove(path)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        fs::replace(from, to)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        fs::rename(from, to)
    }

    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        fs::sync(path)
    }

    fn access(&mut self, path: &str) -> Result<Access, FsError> {
        fs::access(path)
    }

    fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
        fs::set_access(path, owner, mode).map(drop)
    }

    fn users(&mut self) -> Vec<(u32, String)> {
        duffos_sdk::users::names()
    }

    fn volumes(&mut self) -> Result<Vec<Volume>, FsError> {
        let volumes = volumes::list().map_err(fs::error)?;
        Ok(volumes
            .into_iter()
            .map(|volume| Volume {
                id: volume.id,
                name: volume.name,
                path: volume.path,
                content: volume.content,
                total_bytes: volume.total_bytes,
                free_bytes: volume.free_bytes,
                is_removable: volume.is_removable,
                is_read_only: volume.is_read_only,
                is_damaged: volume.is_damaged,
                is_write_protected: volume.is_write_protected,
                is_system: volume.is_system,
                progress: volume.progress,
            })
            .collect())
    }

    fn open_volume(&mut self, id: u32) -> Result<(), FsError> {
        // Whoever leaves the question about the password leaves the volume locked.
        volumes::open(id).map_err(|error| if error == Error::Cancelled { FsError::Locked } else { fs::error(error) })
    }

    fn who_is_using_it(&mut self) -> Option<String> {
        Some(duffos_sdk::fs::error_detail()).filter(|name| !name.is_empty())
    }

    fn eject_volume(&mut self, id: u32) -> Result<(), FsError> {
        volumes::eject(id).map_err(fs::error)
    }

    fn check_volume(&mut self, id: u32, repair: bool) -> Result<(), FsError> {
        let begin = if repair { volumes::repair } else { volumes::check };
        begin(id).map_err(fs::error)
    }

    fn volume_report(&mut self, id: u32) -> Result<String, FsError> {
        volumes::report(id).map_err(fs::error)
    }

    fn open_notepad(&mut self, path: Option<&str>) -> Result<(), String> {
        let arguments: Vec<&str> = path.into_iter().collect();
        process::spawn_detached(NOTEPAD, &arguments)
            .map(|_| ())
            .map_err(process::describe)
    }

    fn pipe(&mut self) -> Result<Ends, String> {
        let (reader, writer) = duffos_sdk::stream::pipe().map_err(process::describe)?;
        Ok((Open::Reads(reader).shared(), Open::Writes(writer).shared()))
    }

    fn open_to_read(&mut self, path: &str, place: u64) -> Result<Rc<dyn Stream>, FsError> {
        let file = File::open(path).map_err(fs::error)?;
        file.seek(Seek::Start(place)).map_err(fs::error)?;
        Ok(Open::File(file).shared())
    }

    fn open_to_add(&mut self, path: &str) -> Result<Rc<dyn Stream>, FsError> {
        Options::new().append().open(path).map(|file| Open::File(file).shared()).map_err(fs::error)
    }

    fn start(&mut self, program: &Start<'_>) -> Result<Started, String> {
        self.programs.start(program)
    }

    fn how_it_ended(&mut self, program: u32) -> Option<ProgramEnd> {
        let end = self.programs.how_it_ended(program);
        if end.is_some() && self.programs.typing.as_ref().is_some_and(|typing| typing.program == program) {
            self.stop_typing();
        }
        end
    }

    fn end(&mut self, program: u32) {
        self.programs.end(program);
        // It may still want to read, and there is no use in typing anything for it.
        if self.programs.typing.as_ref().is_some_and(|typing| typing.program == program) {
            self.stop_typing();
        }
    }

    fn wait(&mut self, things: &mut [Awaited], waits: bool) -> Woken {
        // Before anybody waits, what was written last is shown.
        let mut seen = self.look_at(things, 0);
        if waits && !seen.is_anything {
            self.terminal.render();
            seen = self.look_at(things, PROGRAM_WAIT_MS);
        }
        if seen.does_not_read {
            self.stop_typing();
        } else if seen.has_events {
            return self.type_for_program();
        } else if seen.is_asked {
            // The question before the answer.
            let shows = |thing: &Awaited| matches!(&thing.what, Await::Read(stream) if stream.id() == seen.program);
            if !things.iter().any(|thing| thing.happened && shows(thing))
                && let Some(typing) = &mut self.programs.typing
            {
                typing.is_wanted = true;
                self.terminal.set_input("", 0);
                self.mirror.prompt("");
            }
        }
        Woken::Up
    }

    fn memory_limit(&mut self) -> usize {
        mem::info().limit as usize
    }

    fn program_number(&mut self) -> u32 {
        env::program()
    }

    fn read_line(&mut self, jobs: &Jobs) -> Option<String> {
        if self.closing {
            return None;
        }
        if self.terminal.window().is_none() {
            // Nobody can answer the question, which is a no. It stands in a line of its own.
            self.print("\n");
            return Some(String::new());
        }
        // What is typed here is no command, so it is not among those that
        // the arrow keys bring back.
        match self.line(&mut LineEditor::new(), "", jobs) {
            Line::Entered(line) => Some(line),
            Line::Cancelled(_) => {
                // The shell says what has happened.
                self.terminal.end_input();
                None
            }
            Line::End => {
                self.closing = true;
                None
            }
        }
    }

    fn clock(&mut self) -> Option<Timestamp> {
        time::now().map(|_| fs::clock())
    }

    fn utc(&mut self) -> Option<u64> {
        time::utc()
    }

    fn installed(&mut self) -> Vec<Installed> {
        packages::installed()
    }

    fn kept_by(&mut self, program: &Installed) -> Option<String> {
        packages::kept_by(&program.id).map(|(folder, ..)| folder)
    }

    fn uninstall(&mut self, program: &Installed, deletes_files: bool) -> Result<(), String> {
        // Its folder and the line in the Menu are everybody's.
        let wish = said!("Uninstall {name} {version}", name = Name(&program.name), version = Plain(&program.version));
        self.ask_administrator(&wish)?;
        // What could not be removed yet is in the log, and goes at the next start.
        let kept = if deletes_files { Kept::Delete } else { Kept::Stay };
        let gone = installed::take_off(program, kept, "Command Prompt").map_err(|error| words(&error))?;
        gone.kept.map_or(Ok(()), |why| Err(words(&why)))
    }

    fn registry_list(&mut self, key: &str) -> Result<Vec<(String, String)>, String> {
        key::normalize_prefix(key).map_err(|error| words(&error))?;
        let entries = registry::list(key).map_err(registry_words)?;
        Ok(entries.into_iter().map(|(key, value)| (key, format!("{value}"))).collect())
    }

    fn registry_set(&mut self, key: &str, value: &str) -> Result<(), String> {
        // What is wrong with the key or the value is said in the words of
        // the registry, which a code from the system does not carry.
        let value = Value::parse(value).map_err(|error| words(&error))?;
        let whole = key::normalize(key).map_err(|error| words(&error))?;
        key::place(&whole).map_err(|error| words(&error))?;
        value.check().map_err(|error| words(&error))?;
        // The prompt is the system's own: it may change every key.
        match registry::write(key, &value) {
            Ok(_) => Ok(()),
            Err(error) if registry_refused(error) => Err(registry_words(error)),
            Err(error) => Err(tf!(
                "it is in use, but could not be written to the disk ({reason})",
                reason = words(&fs::error(error))
            )),
        }
    }

    fn registry_remove(&mut self, key: &str) -> Result<bool, String> {
        let whole = key::normalize(key).map_err(|error| words(&error))?;
        key::place(&whole).map_err(|error| words(&error))?;
        match registry::remove(key) {
            Ok(removed) => Ok(removed),
            Err(error) if registry_refused(error) => Err(registry_words(error)),
            Err(error) => Err(tf!(
                "it is gone, but that could not be written to the disk ({reason})",
                reason = words(&fs::error(error))
            )),
        }
    }

    fn as_administrator(&mut self) -> Result<(), String> {
        self.ask_administrator(&Word(t!("The commands that are typed into this window")))
    }

    // The network. A call that waits ends by itself when Ctrl+C is
    // pressed in the window; the key stays among the events, where
    // `interrupted` finds it.

    fn net_status(&mut self) -> Status {
        net::status()
    }

    fn net_status6(&mut self) -> Status6 {
        net::status6()
    }

    fn net_renew(&mut self) -> Result<(), NetError> {
        net::renew().map_err(net_error)
    }

    fn net_release(&mut self) -> Result<(), NetError> {
        net::release().map_err(net_error)
    }

    fn net_resolve(&mut self, name: &str, timeout_ms: u64) -> Result<Vec<IpAddress>, NetError> {
        net::resolve_all(name, 0, timeout_ms).map_err(net_error)
    }

    fn net_ping(&mut self, address: IpAddress, number: u16, timeout_ms: u64) -> Result<Pong, NetError> {
        net::ping(address, number, timeout_ms).map_err(net_error)
    }

    fn net_neighbours(&mut self) -> Vec<Neighbour> {
        net::neighbours()
    }

    fn net_sockets(&mut self) -> Result<Vec<SocketInfo>, NetError> {
        net::sockets().map_err(net_error)
    }

    fn firewall_programs(&mut self) -> Result<Vec<Traffic>, NetError> {
        firewall::programs().map_err(net_error)
    }

    fn firewall_connections(&mut self) -> Result<Vec<Connection>, NetError> {
        firewall::connections().map_err(net_error)
    }

    fn firewall_kept_out(&mut self) -> Result<Vec<KeptOut>, NetError> {
        firewall::kept_out().map_err(net_error)
    }

    fn firewall_networks(&mut self) -> Result<Vec<Here>, NetError> {
        firewall::networks().map_err(net_error)
    }

    fn firewall_forget(&mut self) -> Result<(), NetError> {
        firewall::forget_kept_out().map_err(net_error)
    }

    fn firewall_end(&mut self, connection: u64) -> Result<bool, NetError> {
        match firewall::end(connection) {
            Ok(()) => Ok(true),
            Err(Error::NotFound) => Ok(false),
            Err(error) => Err(net_error(error)),
        }
    }

    fn power(&mut self) -> (power::Status, Vec<power::Battery>) {
        // What nobody can read now is as it was when it was read last.
        let _ = power::read_now();
        (power::status(), power::batteries())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<(), String> {
        power::set_brightness(percent).map_err(|error| words(&error))
    }

    fn ask_next_start(&mut self, next: NextStart) -> Result<(), String> {
        let before = boot::info().ok().and_then(|info| info.next);
        boot::set_next_start(Some(next)).map_err(|failure| words(&failure))?;
        self.next_before = Some(before);
        Ok(())
    }

    fn wait_ms(&mut self, milliseconds: u64) {
        let _ = time::sleep_ms(milliseconds);
        self.terminal.render_if_due();
    }

    fn now_ms(&mut self) -> u64 {
        time::uptime_ms()
    }
}

/// What the user did at the prompt, as far as the line editor is not the
/// one to deal with it.
enum Typed {
    /// A key for the line editor.
    Key(KeyEvent),
    /// Text from the clipboard for the line.
    Paste(String),
    /// Nothing for the line.
    Nothing,
    /// The program has to end.
    End,
}

/// What has happened of something that was waited for.
struct Mark {
    can_read: bool,
    is_asked: bool,
    has_ended: bool,
}

/// What was seen beside the things that the shell waits for.
#[derive(Default)]
struct Seen {
    /// Something has happened, of these or of those.
    is_anything: bool,
    /// The program that reads what is typed, as something that can be waited for.
    program: (u32, u32),
    /// It wants to read.
    is_asked: bool,
    /// It does not read any more.
    does_not_read: bool,
    /// Something is typed for it.
    has_events: bool,
}

/// How the typing of a line came to its end.
enum Line {
    /// With Enter.
    Entered(String),
    /// With Ctrl+C. The text is what stands there; the line is still open.
    Cancelled(String),
    /// The program has to end.
    End,
}

impl Session {
    fn new(window: Option<Rc<Window>>, hands_on: bool) -> Self {
        Self {
            terminal: Terminal::new(window),
            mirror: Mirror::new(),
            selecting: false,
            hands_on,
            closing: false,
            cancelled: false,
            takes: None,
            programs: Programs::default(),
            is_typing: false,
            in_front: None,
            next_before: None,
        }
    }

    /// Has an administrator asked for what a command wants to do. The error is a sentence that
    /// says why not.
    fn ask_administrator(&mut self, reason: &dyn Say) -> Result<(), String> {
        // The question comes from the system, over the window, which shows until it is answered
        // what was typed.
        self.terminal.render();
        match rights::as_administrator(reason) {
            Ok(()) => Ok(()),
            Err(Error::Cancelled) => Err(tr("no administrator has allowed it").into()),
            Err(error) => Err(words(&error)),
        }
    }

    /// Shows the prompt and lets the user type a line. The programs in the
    /// background go on meanwhile.
    fn line(&mut self, editor: &mut LineEditor, prompt: &str, jobs: &Jobs) -> Line {
        let Some(window) = self.terminal.window().cloned() else {
            return Line::End;
        };
        self.terminal.write(prompt);
        self.terminal.set_input(&editor.text(), editor.cursor());
        self.mirror.prompt(prompt);
        loop {
            let Some(event) = self.next_event(&window, jobs) else {
                // What stood here is above now, and the line goes on below.
                if let Some(in_front) = self.in_front.take() {
                    self.terminal.write(&in_front);
                    self.terminal.set_input(&editor.text(), editor.cursor());
                    self.mirror.prompt(&in_front);
                }
                continue;
            };
            let edit = match self.at_the_prompt(&window, event) {
                Typed::End => {
                    self.terminal.end_input();
                    return Line::End;
                }
                Typed::Nothing => continue,
                Typed::Paste(text) => editor.insert(&text),
                Typed::Key(key) => editor.handle(&key),
            };
            match edit {
                Edit::Nothing => {}
                Edit::Changed => self.terminal.set_input(&editor.text(), editor.cursor()),
                Edit::Submitted(line) => {
                    self.terminal.end_input();
                    self.mirror.entered(&line);
                    return Line::Entered(line);
                }
                Edit::Cancelled(text) => return Line::Cancelled(text),
            }
        }
    }

    /// Shows the prompt with a line that nobody has to type.
    fn entered(&mut self, editor: &mut LineEditor, prompt: &str, line: String) -> Line {
        editor.remember(&line);
        self.terminal.write(prompt);
        self.mirror.prompt(prompt);
        self.terminal.write(&line);
        self.terminal.write("\n");
        self.mirror.entered(&line);
        Line::Entered(line)
    }

    /// Waits for the next event while a line is typed, or something else that the user does. `None`: some
    /// of the programs in the background got what they were waiting for.
    fn next_event(&mut self, window: &Window, jobs: &Jobs) -> Option<WindowEvent> {
        self.terminal.render();
        if let Some(event) = window.next_event_timeout(0) {
            return Some(event);
        }
        let mut things = jobs.awaited();
        if things.is_empty() {
            return Some(window.next_event());
        }
        if !wait_for(&mut things, &[Wait::to_read(window)], FOREVER).1[0].can_read {
            self.is_typing = true;
            jobs.go_on(&things, self);
            self.is_typing = false;
        }
        None
    }

    /// Waits until one of these things has happened, or something about the line that is typed for a program.
    fn look_at(&self, things: &mut [Awaited], timeout_ms: u64) -> Seen {
        let Some((typing, input)) = self.programs.typing.as_ref().and_then(|typing| Some((typing, typing.input.as_ref()?))) else {
            return Seen { is_anything: wait_for(things, &[], timeout_ms).0, ..Seen::default() };
        };
        let program = (duffos_sdk::abi::poll::PROGRAM, typing.program);
        let Some(window) = self.terminal.window().filter(|_| typing.is_wanted) else {
            // What is typed while the program does not read is not looked at here: it is for the prompt.
            let (is_anything, more) = wait_for(things, &[Wait::to_be_asked(input)], timeout_ms);
            return Seen { is_anything, program, is_asked: more[0].is_asked, does_not_read: more[0].has_ended, has_events: false };
        };
        let (is_anything, more) = wait_for(things, &[Wait::for_the_end(input), Wait::to_read(&**window)], timeout_ms);
        Seen { is_anything, program, is_asked: false, does_not_read: more[0].has_ended, has_events: more[1].can_read }
    }

    /// Nothing more can be typed for the program that reads it: it is over, or does not read any more. What
    /// was not entered is gone.
    fn stop_typing(&mut self) {
        if let Some(typing) = self.programs.typing.take()
            && typing.is_wanted
        {
            self.terminal.drop_input();
        }
    }

    /// Takes what is typed for the program that reads it. Only one line: whether there is to be another one is
    /// for the program to say.
    fn type_for_program(&mut self) -> Woken {
        let Some(window) = self.terminal.window().cloned() else {
            return Woken::Up;
        };
        while let Some(event) = window.next_event_timeout(0) {
            let typed = self.at_the_prompt(&window, event);
            let Some(typing) = &mut self.programs.typing else {
                break;
            };
            let editor = &mut typing.editor;
            let edit = match typed {
                Typed::End => {
                    self.closing = true;
                    break;
                }
                Typed::Nothing => continue,
                Typed::Paste(text) => editor.insert(&text),
                Typed::Key(key) if key.pressed && key.is_ctrl('d') => {
                    // What stands there goes as well: it is the last line, which nobody has ended.
                    let text = editor.text();
                    if let Some(input) = typing.input.take() {
                        let _ = input.write_timeout(text.as_bytes(), 0);
                    }
                    typing.is_wanted = false;
                    self.end_typing(&text, "^D");
                    return Woken::Typed;
                }
                Typed::Key(key) => editor.handle(&key),
            };
            match edit {
                Edit::Nothing => {}
                Edit::Changed => self.terminal.set_input(&editor.text(), editor.cursor()),
                Edit::Submitted(line) => {
                    typing.is_wanted = false;
                    if let Some(input) = &typing.input {
                        // It asks because nothing was there, so there is room and no reason to wait. If
                        // it does not read any more, that is what is found next.
                        let _ = input.write_timeout(format!("{line}\n").as_bytes(), 0);
                    }
                    self.terminal.end_input();
                    self.mirror.entered(&line);
                    return Woken::Typed;
                }
                Edit::Cancelled(_) => {
                    // The shell says what has happened, and ends the program.
                    typing.is_wanted = false;
                    self.cancelled = true;
                    self.terminal.end_input();
                    return Woken::Typed;
                }
            }
        }
        Woken::Up
    }

    /// Ends the line that was being typed after a key that does that, and shows it: `^C`, `^D`.
    fn end_typing(&mut self, text: &str, key: &str) {
        let shown = format!("{text}{key}");
        self.terminal.set_input(&shown, shown.chars().count());
        self.terminal.end_input();
        self.mirror.entered(key);
    }

    /// Deals with something that happened to the window while the prompt
    /// is shown: scrolling, selecting text with the mouse, the menu of the
    /// right mouse button, copying and pasting.
    fn at_the_prompt(&mut self, window: &Window, event: WindowEvent) -> Typed {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return Typed::End,
            WindowEvent::Wheel { delta, .. } => {
                // The wheel counts towards the end of the text, the
                // terminal counts back from it.
                self.terminal.scroll_by((delta as isize).saturating_mul(-WHEEL_ROWS));
            }
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => {
                self.selecting = true;
                self.terminal.press(x, y, clicks, modifiers.shift);
            }
            WindowEvent::MouseMove { x, y } if self.selecting => self.terminal.drag(x, y),
            WindowEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => self.selecting = false,
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Right,
                ..
            } => {
                let items = alloc::vec![
                    MenuItem::new(MENU_COPY, tr("Copy"))
                        .shortcut("Ctrl+C")
                        .enabled(self.terminal.has_selection()),
                    MenuItem::new(MENU_PASTE, tr("Paste"))
                        .shortcut("Ctrl+V")
                        .enabled(clipboard::has_text()),
                    MenuItem::separator(),
                    MenuItem::new(MENU_SELECT_ALL, tr("Select all")),
                ];
                window.popup_menu(x, y, items);
            }
            // Files that are carried over the window: letting go of them
            // writes their paths where the cursor is. This is only heard at
            // the prompt, so a command that runs takes nothing.
            WindowEvent::DragOver { .. } => {
                let takes = *self.takes.get_or_insert_with(|| matches!(drag::carried(), Some(Carried::Files(_))));
                window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
            }
            WindowEvent::DragLeave | WindowEvent::DragEnd { .. } => self.takes = None,
            WindowEvent::Drop { .. } => {
                self.takes = None;
                if let Some(Carried::Files(paths)) = drag::carried() {
                    let written = written(&paths);
                    self.mirror.dropped(&written);
                    self.terminal.clear_selection();
                    return Typed::Paste(written);
                }
            }
            WindowEvent::Menu(Some(MENU_COPY)) => self.copy_selection(),
            WindowEvent::Menu(Some(MENU_PASTE)) => return self.paste(),
            WindowEvent::Menu(Some(MENU_SELECT_ALL)) => self.terminal.select_all(),
            WindowEvent::Key(key) if key.pressed => {
                let letter = |letter: char| key.modifiers.ctrl && !key.modifiers.alt && key.key == Key::Character(letter);
                match key.key {
                    Key::PageUp => self.terminal.scroll_pages(1),
                    Key::PageDown => self.terminal.scroll_pages(-1),
                    // With text selected, Ctrl+C copies it; without, it
                    // throws the typed line away, as it always did.
                    _ if letter('c') && (self.terminal.has_selection() || key.modifiers.shift) => {
                        self.copy_selection();
                    }
                    _ if letter('v') => return self.paste(),
                    _ => {
                        // Typing takes the selection away.
                        if key.character.is_some() || key.key == Key::Enter {
                            self.terminal.clear_selection();
                        }
                        return Typed::Key(key);
                    }
                }
            }
            _ => {}
        }
        Typed::Nothing
    }

    /// Puts the selected text on the clipboard.
    fn copy_selection(&mut self) {
        if let Some(text) = self.terminal.selected_text()
            && clipboard::set_text(&text)
        {
            self.mirror.copied(&text);
        }
        self.terminal.clear_selection();
    }

    /// The text of the clipboard, for the line being typed.
    fn paste(&mut self) -> Typed {
        self.terminal.clear_selection();
        match clipboard::text() {
            Some(text) => Typed::Paste(text),
            None => Typed::Nothing,
        }
    }

    /// Does what a command line has asked for beyond itself. Returns the
    /// code this program is to end with, if it is.
    fn after(&mut self, outcome: Outcome) -> Option<i32> {
        let asked = match outcome {
            Outcome::Continue => return self.closing.then_some(0),
            Outcome::Exit(code) => return Some(code),
            Outcome::Reboot => system::restart(),
            Outcome::Shutdown => system::power_off(),
        };
        let next_before = self.next_before.take();
        if let Err(error) = asked {
            self.print(&(tf!("The system did not take the request: {error}.", error = words(&error)) + "\n"));
            self.ask_as_before(next_before);
            return None;
        }
        // The rest is up to the shutdown sequence, which ends this program
        // like every other one, unless the user calls it off because of
        // work that is not saved.
        if self.wait_for_close() {
            self.closing = true;
            return Some(0);
        }
        self.print(tr("The shutdown was called off."));
        self.print("\n");
        self.ask_as_before(next_before);
        None
    }

    /// The computer is not restarted after all: what the command has asked the next start for
    /// was meant for now, and not for whenever that comes.
    fn ask_as_before(&mut self, before: Option<Option<NextStart>>) {
        if let Some(before) = before
            && let Err(failure) = boot::set_next_start(before)
        {
            self.print(&(tf!("The next start still does what it was asked for: {reason}.", reason = words(&failure)) + "\n"));
        }
    }

    /// The script `name` has ended with this code. What it wrote stays in
    /// the window until the user has seen it: a script can be started from
    /// other places than a prompt. What it has started in the background goes on.
    fn stay(&mut self, name: &str, code: i32, jobs: &Jobs) {
        let Some(window) = self.terminal.window().cloned() else {
            return;
        };
        let ended = match code {
            0 => tf!("\"{name}\" is over.", name = name),
            code => tf!("\"{name}\" has ended with code {code}.", name = name, code = code),
        };
        // This is for the window only, and nothing the script has written.
        self.hands_on = false;
        self.print(&format!("\n{ended} {}\n", tr("Press Enter to close the window.")));
        loop {
            let Some(event) = self.next_event(&window, jobs) else {
                self.in_front = None;
                continue;
            };
            match self.at_the_prompt(&window, event) {
                Typed::End => return,
                Typed::Key(key) if matches!(key.key, Key::Enter | Key::Escape) => return,
                _ => {}
            }
        }
    }

    /// After a shutdown was asked for: waits until the program is told to
    /// end. Returns `false` if the shutdown was called off instead.
    fn wait_for_close(&mut self) -> bool {
        self.terminal.render();
        loop {
            let event = match self.terminal.window() {
                Some(window) => window.next_event_timeout(SHUTDOWN_WAIT_MS),
                // The system ends this program when its turn comes.
                None => time::sleep_ms(SHUTDOWN_WAIT_MS).err().map(|_| WindowEvent::Close),
            };
            match event {
                Some(WindowEvent::Close | WindowEvent::CloseRequest) => return true,
                _ if !system::is_shutting_down() => return false,
                _ => self.terminal.render(),
            }
        }
    }
}

/// Waits until one of these things has happened, or one of the others, and marks them. Answers whether any
/// has, and what has happened of the others.
fn wait_for<const OTHERS: usize>(things: &mut [Awaited], others: &[Wait<'_>; OTHERS], timeout_ms: u64) -> (bool, [Mark; OTHERS]) {
    let known: Vec<Known> = things.iter().map(|thing| Known::of(&thing.what)).collect();
    let waits = things.iter().zip(&known).map(|(thing, known)| match thing.what {
        Await::Read(_) => Wait::to_read(known),
        Await::Write(_) => Wait::to_write(known),
        Await::Question(_) => Wait::to_be_asked(known),
        Await::End(_) => Wait::for_the_end(known),
    });
    let mut waits: Vec<Wait<'_>> = waits.chain(others.iter().copied()).collect();
    let result = poll::wait(&mut waits, timeout_ms);
    if result.is_err() && timeout_ms > 0 {
        // Ctrl+C was pressed, which is found after this, or the window is to be closed. That stays so until
        // all programs are over, and nobody is to ask for that all the time.
        let _ = time::sleep_ms(INTERRUPTED_WAIT_MS);
    }
    for (thing, wait) in things.iter_mut().zip(&waits) {
        thing.happened = wait.has_happened();
    }
    let marks = core::array::from_fn(|place| {
        let wait = &waits[things.len() + place];
        Mark { can_read: wait.can_read(), is_asked: wait.is_asked(), has_ended: wait.has_ended() }
    });
    (result.is_ok_and(|count| count > 0), marks)
}

/// Where the program begins.
fn main() -> i32 {
    let window = Window::open();
    let arguments: Vec<String> = env::arguments().map(String::from).collect();
    match arguments.split_first() {
        Some((first, _)) if window.is_some() && types::ending(first) == types::PROGRAM => {
            prompt(Session::new(window, false), Shell::in_folder(&env::folder()), Some(written(&arguments)))
        }
        Some((first, rest)) if window.is_some() || first == COMMANDS => run(Session::new(window, true), first, rest),
        None if window.is_some() => prompt(Session::new(window, false), Shell::new(), None),
        _ => {
            println!("{}", tr("The Command Prompt shows itself in a window, and the system has given it none."));
            1
        }
    }
}

/// Hands the variables on that this program was started with.
fn take_environment(shell: &mut Shell) {
    let environment = env::environment();
    shell.take_variables(env::Arguments::new(&environment).filter_map(|variable| variable.split_once('=')));
}

/// Runs a command prompt until its window is closed, `exit` is entered or
/// the system shuts down. `first` is what it was opened for: it is there as if the user had entered it.
fn prompt(mut session: Session, mut shell: Shell, mut first: Option<String>) -> i32 {
    take_environment(&mut shell);
    let mut editor = LineEditor::new();
    session.print(&format!(
        "DuffOS {}\n{}\n\n",
        system::version(),
        tr("Type \"help\" for the list of commands.")
    ));
    let mut outcome = shell.begin(&mut session);
    loop {
        if let Some(code) = session.after(outcome) {
            return code;
        }
        let line = match first.take() {
            Some(line) => session.entered(&mut editor, &shell.prompt(), line),
            None => session.line(&mut editor, &shell.prompt(), &shell.jobs()),
        };
        outcome = match line {
            Line::Entered(line) if env::is_crash_test() && crash::command(&line, &mut session) => Outcome::Continue,
            Line::Entered(line) => shell.execute(&line, &mut session),
            Line::Cancelled(text) => {
                session.end_typing(&text, "^C");
                shell.cancel();
                Outcome::Continue
            }
            Line::End => return 0,
        };
    }
}

/// Runs the script `first`, or with `-c` the commands behind it, in the
/// folder this program was started in. Returns the code they end with.
fn run(mut session: Session, first: &str, rest: &[String]) -> i32 {
    let mut shell = Shell::in_folder(&env::folder());
    take_environment(&mut shell);
    let commands = first == COMMANDS;
    let outcome = if !commands {
        shell.run_script(first, rest, &mut session)
    } else if let Some((commands, rest)) = rest.split_first() {
        // Without a window they read and write what this program was given.
        let streams = session.terminal.window().is_none().then(Open::own);
        shell.run_commands(commands, rest, streams, &mut session)
    } else {
        session.print(&format!("prompt.app: {}\n", tr("missing commands after -c")));
        Outcome::Exit(WRONG_CALL)
    };
    let code = session.after(outcome).unwrap_or(0);
    if !commands && !session.closing {
        session.stay(first, code, &shell.jobs());
    }
    code
}
