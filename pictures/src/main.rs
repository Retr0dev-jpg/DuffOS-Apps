//! Pictures: shows a picture, fitted into the window or in any other size, and
//! goes on to the next one of the folder.
//!
//! ```text
//! Left, Right     the picture before, the next one       Ctrl+O     open another
//! +, -            larger, smaller                        Ctrl+C     copy the file
//! 0, F            its own size, as large as it fits      Del        delete the file
//! R               turn it to the right                   Ctrl+P     print it
//! Shift+arrows    move what does not fit                 Alt+Enter  what is known of it
//! Space           stop a picture that moves, or let      F10        the menu
//!                 it go on
//! F11             the whole screen, and back; Escape goes back as well
//! ```
//!
//! The wheel makes the picture larger and smaller at the place under the pointer,
//! and what does not fit is moved with the mouse. On the whole screen there is nothing but
//! the picture: no bar, and no pointer when nobody has moved it for a while.
//!
//! A photograph can take a second to be read. There is no thread for that: whoever
//! reads it asks again and again whether to go on ([`Viewer::attend`]), and that is
//! where the window is looked after meanwhile. Nothing that happens to the window
//! begins to read another picture by itself. It only says which one is wanted, and
//! that ends the reading of this one; the loop in [`main`] begins with the next.
//!
//! A photograph that is too large for the memory is read in a smaller size: each pixel is the
//! mean of four, of sixteen or of sixty-four. The window says so, and says it again to whoever
//! wants to see more than there is; what it says about sizes is about the whole photograph.
//!
//! The files are read in the crate `duffos-picture`, and where a picture lies in the
//! window is worked out in `duffos_sdk::gui::view`, both with their tests. This program
//! has the window; `paint.rs` draws, and `printing.rs` prints.

#![no_std]
#![no_main]

extern crate alloc;

mod paint;
mod printing;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::hint::black_box;
use core::mem;

use duffos_explorer::row::Row;
use duffos_explorer::words;
use duffos_picture::{Animation, Format, Picture, PictureError, Play, Size, decode_to_fit, probe};
use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::files::{self as fs, FsError, Metadata, Timestamp, path};
use duffos_sdk::follow::Follower;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::resize::Source;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::view::{self, View, Zoom};
use duffos_sdk::gui::widgets::{self, Chooser, Dialog, PrintPanel};
use duffos_sdk::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{shown, t, tf, tr, tr_name};
use duffos_sdk::print::Unfinished;
use duffos_sdk::programs::types;
use duffos_sdk::{Error, env, mem as memory, println, system, test_line, time};
use files::{Asker, Disk, Kinds, act};

duffos_sdk::program! {
    main: main,
    id: "pictures",
    name: "Pictures",
    version: env!("CARGO_PKG_VERSION"),
    window: "900x640",
    window_min: "360x240",
    icon: "#2C7DA0 block 4 8 56 48 7; #F5C552 disc 44 21 6; #FFFFFF line 12 47 26 31 6, line 26 31 36 43 6, line 36 43 42 37 6, line 42 37 52 47 6",
    opens: "bmp, png, jpg, jpeg, gif",
    about: "Shows pictures: BMP, PNG, JPEG and GIF.",
}

/// The endings of the files that are shown one after the other.
const ENDINGS: &str = "bmp, png, jpg, jpeg, gif";
/// Where the first file is looked for.
const FOLDER: &str = "/Home/Pictures";

// --- Measures ----------------------------------------------------------------------

/// Height of the bar at the bottom.
const BAR: i32 = 44;
/// Width of a button in it.
const BUTTON: i32 = 34;
/// Blank space at the edges, and between two groups of buttons.
const EDGE: i32 = 10;
/// Blank space between two buttons.
const GAP: i32 = 2;

/// So long nothing is said about a picture that is being read: most of them are
/// there by then, and until then the one before is seen.
const SOON_MS: u64 = 200;
/// So many bytes of a file are read at a time.
const PIECE: usize = 256 * 1024;
/// What the program needs besides pixels: the letters, a menu, a panel.
const OTHER_BYTES: usize = 1024 * 1024;
/// So long the pointer is seen on the whole screen when nobody moves it, and what was said
/// there when nobody does anything.
const POINTER_MS: u64 = 3000;

/// The colours of the squares where a picture has holes.
const GROUND: [Color; 2] = [theme::SURFACE, theme::CHROME_INACTIVE];

// --- What can be done ----------------------------------------------------------------

/// The items of the menu, and the buttons.
const OPEN: u16 = 1;
const PREVIOUS: u16 = 2;
const NEXT: u16 = 3;
const SMALLER: u16 = 4;
const FIT: u16 = 5;
const LARGER: u16 = 6;
const TURN: u16 = 7;
const OWN_SIZE: u16 = 8;
const OPEN_WITH: u16 = 9;
const COPY: u16 = 10;
const DELETE: u16 = 11;
const PROPERTIES: u16 = 12;
const PLAY: u16 = 13;
const PRINT: u16 = 14;
const FULL_SCREEN: u16 = 15;

/// The buttons in the bar, in groups: what each does, its picture, and what is said
/// about it while the pointer is over it.
const BUTTONS: [&[(u16, Icon, &str)]; 3] = [
    &[(PREVIOUS, Icon::ChevronLeft, t!("Previous picture (Left)")), (NEXT, Icon::ChevronRight, t!("Next picture (Right)"))],
    &[
        (SMALLER, Icon::ZoomOut, t!("Smaller (-)")),
        (FIT, Icon::Fit, t!("As large as it fits (F)")),
        (LARGER, Icon::ZoomIn, t!("Larger (+)")),
    ],
    &[(TURN, Icon::Turn, t!("Turn to the right (R)"))],
];

/// Something in the window that the pointer can be over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Nothing,
    /// Where the picture is, or could be.
    Picture,
    Button(u16),
}

/// What is in the window.
enum What {
    /// No file was named.
    Nothing,
    /// A file is being read, since then. `said` tells whether the window says so.
    Reading { begun: u64, said: bool },
    /// Whoever prints it has it as well.
    Still(Arc<Picture>),
    Moving(Animation<Vec<u8>>),
    /// The next picture of one that moves is being made. The one before is seen.
    Between,
    /// The file cannot be shown; why, in words for the user.
    Wrong(String),
}

/// Why a file cannot be shown.
enum Why {
    Disk(FsError),
    Picture(PictureError),
}

impl From<FsError> for Why {
    fn from(error: FsError) -> Self {
        Self::Disk(error)
    }
}

impl From<PictureError> for Why {
    fn from(error: PictureError) -> Self {
        Self::Picture(error)
    }
}

/// For the tests: how the window was looked after while a file was read.
#[derive(Default)]
struct Attended {
    times: u32,
    last: u64,
    longest: u64,
}

struct Viewer {
    window: Rc<Window>,
    size: (i32, i32),
    /// The window is the whole screen.
    is_full: bool,
    /// Where the pointer was last, when it was moved there or something else was done, and
    /// whether it is seen.
    pointer: (i32, i32),
    touched: u64,
    is_pointer_gone: bool,
    /// The file that is shown, or that could not be.
    path: Option<String>,
    /// The file that is to be shown next.
    wanted: Option<String>,
    /// The picture is to be printed as soon as there is one: the next one of those that
    /// move may just be made.
    is_to_print: bool,
    what: What,
    /// What the file is and how large the picture in it, if it is shown.
    facts: Option<(Format, Size)>,
    /// By what the sides of the picture were divided to be read: 1 if it is all there.
    divided: u32,
    view: View,
    /// The pixels of the picture that are seen, where they are, and whether they are
    /// what is to be seen now.
    drawn: Vec<u32>,
    drawn_at: Rect,
    fresh: bool,
    /// The size of the window they were made for, and the colours where the picture has holes.
    drawn_for: ((i32, i32), [u32; 2]),
    /// The pictures of the folder.
    row: Row,
    /// The length and the time of the file when it was read, and what says that it
    /// or its folder may be otherwise by now.
    seen: Option<(u64, Option<Timestamp>)>,
    follower: Follower,
    /// When the pictures of one that moves are to be seen.
    play: Play,
    /// So long the window was looked after since the next one of them was begun.
    away: u64,
    attended: Attended,
    /// Memory that is kept free for the window while a picture is read.
    kept_free: Vec<u8>,
    /// The memory the program had before anything was drawn or read.
    bare: u64,
    kinds: Kinds,
    hover: Target,
    pressed: Option<Target>,
    /// Where the pointer was last while the picture is moved with it.
    dragged: Option<(i32, i32)>,
    /// Whether what is carried over the window would be opened.
    takes: Option<bool>,
    message: Option<String>,
    stale: bool,
    /// The window is closed.
    ended: bool,
    /// What the tests were told last.
    told: String,
}

/// Asks for memory that is only to be there, and is not used. Nothing if there is not
/// so much.
fn keep_free(bytes: usize) -> Option<Vec<u8>> {
    let mut kept = Vec::new();
    kept.try_reserve_exact(bytes).ok()?;
    // Memory that nobody touches need not be asked for, as far as the compiler is
    // concerned.
    black_box(kept.as_ptr());
    Some(kept)
}

/// What the program needs when the window is made as large as the screen: the window,
/// once more while its size changes, and the picture in it.
fn needed_for_the_window(size: (i32, i32)) -> usize {
    let screen = system::info().screen.map_or(0, |screen| screen.width as usize * screen.height as usize);
    3 * 4 * screen.max(size.0 as usize * size.1 as usize) + OTHER_BYTES
}

impl Viewer {
    fn new(window: Rc<Window>) -> Self {
        let (width, height) = window.size();
        Self {
            window,
            size: (width as i32, height as i32),
            is_full: false,
            pointer: (0, 0),
            touched: 0,
            is_pointer_gone: false,
            path: None,
            wanted: None,
            is_to_print: false,
            what: What::Nothing,
            facts: None,
            divided: 1,
            view: View::new((1, 1), (1, 1)),
            drawn: Vec::new(),
            drawn_at: Rect::new(0, 0, 0, 0),
            fresh: false,
            drawn_for: Default::default(),
            row: Row::default(),
            seen: None,
            follower: Follower::new(),
            play: Play::new(0, 0),
            away: 0,
            attended: Attended::default(),
            kept_free: Vec::new(),
            bare: memory::info().used,
            kinds: Kinds::default(),
            hover: Target::Nothing,
            pressed: None,
            dragged: None,
            takes: None,
            message: None,
            stale: true,
            ended: false,
            told: String::new(),
        }
    }

    /// The name of the file.
    fn name(&self) -> &str {
        self.path.as_deref().and_then(path::file_name).unwrap_or_default()
    }

    /// The size of the part of the window that the picture is in.
    fn room(&self) -> (u32, u32) {
        (self.size.0.max(0) as u32, (self.size.1 - self.bar_height()).max(0) as u32)
    }

    fn bar_height(&self) -> i32 {
        if self.is_full { 0 } else { BAR }
    }

    fn can(&self, command: u16) -> bool {
        let is_shown = self.facts.is_some();
        match command {
            PREVIOUS | NEXT => self.beside(command).is_some(),
            SMALLER => is_shown && self.view.smaller().is_some(),
            LARGER => is_shown && self.view.larger().is_some(),
            FIT => is_shown && self.view.zoom() != Zoom::Fit,
            OWN_SIZE | TURN | PRINT => is_shown,
            FULL_SCREEN => self.is_full || self.path.is_some(),
            PLAY => is_shown && matches!(self.what, What::Moving(_) | What::Between),
            OPEN_WITH | COPY | DELETE | PROPERTIES => self.path.is_some(),
            _ => true,
        }
    }

    /// The file in front of this one, or behind it. If another one is wanted already it
    /// is counted from there: whoever presses the key twice goes two files on, also
    /// when the first one has not been begun with.
    fn beside(&self, command: u16) -> Option<String> {
        let from = self.wanted.as_ref().or(self.path.as_ref())?;
        let folder = path::parent(from);
        // The row is that of the folder of the file that is shown.
        if self.path.as_deref().map(path::parent) != Some(folder) {
            return None;
        }
        let name = path::file_name(from)?;
        let other = if command == NEXT { self.row.next(name) } else { self.row.previous(name) }?;
        Some(path::join(folder, other))
    }

    // --- Reading a file -----------------------------------------------------------

    /// Looks after the window while something else is done. Returns whether that is
    /// to go on: not if the window is closed, or another picture is wanted.
    fn attend(&mut self) -> bool {
        let now = time::uptime_ms();
        self.attended.times += 1;
        self.attended.longest = self.attended.longest.max(now - self.attended.last);
        if let What::Reading { begun, said: said @ false } = &mut self.what
            && now - *begun >= SOON_MS
        {
            *said = true;
            self.stale = true;
        }
        let event = self.window.poll_event();
        if event.is_some() || self.stale {
            // What was kept free is for this. What the window has taken of it is not kept
            // free once more: the reader counts on all the rest.
            let before = memory::info().used;
            self.kept_free = Vec::new();
            self.handle_all(event);
            self.refresh();
            let left = before.saturating_sub(memory::info().used);
            self.kept_free = keep_free(left as usize).unwrap_or_default();
        }
        self.attended.last = time::uptime_ms();
        self.away += self.attended.last - now;
        self.goes_on()
    }

    /// Does what an event says, and all that have piled up behind it.
    fn handle_all(&mut self, mut event: Option<WindowEvent>) {
        while let Some(next) = event
            && !self.ended
        {
            self.handle(next);
            event = self.window.poll_event();
        }
    }

    /// Whether the picture that is being made is still wanted. If it is to be printed it is,
    /// whatever is to be shown after that.
    fn goes_on(&self) -> bool {
        !self.ended && (self.wanted.is_none() || self.is_to_print) && matches!(self.what, What::Reading { .. } | What::Between)
    }

    /// Reads a file in pieces.
    fn bytes_of(&mut self, path: &str, size: u64) -> Result<Vec<u8>, Why> {
        let no_memory = |_| PictureError::NoMemory;
        let size = usize::try_from(size).map_err(|_| PictureError::NoMemory)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(no_memory)?;
        bytes.resize(size, 0);
        let mut done = 0;
        while done < size {
            let end = size.min(done + PIECE);
            match fs::read_at(path, done as u64, &mut bytes[done..end])? {
                // The file became shorter meanwhile.
                0 => break,
                count => done += count,
            }
            if !self.attend() {
                return Err(PictureError::Stopped.into());
            }
        }
        bytes.truncate(done);
        Ok(bytes)
    }

    /// Reads the picture that is in a file, or the first one of several. The size is
    /// said also if there is not enough memory for it.
    fn read(&mut self, path: &str, found: &Metadata) -> (Option<(Format, Size)>, Result<What, Why>) {
        // The picture may take all there is but this. What the window has of it already is
        // not kept free once more: whether there is room for a picture has nothing to do
        // with what was seen before it.
        let taken = memory::info().used.saturating_sub(self.bare) as usize;
        match keep_free(needed_for_the_window(self.size).saturating_sub(taken)) {
            Some(kept) => self.kept_free = kept,
            None => return (None, Err(PictureError::NoMemory.into())),
        }
        let bytes = match self.bytes_of(path, found.size) {
            Ok(bytes) => bytes,
            Err(why) => return (None, Err(why)),
        };
        let facts = probe(&bytes);
        // The memory is the limit, and not the sides.
        let limit = Size { width: u32::MAX, height: u32::MAX };
        self.divided = 1;
        let what = if matches!(facts, Some((Format::Gif, _))) {
            self.gif_of(bytes, limit)
        } else {
            decode_to_fit(&bytes, limit, &mut || self.attend()).map(|(mut picture, divided)| {
                self.divided = divided;
                view::multiply(&mut picture.pixels);
                What::Still(Arc::new(picture))
            })
        };
        (facts, what.map_err(Why::Picture))
    }

    fn gif_of(&mut self, bytes: Vec<u8>, limit: Size) -> Result<What, PictureError> {
        let mut animation = Animation::open_while(bytes, limit, &mut || self.attend())?;
        if !animation.moves() {
            return Ok(What::Still(Arc::new(animation.into_picture())));
        }
        let first = animation.next_picture_while(&mut || self.attend()).map(|(_, ms)| ms);
        self.play = Play::new(time::uptime_ms(), first.unwrap_or_default());
        // Later pictures keep what is below them until they go.
        let below = usize::try_from(4 * animation.picture().size().pixels()).unwrap_or(usize::MAX);
        keep_free(below).map(|_| What::Moving(animation)).ok_or(PictureError::NoMemory)
    }

    /// Shows a file, if nobody wants something else meanwhile.
    fn open(&mut self, file: String) {
        let begun = time::uptime_ms();
        let found = fs::metadata(&file);
        // As the folder calls it, whatever letters it was asked for in.
        let name = found.as_ref().ok().map(|found| path::join(path::parent(&file), &found.name));
        let file = name.unwrap_or(file);
        // The picture before needs its memory no longer. It stays in the window as long
        // as nothing is said about this one.
        self.what = What::Reading { begun, said: false };
        self.facts = None;
        self.dragged = None;
        self.told.clear();
        self.attended = Attended { last: begun, ..Attended::default() };
        self.path = Some(file.clone());
        self.window.set_title(&format!("{} - {}", self.name(), tr("Pictures")));
        self.seen = found.as_ref().ok().map(|found| (found.size, found.modified));

        let (facts, result) = match &found {
            Ok(found) if found.is_dir => (None, Err(FsError::IsAFolder.into())),
            Ok(found) => self.read(&file, found),
            Err(error) => (None, Err((*error).into())),
        };
        self.kept_free = Vec::new();
        if !self.goes_on() {
            test_line!("pictures", "stopped reading {file}");
            return;
        }
        match result {
            Ok(what) => {
                self.what = what;
                self.facts = facts;
                if let Some(picture) = self.picture() {
                    self.view = View::new((picture.width, picture.height), self.room());
                }
                // What was said about the file before is still to be read.
                self.message = self.message.take().or(self.read_smaller().map(String::from));
                let Attended { times, longest, .. } = self.attended;
                let took = time::uptime_ms() - begun;
                test_line!("pictures", "read in {took} ms; looked after the window {times} times, {longest} ms apart at most");
            }
            Err(why) => {
                test_line!("pictures", "cannot show {file}: {}", in_english(&why));
                // Its disk went in the middle of it: it is read once more when that is back.
                if matches!(why, Why::Disk(error) if error == fs::error(Error::DiskRemoved)) {
                    self.seen = None;
                }
                self.what = What::Wrong(self.in_words(&why, facts.map(|(_, size)| size)));
                self.drawn = Vec::new();
            }
        }
        self.fresh = false;
        self.stale = true;
        self.look_at_folder();
    }

    /// Why a file cannot be shown, for the user.
    fn in_words(&self, why: &Why, size: Option<Size>) -> String {
        let name = self.name();
        let limit = words::size(memory::info().limit);
        match (why, size) {
            (Why::Disk(error), _) => tf!("{name} could not be read. {why}", name = name, why = widgets::explain(*error)),
            (Why::Picture(PictureError::Damaged(why)), _) => {
                tf!("{name} is damaged and cannot be shown ({why}).", name = name, why = tr(why))
            }
            (Why::Picture(PictureError::NotSupported(what)), _) => {
                tf!("Pictures cannot show this kind of file ({kind}).", kind = tr(what))
            }
            (Why::Picture(PictureError::Unknown | PictureError::Stopped), _) => tf!("{name} is not a picture.", name = name),
            (Why::Picture(PictureError::NoMemory | PictureError::TooLarge(_)), Some(size)) => tf!(
                "{name} is too large to be shown: {width} x {height} pixels. A program may use {limit} of the memory of this computer.",
                name = name,
                width = size.width,
                height = size.height,
                limit = limit
            ),
            (Why::Picture(PictureError::NoMemory | PictureError::TooLarge(_)), None) => tf!(
                "{name} is too large to be shown. A program may use {limit} of the memory of this computer.",
                name = name,
                limit = limit
            ),
        }
    }

    /// Finds out which pictures there are in the folder of this one.
    fn look_at_folder(&mut self) {
        let Some(file) = &self.path else { return };
        self.follower.look_at([path::parent(file)]);
        let entries = match fs::list_readable(path::parent(file)) {
            Ok(listing) => {
                if let Some(why) = listing.missing {
                    self.follower.was_refused(why);
                }
                listing.entries
            }
            Err(error) => {
                self.follower.was_refused(error);
                Vec::new()
            }
        };
        self.row = Row::of(entries, |name| types::claims(ENDINGS, &types::ending(name)));
        self.stale = true;
    }

    /// Somebody may have changed the file or its folder while another window was in
    /// front.
    fn follow(&mut self) {
        if self.path.is_none() || !self.follower.has_news() {
            return;
        }
        self.look_at_folder();
        let now = self.path.as_deref().and_then(|file| fs::metadata(file).ok()).map(|found| (found.size, found.modified));
        // A picture that is gone can still be looked at.
        if now.is_some() && now != self.seen {
            self.message = None;
            self.wanted = self.path.clone();
        }
    }

    /// What there is to say about a photograph that was too large for the memory.
    fn read_smaller(&self) -> Option<&'static str> {
        match self.divided {
            1 => None,
            2 => Some(tr("Read at half size: no memory for more.")),
            4 => Some(tr("Read at a quarter: no memory for more.")),
            _ => Some(tr("Read at an eighth: no memory for more.")),
        }
    }

    /// How large the picture is shown, in percent of its own size, whatever it was read at.
    fn percent(&self) -> u32 {
        ((self.view.percent() + self.divided / 2) / self.divided).max(1)
    }

    /// The picture that is in the window.
    fn picture(&self) -> Option<&Picture> {
        match &self.what {
            What::Still(picture) => Some(picture),
            What::Moving(animation) => Some(animation.picture()),
            _ => None,
        }
    }

    // --- Pictures that move ----------------------------------------------------------

    /// When the next picture of one that moves has to be there, if it has to.
    fn due(&self) -> Option<u64> {
        self.play.due().filter(|_| matches!(self.what, What::Moving(_)))
    }

    /// Shows the next picture of one that moves.
    fn step(&mut self) {
        let What::Moving(mut animation) = mem::replace(&mut self.what, What::Between) else { return };
        let begun = time::uptime_ms();
        self.away = 0;
        let ms = animation.next_picture_while(&mut || self.attend()).map(|(_, ms)| ms);
        if !self.goes_on() {
            return;
        }
        self.what = What::Moving(animation);
        let Some(ms) = ms else {
            self.play.end();
            self.tell_play("over");
            return;
        };
        self.fresh = false;
        self.stale = true;
        self.refresh();
        self.play.shown(begun, time::uptime_ms(), self.away, ms);
    }

    fn tell_play(&self, how: &str) {
        let (count, passed, part) = self.play.tally(time::uptime_ms());
        test_line!("pictures", "{how} after {count} pictures in {passed} ms; making them took {part} % of the time");
    }

    /// Stops a picture that moves, or lets it go on; one that is over begins again.
    fn toggle_play(&mut self) {
        if self.play.due().is_some() {
            self.play.stop();
            self.tell_play("stopped");
            return;
        }
        if self.play.is_over()
            && let What::Moving(animation) = &mut self.what
        {
            animation.rewind();
        }
        self.play.go_on(time::uptime_ms());
    }

    // --- The whole screen ------------------------------------------------------------

    /// Takes over the size of the window, and with that whether it is the whole screen: the
    /// desktop has the last word there.
    fn take_size(&mut self, size: (i32, i32)) {
        self.size = size;
        let is_full = self.window.is_full_screen();
        if mem::replace(&mut self.is_full, is_full) != is_full {
            self.show_pointer();
            self.message = is_full.then(|| String::from(tr("F11 or Esc shows the window again.")));
        }
        self.view.set_room(self.room());
        // To make the pixels of a large picture anew takes a while, and after most questions
        // they are as they were.
        self.fresh &= self.drawn_for == (size, ground());
        self.stale = true;
    }

    fn set_full_screen(&mut self, is_full: bool) {
        // The only thing that can be said against it is that this is no program of the system.
        // Then the window stays as it is, and so does all that is seen.
        if let Err(error) = self.window.set_full_screen(is_full) {
            test_line!("pictures", "no whole screen: {error}");
        }
    }

    /// When there is to be nothing but the picture on the whole screen, if something else is
    /// there.
    fn rest_due(&self) -> Option<u64> {
        (self.is_full && (!self.is_pointer_gone || self.message.is_some())).then_some(self.touched + POINTER_MS)
    }

    fn show_pointer(&mut self) {
        self.touched = time::uptime_ms();
        if mem::take(&mut self.is_pointer_gone) {
            self.window.set_cursor(Cursor::Arrow);
            test_line!("pictures", "the pointer is back");
        }
    }

    /// Takes away the pointer, and what was said.
    fn rest(&mut self) {
        self.stale |= self.message.take().is_some();
        if !mem::replace(&mut self.is_pointer_gone, true) {
            self.window.set_cursor(Cursor::Hidden);
            test_line!("pictures", "the pointer is gone");
        }
    }

    // --- Questions ---------------------------------------------------------------------

    /// Something is asked in the window, and what asks has nobody to bring back the pointer.
    fn is_asked(&mut self) -> Rc<Window> {
        self.show_pointer();
        self.window.clone()
    }

    /// The window is the program's own again after something was asked in it.
    fn asked(&mut self) {
        self.resized();
        self.touched = time::uptime_ms();
        (self.hover, self.pressed, self.dragged) = (Target::Nothing, None, None);
        self.takes = None;
    }

    /// Draws what is behind a question. The window can get another size while it is asked,
    /// and only the question hears of that.
    fn paint_behind(&mut self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        if (bounds.w, bounds.h) != self.size {
            self.take_size((bounds.w, bounds.h));
        }
        if !self.fresh && self.picture().is_some() {
            self.render();
        }
        self.paint(canvas);
    }

    fn ask(&mut self, mut dialog: Dialog) -> usize {
        let window = self.is_asked();
        let chosen = dialog.run(&window, &mut |canvas| self.paint_behind(canvas));
        self.asked();
        chosen
    }

    fn pick(&mut self) {
        let folder = String::from(match &self.path {
            Some(file) => path::parent(file),
            None if fs::metadata(FOLDER).is_ok() => FOLDER,
            None => path::ROOT,
        });
        let window = self.is_asked();
        let picked = widgets::pick_file(&window, &mut |canvas| self.paint_behind(canvas), false, &folder, "");
        self.asked();
        if picked.is_some() {
            self.wanted = picked;
        }
    }

    /// Prints the picture as it is seen now, which of one that moves is the one of this moment.
    fn print(&mut self) {
        // The picture of one that moves is needed for the next one, so it is another one that is
        // printed.
        let picture = match &self.what {
            What::Still(picture) => Some(picture.clone()),
            What::Moving(animation) => copy_of(animation.picture()).map(Arc::new),
            _ => return,
        };
        let window = self.is_asked();
        let title = String::from(self.name());
        let folder = String::from(self.path.as_deref().map_or(path::ROOT, path::parent));
        let order = PrintPanel::new(&title, &|_| 1, &folder).run(&window, &mut |canvas| self.paint_behind(canvas));
        self.asked();
        let Some(order) = order else { return };
        let (turns, leaves) = (self.view.turns(), needed_for_the_window(self.size));
        let begun = picture.ok_or(Error::NoMemory).and_then(|picture| printing::start(&window, title, picture, turns, order, leaves));
        let Ok(progress) = begun else {
            return self.tell(tr("The document was not printed"), widgets::explain(FsError::NoMemory));
        };
        let is_done = widgets::show_progress(&window, &mut |canvas| self.paint_behind(canvas), &progress);
        self.asked();
        if is_done {
            self.message = Some(progress.done());
        } else if progress.result() == Some(Err(Unfinished::Cancelled)) {
            self.message = Some(String::from(tr("Nothing was printed.")));
        }
    }

    fn open_with(&mut self, file: &str) {
        self.kinds.forget();
        let name = String::from(self.name());
        let kind = self.kinds.of(&name).kind.clone();
        let Some(program) = files::ask_program(self, &name, &kind) else { return };
        match files::launch(&program, Some(file)) {
            Ok(title) => {
                test_line!("pictures", "opened {file} with {program}");
                self.message = Some(tf!("Opened {name} in {program}.", name = name, program = tr_name(&title)));
            }
            Err((title, why)) => {
                let title = tf!("{name} could not be started", name = tr_name(&title));
                self.tell(&title, &tf!("{name} was not opened: {why}.", name = name, why = why));
            }
        }
    }

    /// Deletes the file: it goes to the Recycle Bin. Where that takes nothing from, or
    /// is full, it is deleted for good, after a question.
    fn delete(&mut self, file: &str) {
        let targets = [String::from(file)];
        let question = if act::go_to_bin(&targets) {
            let binned = act::bin(&mut Disk, &targets);
            if let Some(words) = binned.failure() {
                self.tell(&words.title, &words.text);
                return;
            }
            let Some(question) = binned.full_question() else {
                test_line!("pictures", "binned {file}");
                return self.gone(binned.said().map(|said| shown(&said).to_string()));
            };
            question
        } else {
            match fs::metadata(file) {
                Ok(found) => act::delete_question(&mut Disk, path::parent(file), &[found]),
                Err(error) => {
                    let text = tf!("{name} could not be read. {why}", name = self.name(), why = widgets::explain(error));
                    return self.tell(tr("Nothing to show"), &text);
                }
            }
        };
        if self.ask(Dialog::confirm(&question.title, &question.text, &[tr("Delete"), tr("Cancel")]).warning()) != 0 {
            return;
        }
        let deleted = act::delete(&mut Disk, &targets, &mut || true);
        if let Some(words) = deleted.failure() {
            return self.tell(&words.title, &words.text);
        }
        test_line!("pictures", "deleted {file}");
        self.gone(deleted.said().map(|said| shown(&said).to_string()));
    }

    /// The file is deleted: the next one is shown, or the one before.
    fn gone(&mut self, said: Option<String>) {
        self.look_at_folder();
        let name = self.name();
        let other = self.row.next(name).or(self.row.previous(name)).map(String::from);
        match (other, &self.path) {
            (Some(other), Some(file)) => self.wanted = Some(path::join(path::parent(file), &other)),
            _ => {
                (self.path, self.facts, self.what, self.drawn) = (None, None, What::Nothing, Vec::new());
                self.window.set_title(tr("Pictures"));
                self.set_full_screen(false);
            }
        }
        self.message = said;
        self.stale = true;
    }

    fn properties(&mut self, file: &str) {
        self.kinds.forget();
        let mut facts = match fs::metadata(file) {
            Ok(found) => act::properties_of_one(&mut self.kinds, &mut Disk, file, &found),
            Err(error) => return self.tell(tr("Nothing to show"), widgets::explain(error)),
        };
        if let Some((_, whole @ Size { width, height })) = self.facts {
            facts.push((tr("Pixels"), format!("{width} x {height}")));
            if self.divided > 1 {
                let Size { width, height } = whole.divided(self.divided);
                facts.push((tr("Read at"), format!("{width} x {height}")));
            }
        }
        self.ask(Dialog::facts(tr("Properties"), &facts));
    }

    // --- What the user does ----------------------------------------------------------------

    /// Does what a button, a key or an item of the menu says. `at` is the place under the
    /// pointer, if it was the wheel.
    fn command(&mut self, command: u16, at: Option<(i32, i32)>) {
        if !self.can(command) {
            return;
        }
        self.message = None;
        self.stale = true;
        self.touched = time::uptime_ms();
        let file = self.path.clone().unwrap_or_default();
        match command {
            OPEN => self.pick(),
            PREVIOUS | NEXT => {
                // There may be other files in the folder by now.
                self.look_at_folder();
                if let Some(other) = self.beside(command) {
                    // Back at the one that is here, no other is wanted any more.
                    self.wanted = (self.path.as_ref() != Some(&other)).then_some(other);
                }
            }
            SMALLER | LARGER => {
                let zoom = if command == LARGER { self.view.larger() } else { self.view.smaller() };
                self.zoom(zoom.unwrap_or(self.view.zoom()), at);
            }
            FIT => self.zoom(Zoom::Fit, None),
            OWN_SIZE => self.zoom(Zoom::Percent(100 * self.divided), None),
            TURN => {
                self.view.turn();
                self.fresh = false;
            }
            OPEN_WITH => self.open_with(&file),
            COPY => {
                let entries: Vec<Metadata> = fs::metadata(&file).into_iter().collect();
                if !entries.is_empty() {
                    test_line!("pictures", "copied {file}");
                    // The sentence of the File Explorer is too long for the bar.
                    act::copy(path::parent(&file), &entries, false);
                    self.message = Some(tf!("Copied the file {name}.", name = self.name()));
                }
            }
            DELETE => self.delete(&file),
            PROPERTIES => self.properties(&file),
            PLAY => self.toggle_play(),
            PRINT => self.is_to_print = true,
            FULL_SCREEN => self.set_full_screen(!self.is_full),
            _ => {}
        }
    }

    fn zoom(&mut self, zoom: Zoom, at: Option<(i32, i32)>) {
        self.view.set_zoom(zoom, at);
        self.fresh = false;
        // There is nothing more to see from here on.
        if self.view.percent() > 100 {
            self.message = self.read_smaller().map(String::from);
        }
    }

    /// Moves a picture that does not fit.
    fn move_by(&mut self, right: i32, down: i32) {
        if self.facts.is_some() && self.view.is_cut() {
            self.view.move_by(right, down);
            self.fresh = false;
            self.stale = true;
        }
    }

    fn menu(&self) -> Vec<MenuItem> {
        let delete = match &self.path {
            Some(file) if !act::go_to_bin(core::slice::from_ref(file)) => tr("Delete..."),
            _ => tr("Delete"),
        };
        let item = |command: u16, label: &str, key: &str| MenuItem::new(command, label).shortcut(key).enabled(self.can(command));
        Vec::from([
            item(OPEN, tr("Open..."), "Ctrl+O"),
            item(OPEN_WITH, tr("Open with..."), ""),
            item(PRINT, tr("Print..."), "Ctrl+P"),
            MenuItem::separator(),
            item(FULL_SCREEN, if self.is_full { tr("Show the window") } else { tr("Full screen") }, "F11"),
            item(OWN_SIZE, tr("Actual size"), "0"),
            item(COPY, tr("Copy"), "Ctrl+C"),
            item(DELETE, delete, "Del"),
            MenuItem::separator(),
            item(PROPERTIES, tr("Properties"), "Alt+Enter"),
        ])
    }

    fn key(&mut self, key: KeyEvent) {
        let held = key.modifiers;
        if held.ctrl && !held.alt {
            match key.key {
                Key::Character('o') => return self.command(OPEN, None),
                Key::Character('c') => return self.command(COPY, None),
                Key::Character('p') => return self.command(PRINT, None),
                _ => {}
            }
        }
        // So far one press moves the picture.
        let (across, down) = self.room();
        let (across, down) = ((across as i32 / 8).max(1), (down as i32 / 8).max(1));
        match key.key {
            Key::Enter if held.alt => self.command(PROPERTIES, None),
            Key::Enter if self.path.is_none() => self.command(OPEN, None),
            _ if held.alt => {}
            Key::Left if held.shift => self.move_by(across, 0),
            Key::Right if held.shift => self.move_by(-across, 0),
            Key::Up if held.shift => self.move_by(0, down),
            Key::Down if held.shift => self.move_by(0, -down),
            Key::Left => self.command(PREVIOUS, None),
            Key::Right => self.command(NEXT, None),
            Key::Delete => self.command(DELETE, None),
            Key::Function(11) => self.command(FULL_SCREEN, None),
            Key::Escape if self.is_full => self.command(FULL_SCREEN, None),
            Key::Function(10) => {
                let (width, height) = self.room();
                self.window.popup_menu(width as i32 / 2, height as i32 / 2, self.menu());
            }
            Key::Character(plain) => match key.character.unwrap_or(plain).to_ascii_lowercase() {
                // Plus is the key with the equals sign on many keyboards.
                '+' | '=' => self.command(LARGER, None),
                '-' | '_' => self.command(SMALLER, None),
                '0' => self.command(OWN_SIZE, None),
                'f' => self.command(FIT, None),
                'r' => self.command(TURN, None),
                ' ' => self.command(PLAY, None),
                _ => {}
            },
            _ => {}
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton) {
        self.show_pointer();
        let target = self.target_at(x, y);
        self.stale |= self.message.take().is_some();
        match (button, target) {
            (MouseButton::Left, Target::Button(_)) => {
                (self.hover, self.pressed) = (target, Some(target));
                self.stale = true;
            }
            (MouseButton::Left, Target::Picture) => self.dragged = Some((x, y)),
            (MouseButton::Right, Target::Picture) => self.window.popup_menu(x, y, self.menu()),
            _ => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        // The desktop says where the pointer is also when it is the window that has moved.
        if mem::replace(&mut self.pointer, (x, y)) != (x, y) {
            self.show_pointer();
        }
        if let Some((from_x, from_y)) = self.dragged {
            self.dragged = Some((x, y));
            self.move_by(x - from_x, y - from_y);
            return;
        }
        let hover = self.target_at(x, y);
        self.stale |= hover != self.hover;
        self.hover = hover;
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        self.dragged = None;
        let Some(pressed) = self.pressed.take() else { return };
        self.stale = true;
        if let Target::Button(command) = pressed
            && self.target_at(x, y) == pressed
        {
            self.command(command, None);
        }
    }

    /// The file that is carried over the window: one thing, and not a folder.
    fn carried() -> Option<String> {
        match drag::carried()? {
            Carried::Files(paths) if paths.len() == 1 => {
                paths.into_iter().next().filter(|one| fs::metadata(one).is_ok_and(|found| !found.is_dir))
            }
            _ => None,
        }
    }

    fn resized(&mut self) {
        let (width, height) = self.window.size();
        self.take_size((width as i32, height as i32));
    }

    fn handle(&mut self, event: WindowEvent) {
        match event {
            // There is nothing here that could be lost.
            WindowEvent::Close | WindowEvent::CloseRequest => self.ended = true,
            WindowEvent::Resized => self.resized(),
            WindowEvent::Focus(true) => self.follow(),
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseDown { x, y, button, .. } => self.mouse_down(x, y, button),
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => self.mouse_up(x, y),
            WindowEvent::MouseLeave => {
                self.stale |= self.hover != Target::Nothing;
                self.hover = Target::Nothing;
            }
            WindowEvent::Wheel { x, y, delta } if self.target_at(x, y) == Target::Picture => {
                for _ in 0..delta.unsigned_abs() {
                    self.command(if delta > 0 { SMALLER } else { LARGER }, Some((x, y)));
                }
            }
            WindowEvent::DragOver { .. } => {
                self.stale |= self.takes.is_none();
                let takes = *self.takes.get_or_insert_with(|| Self::carried().is_some());
                self.window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
            }
            WindowEvent::DragLeave => {
                self.takes = None;
                self.stale = true;
            }
            WindowEvent::Drop { .. } => {
                self.takes = None;
                self.stale = true;
                if let Some(file) = Self::carried() {
                    test_line!("pictures", "let go here: {file}");
                    self.message = None;
                    self.wanted = Some(file);
                }
            }
            WindowEvent::Menu(Some(command)) => self.command(command, None),
            _ => {}
        }
    }

    // --- What shows -------------------------------------------------------------------------

    /// Makes the pixels that are to be seen.
    fn render(&mut self) {
        let seen = self.view.visible();
        let mut pixels = mem::take(&mut self.drawn);
        let Some(picture) = self.picture() else { return };
        pixels.clear();
        pixels.resize((seen.w * seen.h) as usize, 0);
        self.view.draw(Source::new(&picture.pixels, picture.width), &mut pixels);
        view::lay(&mut pixels, seen.w as usize, (seen.x as usize, seen.y as usize), GROUND);
        (self.drawn, self.drawn_at, self.fresh) = (pixels, seen, true);
        self.drawn_for = (self.size, ground());
    }

    /// Draws the window again if something changed.
    fn refresh(&mut self) {
        // Of a picture that moves the next one will be there in a moment.
        if !self.stale || matches!(self.what, What::Between) {
            return;
        }
        self.stale = false;
        if !self.fresh && self.picture().is_some() {
            self.render();
        }
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            let told = self.told_now();
            if told != self.told {
                test_line!("pictures", "{told}");
                self.told = told;
            }
        }
    }

    /// What the window shows, for the tests: in English, whatever the language is.
    fn told_now(&self) -> String {
        let file = self.path.as_deref().unwrap_or_default();
        let Some((format, size)) = self.facts else {
            return match &self.what {
                What::Nothing => String::from("no picture"),
                What::Reading { said: true, .. } => format!("reading {file}"),
                // It is said already why not, and what was there before is still there.
                _ => self.told.clone(),
            };
        };
        let how = if self.view.zoom() == Zoom::Fit { "fitted" } else { "shown" };
        let mut told = format!("{file}, {}x{}, {format:?}, {how} at {} %", size.width, size.height, self.percent());
        if self.view.is_cut() {
            let (left, top) = self.view.hidden();
            told.push_str(&format!(" from {left},{top} on"));
        }
        if self.divided > 1 {
            told.push_str(&format!(", read at 1/{} of its size", self.divided));
        }
        if self.view.turns() > 0 {
            told.push_str(&format!(", turned by {}", 90 * u32::from(self.view.turns())));
        }
        if let Some(place) = self.row.find(self.name()) {
            told.push_str(&format!(", {} of {}", place + 1, self.row.count()));
        }
        if self.is_full {
            told.push_str(", on the whole screen");
        }
        told
    }
}

/// The colours where a picture has holes, as they are in the look of now.
fn ground() -> [u32; 2] {
    GROUND.map(Color::to_native)
}

/// Another picture that is the same. Nothing if there is not enough memory for two.
fn copy_of(picture: &Picture) -> Option<Picture> {
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(picture.pixels.len()).ok()?;
    pixels.extend_from_slice(&picture.pixels);
    Some(Picture { pixels, ..*picture })
}

/// Why a file cannot be shown, for the tests.
fn in_english(why: &Why) -> String {
    match why {
        Why::Disk(error) => String::from(widgets::explain_in_english(*error)),
        Why::Picture(error) => error.to_string(),
    }
}

/// What "Open with" shows in the window.
impl Asker for Viewer {
    fn choose(&mut self, mut chooser: Chooser) -> Option<(usize, bool)> {
        let window = self.is_asked();
        let choice = chooser.run(&window, &mut |canvas| self.paint_behind(canvas));
        self.asked();
        choice
    }

    fn tell(&mut self, title: &str, text: &str) {
        self.ask(Dialog::message(title, text).warning());
    }

    fn kinds_changed(&mut self) {
        self.kinds.forget();
    }

    fn note(&mut self, line: &str) {
        test_line!("pictures", "{line}");
    }
}

/// The program: shows the picture it is started with, and the next one that is wanted,
/// until its window is closed.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("Pictures shows itself in a window, and the system has given it none."));
        return 1;
    };
    let mut viewer = Viewer::new(window);
    let named = env::arguments().find(|word| !word.is_empty());
    viewer.wanted = named.map(|file| path::normalize(&env::folder(), file));
    while !viewer.ended {
        // First what is seen, and then what is wanted after it.
        if mem::take(&mut viewer.is_to_print) {
            viewer.print();
            continue;
        }
        if let Some(file) = viewer.wanted.take() {
            viewer.open(file);
            continue;
        }
        viewer.refresh();
        let event = match viewer.due().into_iter().chain(viewer.rest_due()).min() {
            Some(due) => viewer.window.next_event_timeout(due.saturating_sub(time::uptime_ms())),
            None => Some(viewer.window.next_event()),
        };
        viewer.handle_all(event);
        if viewer.rest_due().is_some_and(|due| due <= time::uptime_ms()) {
            viewer.rest();
        }
        let is_wanted = !viewer.ended && viewer.wanted.is_none();
        if is_wanted && viewer.due().is_some_and(|due| due <= time::uptime_ms()) {
            viewer.step();
        }
    }
    0
}
