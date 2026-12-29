//! Brings a document to a printer, in a thread of its own.

use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_print::address::Address;
use duffos_print::page::{Colours, Paper};
use duffos_print::send::{self, Errand, News, Original, Sent, Unsent, Watch};
use duffos_print::{Language, Stop};
use duffos_sdk::files::{self as fs, path};
use duffos_sdk::gui::window::{Poster, Window};
use duffos_sdk::print::is_for_jobs;
use duffos_sdk::registry::printers::{self, Printer};
use duffos_sdk::sync::Mutex;
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::thread::Builder;
use duffos_sdk::web::{self, AGENT, Connection};
use duffos_sdk::{Error, registry, time, users};

use crate::usb;

/// The stack of the thread: agreeing on an encryption takes some 27 KiB of it.
const STACK_BYTES: u64 = 256 * 1024;
/// How long the thread sleeps before it looks whether to go on.
const NAP_MS: u64 = 100;

/// What the program was started for.
pub struct Task {
    /// The file with the pages.
    pub file: String,
    /// What the document is called.
    pub title: String,
    /// The number of the printer in the registry.
    printer: u32,
    copies: u8,
    paper: Paper,
    both_sides: bool,
    colours: Colours,
}

impl Task {
    /// Reads the words the program was started with. Nothing if they are not to be understood.
    pub fn read(arguments: &[&str]) -> Option<Self> {
        let (&file, rest) = arguments.split_first()?;
        let (printer, rest) = rest.split_first()?;
        // Any program can start this one, and it removes the file at the end: it takes none that
        // lies somewhere else. That the other program may do so as well the system has looked at.
        if !is_for_jobs(path::parent(file)) || path::file_name(file).is_none_or(|name| name == "." || name == "..") {
            return None;
        }
        let mut task = Self {
            file: String::from(file),
            title: String::from(path::file_name(file)?),
            printer: printer.parse().ok()?,
            copies: 1,
            paper: Paper::default(),
            both_sides: false,
            colours: Colours::Rgb,
        };
        let mut words = rest.iter();
        while let Some(&word) = words.next() {
            match word {
                "--title" => task.title = String::from(*words.next()?),
                "--copies" => task.copies = words.next()?.parse().ok().filter(|count| (1..=99).contains(count))?,
                "--paper" => task.paper = Paper::from_name(words.next()?)?,
                "--both-sides" => task.both_sides = true,
                "--grey" => task.colours = Colours::Grey,
                _ => return None,
            }
        }
        Some(task)
    }

    /// The printer as it stands in the registry now. Nothing if somebody has removed it.
    pub fn printer(&self) -> Option<Printer> {
        printers::read(&registry::list(printers::FOLDER).unwrap_or_default()).get(self.printer).cloned()
    }

    /// Removes the document: nobody else needs it. What cannot be removed goes another time.
    pub fn over(&self) {
        let _ = fs::remove(&self.file);
    }
}

/// The document, read from the disk piece by piece.
struct OnDisk(String);

impl Original for OnDisk {
    fn len(&mut self) -> Result<u64, Stop> {
        fs::metadata(&self.0).map(|file| file.size).map_err(|_| Stop)
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        fs::read_at(&self.0, offset, buffer).map_err(|_| Stop)
    }
}

/// How it stands.
#[derive(Clone)]
pub enum State {
    Going(News),
    Over(Result<Sent, Unsent>),
}

/// What the thread that sends and the window know together.
struct Shared {
    stop: AtomicBool,
    /// The printer is told that nobody wants the document any more: that is not ended by `stop`.
    tells: AtomicBool,
    state: Mutex<State>,
    window: Poster,
}

/// A document on its way to a printer.
pub struct Sending(Arc<Shared>);

impl Sending {
    /// Sends it on its way. The window hears a value whenever there is something new.
    pub fn start(task: &Task, address: Address, printer: &Printer, window: &Window) -> Result<Self, Error> {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            tells: AtomicBool::new(false),
            state: Mutex::new(State::Going(News::Asking)),
            window: window.poster(),
        });
        let (theirs, printer) = (shared.clone(), printer.clone());
        let (file, title) = (task.file.clone(), task.title.clone());
        let (copies, paper, both_sides, colours) = (task.copies, task.paper, task.both_sides, task.colours);
        let work = move || {
            let errand = Errand {
                printer: &address,
                language: Language::from_word(&printer.language),
                title: &title,
                user: crate::USER,
                copies,
                both_sides,
                colours,
                paper,
            };
            let mut goes_on = || !theirs.stop.load(Ordering::Relaxed);
            let mut watch = Worker { shared: theirs.clone(), printer: printer.name.clone(), title: title.clone() };
            let mut document = OnDisk(file);
            let result = match &address {
                Address::Usb(plug) => usb::send(&errand, (plug, printer.number), &mut document, &mut goes_on, &mut watch),
                _ => {
                    let shared = theirs.clone();
                    let mut questions =
                        Connection::asking(move || !shared.stop.load(Ordering::Relaxed) || shared.tells.load(Ordering::Relaxed));
                    send::send(&errand, &mut document, AGENT, (&mut web::patient(goes_on), &mut questions), &mut watch)
                }
            };
            theirs.tell(State::Over(result));
        };
        Builder::new("sending").stack_bytes(STACK_BYTES).spawn(work)?;
        Ok(Self(shared))
    }

    /// How it stands now.
    pub fn state(&self) -> State {
        self.0.state.lock().clone()
    }

    /// Gives it up. The thread needs a moment to tell the printer.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

impl Shared {
    fn tell(&self, state: State) {
        let is_over = matches!(state, State::Over(_));
        *self.state.lock() = state;
        // If there is no room, the window has not looked at what it was told before, and will. The
        // last news has nobody behind it who tells it again.
        while self.window.post(0) == Err(Error::Busy) && is_over {
            if time::sleep_ms(10).is_err() {
                return;
            }
        }
    }
}

/// What the thread says while it works.
struct Worker {
    shared: Arc<Shared>,
    printer: String,
    title: String,
}

impl Watch for Worker {
    fn news(&mut self, news: News) {
        self.shared.tell(State::Going(news));
    }

    fn note(&mut self, note: &str) {
        log(LogLevel::Info, &alloc::format!("{}: {}", self.printer, without_name(note, &self.title)));
    }

    fn pause(&mut self, ms: u64) -> bool {
        let end_ms = time::uptime_ms() + ms;
        loop {
            if self.shared.stop.load(Ordering::Relaxed) {
                return false;
            }
            let left_ms = end_ms.saturating_sub(time::uptime_ms());
            if left_ms == 0 {
                return true;
            }
            if time::sleep_ms(left_ms.min(NAP_MS)).is_err() {
                return false;
            }
        }
    }

    fn tells_the_printer(&mut self) {
        self.shared.tells.store(true, Ordering::Relaxed);
    }
}

/// Adds a line to the log of the system.
pub fn log(level: LogLevel, text: &str) {
    // Without the line everything is as it was.
    let _ = system::write_log(level, &alloc::format!("Print — {text}"));
}

/// What the log says of a document whose name it is not to have. Everybody can read it, and on a
/// computer with accounts what a user prints is his own affair.
const NAMELESS: &str = "a document of a user";

/// What a printer has said, for the log. Some repeat what the document is called.
fn without_name(words: &str, title: &str) -> String {
    if users::has_accounts() && !title.is_empty() { words.replace(title, NAMELESS) } else { String::from(words) }
}

/// Writes into the log what has become of a document.
pub fn note(task: &Task, printer: &str, result: &Result<Sent, Unsent>) {
    let title = if users::has_accounts() { String::from(NAMELESS) } else { alloc::format!("\"{}\"", task.title) };
    match result {
        Ok(sent) => {
            let pages = match sent.pages {
                Some(1) => String::from(", 1 page"),
                Some(pages) => alloc::format!(", {pages} pages"),
                None => String::new(),
            };
            let copies = if task.copies > 1 { alloc::format!(", {} copies", task.copies) } else { String::new() };
            let (language, size) = (sent.language.name(), sent.bytes.div_ceil(1024));
            log(LogLevel::Ok, &alloc::format!("{title}{pages}{copies}, sent to {printer} ({language}, {size} KiB)"));
        }
        Err(why) => {
            let why = without_name(&why.note(), &task.title);
            log(LogLevel::Warn, &alloc::format!("{title} was given up: {why}"));
        }
    }
}
