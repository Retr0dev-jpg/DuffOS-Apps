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
//! this one; the code it ends with is theirs.
//!
//! `prompt.app <program>.app [argument]...` is a prompt at which this is entered already. That is how
//! a program that has no window and belongs in here (`prompt = yes` in its note) is opened from the Menu, the
//! desktop and the File Explorer. When it is over the prompt stays.
//!
//! A program that is started here reads what is typed for it, line by line. It
//! is only asked for when the program wants to read: then a line can be typed
//! as at the prompt, and Ctrl+D says that no more comes. Everything that is typed
//! while no program wants it waits for the prompt.

#![no_std]
#![no_main]

extern crate alloc;

mod crash;
mod disks;
mod firmware;
mod held;
mod memory;
mod mounts;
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
use duffos_sdk::files::{self as fs, Access, FsError, Metadata, Timestamp, WriteMode};
use duffos_sdk::gui::grid;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Name, Plain, Say, Word, said, shown, t, tf, tr};
use duffos_sdk::poll::{self, Wait};
use duffos_sdk::process::{self, Child, Command, Exit};
use duffos_sdk::programs::types;
use duffos_sdk::registry::{self, Value, key};
use duffos_sdk::net::{self, Ipv4, Neighbour, Pong, SocketInfo, Status};
use duffos_sdk::packages::{self, Installed};
use duffos_sdk::stream::{self, Writer};
use duffos_sdk::{Error, clipboard, env, io, mem, power, println, rights, system, time, volumes};
use duffos_shell::editor::{Edit, LineEditor};
use duffos_shell::net::NetError;
use duffos_shell::{Env, Outcome, ProgramEnd, ProgramRead, Shell, Volume, typed_path};
use files::installed;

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
/// How long it waits at a time for a program that was told to end.
const ENDING_WAIT_MS: u64 = 50;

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
    /// The program that was started at the prompt and is not over yet.
    program: Option<Running>,
    /// What the next start was asked for before a command asked for something else. `None`
    /// if none has.
    next_before: Option<Option<NextStart>>,
}

/// A program that was started at the prompt.
struct Running {
    child: Child,
    /// What it reads goes in here. `None` once nothing more comes, or it does not read any more.
    input: Option<Writer>,
    /// The line that is typed for it, and those that were before.
    editor: LineEditor,
    /// It wants to read, and somebody can type a line for it.
    is_typing: bool,
    is_told_to_end: bool,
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
        let is_typing = self.program.as_ref().is_some_and(|running| running.is_typing);
        is_told || !is_typing && self.terminal.window().take_interrupt()
    }

    fn kernel_log(&mut self) -> String {
        system::log().unwrap_or_else(|error| tf!("The log of the kernel cannot be read: {error}", error = words(&error)) + "\n")
    }

    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        fs::list(path)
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

    fn start_program(&mut self, path: &str, arguments: &[String], folder: &str) -> Result<(), String> {
        // The program starts in the folder that the prompt shows. If that is
        // gone, it starts where the last one did.
        let _ = env::set_folder(folder);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        // Everything typed so far was meant for the prompt; Ctrl+C from
        // here on is meant for the program.
        let (reader, writer) = stream::terminal().map_err(process::describe)?;
        let child = Command::new(path).args(&arguments).stdin(&reader).capture().start().map_err(process::describe)?;
        self.program = Some(Running {
            child,
            input: Some(writer),
            editor: LineEditor::new(),
            is_typing: false,
            is_told_to_end: false,
        });
        Ok(())
    }

    fn read_program(&mut self, buffer: &mut [u8]) -> ProgramRead {
        let Some(running) = &self.program else {
            return ProgramRead::Ended(ProgramEnd::Killed);
        };
        let mut wait_ms = ENDING_WAIT_MS;
        if !running.is_told_to_end {
            match self.wait_for_program() {
                Found::Output => wait_ms = 0,
                Found::Nothing => return ProgramRead::Nothing,
                Found::Typed => return ProgramRead::Typed,
            }
        }
        let read = self.program.as_ref().map_or(Ok(None), |running| running.child.read_output(buffer, wait_ms));
        match read {
            Ok(Some(0)) => {
                // A program that writes nothing leaves the window as it is.
                self.terminal.render_if_due();
                ProgramRead::Nothing
            }
            Ok(Some(count)) => ProgramRead::Bytes(count),
            // It is over, and everything it wrote has been read. The
            // answer to the wait comes when the memory of the program is
            // back: what is typed next finds the system as it was before.
            Ok(None) | Err(_) => {
                self.stop_typing();
                ProgramRead::Ended(match self.program.take().map(|running| running.child.wait()) {
                    Some(Ok(Exit::Exited(code))) => ProgramEnd::Exited(code),
                    Some(Ok(Exit::Faulted(reason))) => ProgramEnd::Faulted(reason),
                    _ => ProgramEnd::Killed,
                })
            }
        }
    }

    fn end_program(&mut self) {
        if let Some(running) = &mut self.program {
            running.is_told_to_end = true;
            let _ = running.child.kill();
        }
    }

    fn memory_limit(&mut self) -> usize {
        mem::info().limit as usize
    }

    fn program_number(&mut self) -> u32 {
        env::program()
    }

    fn read_line(&mut self) -> Option<String> {
        if self.closing {
            return None;
        }
        // What is typed here is no command, so it is not among those that
        // the arrow keys bring back.
        match self.line(&mut LineEditor::new(), "") {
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

    fn uninstall(&mut self, program: &Installed) -> Result<(), String> {
        // Its folder and the line in the Menu are everybody's.
        let wish = said!("Uninstall {name} {version}", name = Name(&program.name), version = Plain(&program.version));
        self.ask_administrator(&wish)?;
        // What could not be removed yet is in the log, and goes at the next start.
        installed::take_off(program, "Command Prompt").map(|_| ()).map_err(|error| words(&error))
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

    fn net_renew(&mut self) -> Result<(), NetError> {
        net::renew().map_err(net_error)
    }

    fn net_release(&mut self) -> Result<(), NetError> {
        net::release().map_err(net_error)
    }

    fn net_resolve(&mut self, name: &str, timeout_ms: u64) -> Result<Vec<Ipv4>, NetError> {
        net::resolve(name, timeout_ms).map_err(net_error)
    }

    fn net_ping(&mut self, address: Ipv4, number: u16, timeout_ms: u64) -> Result<Pong, NetError> {
        net::ping(address, number, timeout_ms).map_err(net_error)
    }

    fn net_neighbours(&mut self) -> Vec<Neighbour> {
        net::neighbours()
    }

    fn net_sockets(&mut self) -> Result<Vec<SocketInfo>, NetError> {
        net::sockets().map_err(net_error)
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

/// What ended the wait for a program.
enum Found {
    /// It has written something, or is over.
    Output,
    /// Nothing that the shell has to do with. It is to look whether Ctrl+C was pressed.
    Nothing,
    /// A line was typed for it.
    Typed,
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
    fn new(window: Rc<Window>, hands_on: bool) -> Self {
        Self {
            terminal: Terminal::new(window),
            mirror: Mirror::new(),
            selecting: false,
            hands_on,
            closing: false,
            cancelled: false,
            takes: None,
            program: None,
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

    /// Shows the prompt and lets the user type a line.
    fn line(&mut self, editor: &mut LineEditor, prompt: &str) -> Line {
        self.terminal.write(prompt);
        self.terminal.set_input(&editor.text(), editor.cursor());
        self.mirror.prompt(prompt);
        loop {
            self.terminal.render();
            let event = self.terminal.window().next_event();
            let edit = match self.at_the_prompt(event) {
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

    /// Waits until the program in front writes something, and lets the user type if it wants to read.
    fn wait_for_program(&mut self) -> Found {
        let Some(running) = &self.program else {
            return Found::Output;
        };
        let window = self.terminal.window().clone();
        let mut things = alloc::vec![Wait::to_read(&running.child)];
        if let Some(input) = &running.input {
            // What is typed while the program does not read is not looked at here: it is for the prompt.
            match running.is_typing {
                true => things.extend([Wait::for_the_end(input), Wait::to_read(&*window)]),
                false => things.push(Wait::to_be_asked(input)),
            }
        }
        // Before anybody waits, what was written last is shown.
        let happened = match poll::wait(&mut things, 0) {
            Ok(0) => {
                self.terminal.render();
                poll::wait(&mut things, PROGRAM_WAIT_MS)
            }
            happened => happened,
        };
        let has_output = things[0].can_read();
        let (is_asked, does_not_read) = things.get(1).map_or((false, false), |input| (input.is_asked(), input.has_ended()));
        let has_events = things.get(2).is_some_and(Wait::can_read);
        drop(things);
        if happened.is_err() {
            return Found::Nothing;
        }
        // Whoever types is heard, however much the program writes meanwhile.
        if has_events && !does_not_read {
            let found = self.type_for_program(&window);
            if !(has_output && matches!(found, Found::Nothing)) {
                return found;
            }
        }
        // The question before the answer.
        if has_output {
            return Found::Output;
        }
        if does_not_read {
            self.stop_typing();
        } else if is_asked && let Some(running) = &mut self.program {
            running.is_typing = true;
            self.terminal.set_input("", 0);
            self.mirror.prompt("");
        }
        Found::Nothing
    }

    /// Nothing more can be typed for the program in front: it is over, or does not read any more. What
    /// was not entered is gone.
    fn stop_typing(&mut self) {
        if let Some(running) = &mut self.program {
            running.input = None;
            if core::mem::take(&mut running.is_typing) {
                self.terminal.drop_input();
            }
        }
    }

    /// Takes what was typed for the program in front. Only one line: whether there is to be another one is
    /// for the program to say.
    fn type_for_program(&mut self, window: &Window) -> Found {
        while let Some(event) = window.next_event_timeout(0) {
            let typed = self.at_the_prompt(event);
            let Some(running) = &mut self.program else {
                break;
            };
            let editor = &mut running.editor;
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
                    if let Some(input) = running.input.take() {
                        let _ = input.write_timeout(text.as_bytes(), 0);
                    }
                    running.is_typing = false;
                    self.end_typing(&text, "^D");
                    return Found::Typed;
                }
                Typed::Key(key) => editor.handle(&key),
            };
            match edit {
                Edit::Nothing => {}
                Edit::Changed => self.terminal.set_input(&editor.text(), editor.cursor()),
                Edit::Submitted(line) => {
                    running.is_typing = false;
                    if let Some(input) = &running.input {
                        // It asks because nothing was there, so there is room and no reason to wait. If
                        // it does not read any more, that is what is found next.
                        let _ = input.write_timeout(format!("{line}\n").as_bytes(), 0);
                    }
                    self.terminal.end_input();
                    self.mirror.entered(&line);
                    return Found::Typed;
                }
                Edit::Cancelled(_) => {
                    // The shell says what has happened, and ends the program.
                    running.is_typing = false;
                    self.cancelled = true;
                    self.terminal.end_input();
                    return Found::Typed;
                }
            }
        }
        Found::Nothing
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
    fn at_the_prompt(&mut self, event: WindowEvent) -> Typed {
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
                self.terminal.window().popup_menu(x, y, items);
            }
            // Files that are carried over the window: letting go of them
            // writes their paths where the cursor is. This is only heard at
            // the prompt, so a command that runs takes nothing.
            WindowEvent::DragOver { .. } => {
                let takes = *self.takes.get_or_insert_with(|| matches!(drag::carried(), Some(Carried::Files(_))));
                self.terminal.window().answer_drop(if takes { Effect::Use } else { Effect::Nothing });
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
    /// other places than a prompt.
    fn stay(&mut self, name: &str, code: i32) {
        let ended = match code {
            0 => tf!("\"{name}\" is over.", name = name),
            code => tf!("\"{name}\" has ended with code {code}.", name = name, code = code),
        };
        // This is for the window only, and nothing the script has written.
        self.hands_on = false;
        self.print(&format!("\n{ended} {}\n", tr("Press Enter to close the window.")));
        loop {
            self.terminal.render();
            let event = self.terminal.window().next_event();
            match self.at_the_prompt(event) {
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
            match self.terminal.window().next_event_timeout(100) {
                Some(WindowEvent::Close | WindowEvent::CloseRequest) => return true,
                _ if !system::is_shutting_down() => return false,
                _ => self.terminal.render(),
            }
        }
    }
}

/// Where the program begins.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("The Command Prompt shows itself in a window, and the system has given it none."));
        return 1;
    };
    let arguments: Vec<String> = env::arguments().map(String::from).collect();
    match arguments.split_first() {
        None => prompt(Session::new(window, false), Shell::new(), None),
        Some((first, _)) if types::ending(first) == types::PROGRAM => {
            prompt(Session::new(window, false), Shell::in_folder(&env::folder()), Some(written(&arguments)))
        }
        Some((first, rest)) => run(Session::new(window, true), first, rest),
    }
}

/// Runs a command prompt until its window is closed, `exit` is entered or
/// the system shuts down. `first` is what it was opened for: it is there as if the user had entered it.
fn prompt(mut session: Session, mut shell: Shell, mut first: Option<String>) -> i32 {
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
            None => session.line(&mut editor, &shell.prompt()),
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
    let commands = first == COMMANDS;
    let outcome = if !commands {
        shell.run_script(first, rest, &mut session)
    } else if let Some((commands, rest)) = rest.split_first() {
        shell.run_commands(commands, rest, &mut session)
    } else {
        session.print(&format!("prompt.app: {}\n", tr("missing commands after -c")));
        Outcome::Exit(WRONG_CALL)
    };
    let code = session.after(outcome).unwrap_or(0);
    if !commands && !session.closing {
        session.stay(first, code);
    }
    code
}
