//! The Desktop: the program that draws the icons of the desktop.
//!
//! What is on the desktop is what is in the folder `/Home/Desktop`: every
//! file and every folder there is an icon. The program reads the folder,
//! follows what happens in it, and draws the icons into the background of
//! the screen, which the system gives to this program in place of a window
//! (`window: "desktop"` in the note below). Everything else on the screen
//! is the system's: the windows, the taskbar, the Menu.
//!
//! The icons stand in the cells of a grid (`duffos_desk::grid`), and the
//! registry keeps which icon stands in which cell
//! (`duffos_desk::places`). What an icon is, which picture it has, what
//! opening it does and what Cut, Copy, Paste, Delete and Properties do
//! with it is the same as in the File Explorer, because it is the same
//! code (`files`). Which icons are chosen is kept the way the File
//! Explorer keeps it for its list (`duffos_explorer::Selection`): one or
//! several, with a mark that the keys move.
//!
//! The icons are arranged with the mouse or with the keys: dragged to
//! other cells or into a folder, moved a cell at a time with Alt and the
//! arrow keys, chosen by a click, by a frame drawn on the empty desktop,
//! or with Shift, Ctrl and the arrow keys. A name is typed in place, under
//! the icon.
//!
//! An icon of the system has its name in the language of the user, as the Menu
//! has it (`shortcut::shown_label`); the file behind it is called the same in
//! every language.
//!
//! The program keeps no picture of the whole desktop: it draws the
//! rectangles that changed and hands each over. When it has something to
//! ask or to tell, the program Message shows that in a window of its own.
//!
//! One thing it does has nothing to do with icons: as long as it runs, it has the
//! computer look for new versions once a day (`daily.rs`).

#![no_std]
#![no_main]

extern crate alloc;

mod backup;
mod daily;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell;

use duffos_desk::grid::{Cell, Direction, Grid};
use duffos_desk::bin::{self, Emptied};
use duffos_desk::{places, shortcut, standard};
use duffos_explorer::drop::{Dropping, Wish};
use duffos_explorer::ops::{self, Halt};
use duffos_explorer::several::{self, Words};
use duffos_explorer::{Files, Selection, names};
use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::files::{self as fs, Metadata, WriteMode, path};
use duffos_sdk::follow::Follower;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, CELL_W};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent, Modifiers};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, TextField};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent, next_event};
use duffos_sdk::lang::{self, t, tf, tr, tr_name};
use duffos_sdk::programs::{self, Content};
use duffos_sdk::registry::{self, Value, Watch, system};
use duffos_sdk::system::{LogLevel, write_log};
use duffos_sdk::{clipboard, env, println, test_line, time};
use files::act::{self, Binned, Deleted, Pasted};
use files::ask::{self, Question};
use files::work::{FOLLOW_MS, Kind, Task, Work};
use files::{Disk, Kinds, Opening, stopped};

duffos_sdk::program! {
    main: main,
    id: "desktop",
    name: "Desktop",
    version: env!("CARGO_PKG_VERSION"),
    window: "desktop",
    icon: "desktop",
    single: "yes",
    about: "Draws the icons of the desktop: what is in the folder Desktop.",
}

/// The folder whose files and folders are the icons.
const FOLDER: &str = standard::FOLDER;
/// What that folder is called in a sentence.
const PLACE: &str = t!("on the desktop");
/// The same for a folder that an icon stands for.
const IN_THAT_FOLDER: &str = t!("in that folder");
/// Side of the picture of an icon.
const SIDE: i32 = icons::HUGE as i32;
/// Blank space above the picture, inside the cell.
const PICTURE_TOP: i32 = 8;
/// Blank space between the picture and the name.
const NAME_GAP: i32 = 5;
/// Height of a line of the name.
const NAME_LINE: i32 = 17;
/// The lines of a name that are shown.
const NAME_LINES: usize = 2;
/// How much of an icon shows while it goes with the pointer, of 255.
const CARRIED_OPACITY: u8 = 150;
/// Width and height of the field a name is typed into. It is wider than
/// a cell: a name is longer than the two short lines an icon shows.
const NAME_FIELD: (i32, i32) = (168, 26);
/// How long the program waits for something to happen before it looks
/// whether the folder, the registry or a question has something new.
const WATCH_MS: u64 = 300;
/// The folder is not read again sooner than this after it was read, however
/// much is going on on the disk.
const SETTLE_MS: u64 = 250;
/// What is over within this time is done before anything else happens on the desktop.
const AT_ONCE_MS: u64 = 300;
/// The Desktop does no more than so many things at the same time that take longer.
const MOST_JOBS: usize = 4;
/// How long the Desktop waits for them when it has to end. The system waits a little longer
/// for the Desktop.
const CLOSE_MS: u64 = 8000;
/// The background is drawn in pieces of at most this many pixels. A piece
/// of this size is small enough for the window to keep its picture from
/// one drawing to the next (`Window::draw_part`), and for the memory of
/// that picture to stay with the program. The Desktop therefore asks the
/// system for it once, when it starts: it is there for as long as the
/// system runs, and must not need new memory to draw again what it has
/// drawn before, least of all at the moment another program has taken
/// what was left.
const PIECE_PIXELS: i32 = 48 * 1024;
/// A rectangle that changed is drawn in pieces a little smaller than
/// that, so that none of them is larger than the largest piece of the
/// first drawing, whatever shape it has.
const CHANGED_PIXELS: i32 = PIECE_PIXELS - 1024;
/// An address at which no program has memory.
const NOWHERE: usize = 0x10;

/// An item that is not chosen itself: it shows a menu of its own.
const MORE: u16 = 0;
const OPEN: u16 = 1;
const SHOW_ICONS: u16 = 2;
const REFRESH: u16 = 3;
const OPEN_FOLDER: u16 = 4;
const CUT: u16 = 5;
const COPY: u16 = 6;
const PASTE: u16 = 7;
const RENAME: u16 = 8;
const DELETE: u16 = 9;
const PROPERTIES: u16 = 10;
const NEW_FOLDER: u16 = 11;
const NEW_TEXT_FILE: u16 = 12;
const ARRANGE_BY_NAME: u16 = 13;
const ARRANGE_BY_KIND: u16 = 14;
const SETTINGS: u16 = 15;
const EMPTY_BIN: u16 = 16;
const PASTE_SHORTCUT: u16 = 17;

/// One thing on the desktop.
struct Item {
    entry: Metadata,
    /// What the icon is called: the name of the file, and for a shortcut
    /// the name without its ending. The scenarios know it by this.
    label: String,
    /// What the user reads as its name: the label, but the name the thing has
    /// in the language in use if it is a shortcut that is called like it.
    title: String,
    /// The name as it is written below the picture, line by line.
    lines: Rc<[String]>,
    icon: Icon,
    /// It is a shortcut: the picture gets the mark of one.
    link: bool,
    /// It is a shortcut that leads nowhere: the mark is a warning.
    nowhere: bool,
    /// It is a shortcut to the Recycle Bin: what is dropped on it is
    /// deleted, and its picture shows whether the bin holds something.
    bin: bool,
    /// It was cut, and is on its way to where it will be pasted.
    leaving: bool,
    /// The cell the icon stands in; `None` if no cell was left for it.
    cell: Option<Cell>,
}

/// Everything about an icon that can be seen. One that is like another one in
/// this is painted like it, in the same cell.
#[derive(PartialEq, Eq)]
struct Look {
    cell: Cell,
    lines: Rc<[String]>,
    icon: Icon,
    link: bool,
    nowhere: bool,
    leaving: bool,
    chosen: bool,
    /// The mark is shown where it is not simply the one icon that is chosen:
    /// that is where the keys go on from.
    marked: bool,
    hovered: bool,
    /// What is dragged would go into this one, or be opened by it.
    takes: bool,
    /// The name is written below the picture. It is in a field while it is
    /// typed.
    named: bool,
}

/// The name of an icon as it is written below the picture: in lines that
/// fit into a cell, [`NAME_LINES`] at most. Dots at the end stand for what
/// is left out.
fn lines_of(label: &str) -> Rc<[String]> {
    let columns = duffos_desk::grid::name_columns(label, CELL_W as i32);
    let mut lines = widgets::wrap(label, columns);
    if lines.len() > NAME_LINES {
        lines.truncate(NAME_LINES);
        if let Some(last) = lines.last_mut() {
            let kept: String = last.chars().take(columns - 3).collect();
            *last = format!("{}...", kept.trim_end());
        }
    }
    lines.into()
}

/// Whether the thing with this name is among those that were cut.
fn is_leaving(cut: &[String], name: &str) -> bool {
    !cut.is_empty() && {
        let full = path::join(FOLDER, name);
        cut.iter().any(|other| other.eq_ignore_ascii_case(&full))
    }
}

/// What the user reads as the name of the icon of an entry with this label.
fn title_of(kinds: &mut Kinds, entry: &Metadata, label: &str) -> String {
    match kinds.thing_of(FOLDER, entry) {
        Some(thing) => shortcut::shown_label(label, &thing),
        None => String::from(label),
    }
}

/// What the left button of the mouse is doing while it is held.
enum Drag {
    Nothing,
    /// It went down on an icon. Once the pointer has gone far enough, the
    /// icons that are chosen go with it.
    Icons {
        /// The icon under the pointer when the button went down.
        grabbed: usize,
        from: (i32, i32),
        moving: bool,
        /// The icon was one of several that were chosen: if nothing is
        /// dragged, it is chosen alone when the button is let go.
        alone: bool,
        /// The system carries the icons, to wherever they are let go, in
        /// this window or in another: what the mouse does comes from it
        /// (`DragOver`, `Drop`, `DragEnd`), no more as moves of the
        /// pointer and the release of the button.
        carried: bool,
    },
    /// It went down on the empty desktop: a frame is drawn from there,
    /// and what it touches is chosen.
    Frame {
        from: (i32, i32),
        to: (i32, i32),
        /// What was chosen before and stays chosen: Ctrl was held.
        kept: Vec<usize>,
    },
    /// It went down in the field a name is typed into.
    Name,
}

/// Where the things that are dragged would go if the button were let go
/// now, as the desktop shows it.
#[derive(Clone, PartialEq, Eq)]
enum Drop {
    Nowhere,
    /// Into the folder of this icon.
    Into(usize),
    /// To the program of this icon, which opens them.
    Open(usize),
    /// To other cells: each icon that moves, and its new cell.
    Cells(Vec<(usize, Cell)>),
    /// Things from elsewhere would stand from this cell on.
    From(Cell),
}

/// What letting go of things that are carried here would do: things from
/// another window, and icons of the desktop with the key for a copy held.
/// (Icons of the desktop that are dragged without that key go to other places
/// on it: [`View::drop_at`].)
enum Landing {
    /// Nothing takes them here.
    Nothing,
    /// They go into the folder of this icon; the Recycle Bin is one.
    Folder { index: usize, folder: String, dropping: Dropping },
    /// They are opened with the program of this icon.
    Program { index: usize },
    /// They come to the desktop, moved or as copies, and stand in this
    /// cell and the free ones after it.
    Desktop { cell: Option<Cell>, dropping: Dropping },
    /// They lie on the desktop already: their icons go to this cell and
    /// the free ones after it.
    Places { cell: Cell },
}

/// A name that is being typed under an icon.
struct Naming {
    /// The name the file has.
    name: String,
    /// The name that was in the field at first: with that one, nothing is
    /// changed.
    title: String,
    /// It is a shortcut: what is typed is its name without the ending.
    link: bool,
    field: TextField,
}

/// Work with files that goes on while the desktop is used.
struct Job {
    work: Work<Outcome, Disk>,
    /// What it brings onto the desktop, if it does.
    coming: Option<Coming>,
    /// The names of what was chosen when it was begun.
    chosen: Vec<String>,
}

/// Work that is over, and what is needed to show what came of it.
struct Over {
    outcome: Outcome,
    was_stopped: bool,
    coming: Option<Coming>,
    chosen: Vec<String>,
}

/// Things that come onto the desktop.
struct Coming {
    /// They stand in this cell and in the free ones that follow it.
    cell: Option<Cell>,
    /// What they are called where they come from, and here unless the name is taken.
    names: Vec<String>,
    /// The names of those that have been given their cells.
    placed: Vec<String>,
    /// The paths of what was cut to be pasted here.
    cut: Vec<String>,
}

impl Coming {
    fn to(cell: Option<Cell>, paths: &[String]) -> Self {
        Self { cell, names: act::names_in(paths).into_iter().map(String::from).collect(), placed: Vec::new(), cut: Vec::new() }
    }
}

/// What work with files came to. The numbers are how many things there were to be done.
enum Outcome {
    /// Things were to go into the folder `into`: pasted, or let go over it.
    Put { into: String, is_paste: bool, pasted: Pasted },
    Binned(Binned, usize),
    Deleted(Deleted, usize),
    Emptied(Emptied),
    /// It was only counted how much there is, and this is to be shown.
    Counted(Notice),
    /// There is nothing in the Recycle Bin that could be deleted.
    BinIsEmpty,
    /// The Recycle Bin takes these without a question.
    ForBin(Vec<String>),
}

/// Something for the program Message to show.
enum Notice {
    /// Something went wrong.
    Tell(Words),
    Facts(Words),
    Ask(Words, Pending),
}

/// What there is to know about something, line by line.
fn facts_in_words(facts: &[(&str, String)]) -> Notice {
    let lines: Vec<String> = facts.iter().map(|(what, fact)| format!("{what}: {fact}")).collect();
    Notice::Facts(Words::new(tr("Properties"), lines.join("\n")))
}

/// What the answer to the question on the screen decides.
enum Pending {
    Nothing,
    /// Whether the things at these paths are deleted for good.
    Delete(Vec<String>),
    /// Whether the things at these paths go to the Recycle Bin.
    Bin(Vec<String>),
    /// Whether the Recycle Bin is emptied.
    Empty,
}

impl Pending {
    /// The answers there are, in English. The first one is the one that does something.
    fn answers(&self) -> [&'static str; 2] {
        match self {
            Self::Bin(_) => several::NOWHERE_ANSWERS,
            Self::Empty => [t!("Empty"), t!("Cancel")],
            Self::Delete(_) | Self::Nothing => [t!("Delete"), t!("Cancel")],
        }
    }
}

/// The rectangle between two points, both of them inside it.
fn frame_of(from: (i32, i32), to: (i32, i32)) -> Rect {
    Rect::new(from.0.min(to.0), from.1.min(to.1), (from.0 - to.0).abs() + 1, (from.1 - to.1).abs() + 1)
}

/// The four sides of a frame, each a line of pixels.
fn sides_of(frame: Rect) -> [Rect; 4] {
    [
        Rect::new(frame.x, frame.y, frame.w, 1),
        Rect::new(frame.x, frame.bottom() - 1, frame.w, 1),
        Rect::new(frame.x, frame.y, 1, frame.h),
        Rect::new(frame.right() - 1, frame.y, 1, frame.h),
    ]
}

struct View {
    window: Rc<Window>,
    /// The size of the background.
    size: (usize, usize),
    grid: Grid,
    /// The colour of the desktop.
    backdrop: Color,
    /// The icons are shown: the switch in Settings.
    shown: bool,
    /// The icons, in the order of their cells: down the first column, then
    /// down the next. The ones without a cell come last.
    items: Vec<Item>,
    /// How many icons no cell was left for.
    hidden: usize,
    /// Which icons are chosen, and where the mark is, by their numbers in
    /// `items`.
    selection: Selection,
    /// What the test scenarios were last told is chosen.
    told: String,
    /// What the test scenarios were last told about where the icons stand.
    told_places: String,
    /// The icon the pointer is over.
    hovered: Option<usize>,
    /// The desktop has the keyboard.
    focused: bool,
    drag: Drag,
    drop: Drop,
    /// How far the pointer has taken the icons that are dragged on the
    /// desktop, in pixels: they are shown that far from their cells, faint,
    /// until they are let go. `None` while none are on their way here.
    going: Option<(i32, i32)>,
    /// The last icon that was asked whether things can be dropped on it,
    /// and the folder it takes them into.
    asked: Option<(usize, Option<String>)>,
    /// The same for the program that opens what is dropped on an icon.
    asked_program: Option<(usize, Option<String>)>,
    /// What the system carries over the desktop from elsewhere: the paths,
    /// and whether a program can be handed all of them. Asked for once,
    /// when it comes.
    carried: Option<(Vec<String>, bool)>,
    /// Where the pointer has carried things over the desktop, what the keys
    /// say is to be done with them, and whether they come from here; `None`
    /// while nothing is carried over it.
    over: Option<(i32, i32, Wish, bool)>,
    /// What the test scenarios were last told letting go would do.
    told_over: String,
    /// The name that is being typed.
    naming: Option<Naming>,
    /// The cell the menu of the desktop was opened in: where a new thing
    /// is put, if the cell is free.
    wanted: Option<Cell>,
    kinds: Kinds,
    /// Says when what the icons are read from may be something else by now.
    follower: Follower,
    /// The places the registry keeps are followed as well.
    places: Option<Watch>,
    /// When the folder was last read, or was last asked whether it has to be.
    read_at: u64,
    /// The folder has to be read again.
    stale: bool,
    /// What the registry says about the desktop is followed with these: what holds for the
    /// computer, and what the user has set otherwise.
    settings: Vec<Watch>,
    /// What the registry says about the kinds of files, likewise.
    types: Option<Watch>,
    /// The question that is on the screen, if one is.
    question: Option<Question>,
    pending: Pending,
    /// What comes after it.
    waiting: Vec<Notice>,
    /// The work that goes on, and what is over but was not shown yet.
    jobs: Vec<Job>,
    over_jobs: Vec<Over>,
    /// The rectangles that have to be drawn again.
    changed: Vec<Rect>,
    /// Everything has to be drawn again.
    all_changed: bool,
    /// The Recycle Bin holds something, and its icon shows it.
    bin_full: bool,
    /// How often the folder was read, and how many pixels were drawn since the
    /// last time: for the scenarios.
    reads: u64,
    pixels: cell::Cell<u64>,
}

impl View {
    // --- What is on the desktop ----------------------------------------------

    /// The places the registry keeps: a cell, and the name that stands in
    /// it.
    fn kept_places() -> Vec<(Cell, String)> {
        let mut kept = Vec::new();
        for (key, value) in registry::list(places::BRANCH).unwrap_or_default() {
            let cell = places::cell_of_key(&key).or_else(|| places::cell_of(&key));
            if let (Some(cell), Value::Text(name)) = (cell, value) {
                kept.push((cell, name));
            }
        }
        kept
    }

    /// Writes down that a thing stands in a cell.
    fn keep_place(cell: Cell, name: &str) {
        if let Err(error) = registry::write(&places::key(cell), &Value::Text(String::from(name))) {
            test_line!("icons", "the place of {name} could not be kept: {}", error.message());
        }
    }

    /// Makes the icons that stand without a kept place keep the cells they
    /// are in, so that something new, or an icon that is moved, does not
    /// move them.
    fn keep_places(&self) {
        self.keep_places_of(|_| true);
    }

    /// The same for the icons of the things that `still` are there. A cell
    /// that is kept already is left to the name it is kept for: the icon
    /// in it may be one that was given that name a moment ago.
    fn keep_places_of(&self, still: impl Fn(&str) -> bool) {
        let kept = Self::kept_places();
        for item in &self.items {
            let Some(cell) = item.cell else {
                continue;
            };
            if !still(&item.entry.name) || kept.iter().any(|(taken, name)| *taken == cell || *name == item.entry.name) {
                continue;
            }
            Self::keep_place(cell, &item.entry.name);
        }
    }

    /// Reads the folder and works out where every icon stands. What was
    /// chosen stays chosen, by its name. What looks different then is drawn
    /// again, and nothing else.
    fn read(&mut self) {
        self.reads += 1;
        test_line!("icons", "read {} times, {} pixels drawn since the last time", self.reads, self.pixels.replace(0));
        let field = self.naming.as_ref().map(|naming| naming.field.rect());
        let before = self.looks();
        self.read_items();
        let after = self.looks();
        let gone = before.iter().filter(|look| !after.contains(look));
        let new = after.iter().filter(|look| !before.contains(look));
        for look in gone.chain(new) {
            if let Some(rect) = self.rect_of(look.cell) {
                self.change(rect);
            }
        }
        if let Some(field) = field.filter(|_| self.naming.is_none()) {
            self.change(field);
        }
    }

    fn read_items(&mut self) {
        // Asked before anything is read: a change that comes in the middle
        // must not be missed.
        self.follower.look_at([FOLDER, bin::FOLDER]);
        self.kinds.have_news();
        self.read_at = time::uptime_ms();
        self.stale = false;
        self.asked = None;
        self.asked_program = None;
        let (entries, missing) = match fs::list_readable(FOLDER) {
            Ok(mut listing) => {
                // What the Desktop moves here from another disk gets its name once it is all there.
                let is_coming = |job: &Job| job.coming.is_some();
                if self.jobs.iter().any(is_coming) {
                    listing.entries.retain(|entry| !ops::is_unfinished(&entry.name));
                }
                if let Some(why) = listing.missing {
                    self.follower.was_refused(why);
                }
                (listing.entries, listing.missing)
            }
            Err(error) => {
                self.follower.was_refused(error);
                test_line!("icons", "{FOLDER} could not be read: {}", widgets::explain_in_english(error));
                // The places stay as they are kept: the folder may be back.
                self.items.clear();
                self.hidden = 0;
                self.selection.clear();
                self.told = self.told_now();
                self.hovered = None;
                self.naming = None;
                return;
            }
        };
        let mut names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
        standard::put_in_order(&mut names);
        // What stands on the desktop keeps its cell when something new
        // comes, and when something goes: an icon that took a free cell
        // does not move up into the one before it that has become free.
        let known = |name: &String| self.items.iter().any(|item| item.entry.name == *name);
        let gone = self.items.iter().any(|item| !names.contains(&item.entry.name));
        if !self.items.is_empty() && (gone || !names.iter().all(known)) {
            self.keep_places_of(|name| names.iter().any(|other| other == name));
        }
        // What is being brought here stands where it was let go, from the moment on that it is
        // there.
        let mut jobs = core::mem::take(&mut self.jobs);
        for coming in jobs.iter_mut().filter_map(|job| job.coming.as_mut()) {
            let is_new = |name: &&String| coming.names.contains(name) && !self.items.iter().any(|item| item.entry.name == **name);
            let new: Vec<String> = names.iter().filter(is_new).cloned().collect();
            if let Some(cell) = coming.cell.filter(|_| !new.is_empty()) {
                self.stand_from(cell, &new);
            }
            coming.placed.extend(new);
        }
        self.jobs = jobs;
        // What is written there from here on is news.
        if let Some(watch) = &mut self.places {
            let _ = watch.wait(0);
        }
        let kept = Self::kept_places();
        let layout = {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let kept: Vec<(Cell, &str)> = kept.iter().map(|(cell, name)| (*cell, name.as_str())).collect();
            places::lay_out(&self.grid, &names, &kept)
        };
        if let Some(why) = missing {
            // What is not to be seen keeps its place: a repair may bring it back.
            test_line!("icons", "{FOLDER} is not shown whole ({why})");
        } else {
            for cell in &layout.stale {
                let _ = registry::remove(&places::key(*cell));
            }
        }
        // The Recycle Bin shows whether something is in it.
        let bin_full = bin::holds(&mut Disk, &mut |folder| self.follower.and_at(folder));
        if bin_full != self.bin_full {
            self.bin_full = bin_full;
            test_line!("icons", "the Recycle Bin {}", if bin_full { "holds something" } else { "is empty" });
        }
        let cut = Self::cut_away();
        let mut items = Vec::with_capacity(names.len());
        for (index, name) in names.iter().enumerate() {
            let Some(entry) = entries.iter().find(|entry| entry.name == *name) else {
                continue;
            };
            let link = !entry.is_dir && self.kinds.of(name).kind.content == Content::Shortcut;
            let label = String::from(if link { shortcut::label(name) } else { name.as_str() });
            let icon = self.kinds.icon_of(FOLDER, entry);
            // A shortcut with the picture of the bin is asked where it
            // leads: only the one that leads to the bin is the bin.
            let to_bin = link
                && matches!(icon, Icon::Bin)
                && matches!(
                    files::opening_of(&mut self.kinds, &path::join(FOLDER, name), entry),
                    Ok(Opening::Folder(folder)) if folder.eq_ignore_ascii_case(bin::FOLDER)
                );
            let title = title_of(&mut self.kinds, entry, &label);
            items.push(Item {
                lines: lines_of(&title),
                label,
                title,
                icon: if to_bin && bin_full { Icon::BinFull } else { icon },
                link,
                bin: to_bin,
                nowhere: self.kinds.leads_nowhere(FOLDER, entry),
                leaving: is_leaving(&cut, name),
                cell: layout.shown.get(index).copied().flatten(),
                entry: entry.clone(),
            });
        }
        // The scenarios are told the icons in the order of their names, as
        // they were before icons could be moved.
        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        let hidden = layout.hidden();
        test_line!(
            "icons",
            "{FOLDER}: {} {} ({}){}",
            labels.len(),
            if labels.len() == 1 { "icon" } else { "icons" },
            labels.join(", "),
            if hidden == 0 { String::new() } else { format!("; no cell is left for {hidden} of them") }
        );
        let nowhere: Vec<&str> = items.iter().filter(|item| item.nowhere).map(|item| item.label.as_str()).collect();
        if !nowhere.is_empty() {
            test_line!("icons", "shortcuts that lead nowhere: {}", nowhere.join(", "));
        }
        // The pictures that programs draw for themselves.
        let drawn: Vec<&str> = items.iter().filter(|item| item.icon.name().is_none()).map(|item| item.label.as_str()).collect();
        if !drawn.is_empty() {
            test_line!("icons", "with a picture of their own: {}", drawn.join(", "));
        }
        // From here on they are in the order of their cells: that is the
        // order a Shift goes through them in.
        items.sort_by_key(|item| (item.cell.is_none(), item.cell));
        let before = core::mem::replace(&mut self.items, items);
        let items = &self.items;
        self.selection = self.selection.carried(|index| {
            let name = &before.get(index)?.entry.name;
            items.iter().position(|item| item.entry.name == *name)
        });
        self.hidden = hidden;
        // The pointer is where it was, whatever stands there now.
        let under = self.hovered.and_then(|index| before.get(index)?.cell);
        self.hovered = under.and_then(|cell| self.item_in(cell));
        // Where each icon stands, in the order of the cells, when that is
        // not what was told last.
        if env::is_test() {
            let stand: Vec<String> = self
                .items
                .iter()
                .map(|item| match item.cell {
                    Some(cell) => format!("{} {}", item.label, places::name_of(cell)),
                    None => format!("{} nowhere", item.label),
                })
                .collect();
            let stand = stand.join(", ");
            if stand != self.told_places {
                test_line!("icons", "they stand at: {stand}");
                self.told_places = stand;
            }
        }
        // A change of what is chosen that comes from the folder is not
        // told: the scenarios see what the folder holds.
        self.told = self.told_now();
        if let Some(naming) = &self.naming
            && !self.items.iter().any(|item| item.entry.name == naming.name)
        {
            self.naming = None;
        }
    }

    /// Gives the icons the names they have in the language in use now.
    fn name_items(&mut self) {
        for item in &mut self.items {
            item.title = title_of(&mut self.kinds, &item.entry, &item.label);
            item.lines = lines_of(&item.title);
        }
    }

    /// The paths of what was cut and waits to be pasted somewhere.
    fn cut_away() -> Vec<String> {
        match clipboard::files() {
            Some((paths, true)) => paths,
            _ => Vec::new(),
        }
    }

    /// Notes which icons were cut, here or in another window, and which are not on the clipboard any more.
    fn mark_leaving(&mut self) {
        let cut = Self::cut_away();
        for index in 0..self.items.len() {
            let leaving = is_leaving(&cut, &self.items[index].entry.name);
            if leaving != self.items[index].leaving {
                self.items[index].leaving = leaving;
                self.change_item(Some(index));
            }
        }
    }

    /// Reads what the registry says about the desktop. Returns whether it
    /// says something else than before.
    fn read_settings(&mut self) -> bool {
        let (settings, _) = system::read(|key| registry::read(key).ok().flatten());
        let backdrop = theme::backdrop(settings.backdrop);
        let changed = backdrop != self.backdrop || settings.desktop_icons != self.shown;
        self.backdrop = backdrop;
        self.shown = settings.desktop_icons;
        changed
    }

    // --- Drawing ---------------------------------------------------------------

    /// The rectangle of a cell on the background.
    fn rect_of(&self, cell: Cell) -> Option<Rect> {
        self.grid.area(cell).map(|area| Rect::new(area.x, area.y, area.width, area.height))
    }

    /// The rectangle of the cell an icon stands in.
    fn rect_of_item(&self, index: usize) -> Option<Rect> {
        self.items.get(index).and_then(|item| item.cell).and_then(|cell| self.rect_of(cell))
    }

    /// The icon that stands in a cell.
    fn item_in(&self, cell: Cell) -> Option<usize> {
        self.items.iter().position(|item| item.cell == Some(cell))
    }

    /// The icon at a point of the background.
    fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.shown {
            return None;
        }
        self.grid.cell_at(x, y).and_then(|cell| self.item_in(cell))
    }

    /// Where the field for the name of the icon in a cell is: under the
    /// picture, as wide as a name needs, and inside the desktop.
    fn name_rect(&self, cell: Rect) -> Rect {
        let (width, height) = NAME_FIELD;
        let most = (self.size.0 as i32 - width).max(0);
        let x = (cell.x + (cell.w - width) / 2).clamp(0, most);
        Rect::new(x, cell.y + 2 + PICTURE_TOP + SIDE + NAME_GAP - 5, width, height)
    }

    /// How an icon looks now; `None` if no cell was left for it.
    fn look_of(&self, index: usize) -> Option<Look> {
        let item = self.items.get(index)?;
        Some(Look {
            cell: item.cell?,
            lines: item.lines.clone(),
            icon: item.icon,
            link: item.link,
            nowhere: item.nowhere,
            leaving: item.leaving,
            chosen: self.selection.is_chosen(index),
            marked: self.focused && self.selection.mark() == Some(index) && self.selection.single() != Some(index),
            hovered: self.hovered == Some(index),
            takes: self.drop == Drop::Into(index) || self.drop == Drop::Open(index),
            named: !self.naming.as_ref().is_some_and(|naming| naming.name == item.entry.name),
        })
    }

    /// How all of them look, as far as they are shown.
    fn looks(&self) -> Vec<Look> {
        let count = if self.shown { self.items.len() } else { 0 };
        (0..count).filter_map(|index| self.look_of(index)).collect()
    }

    /// Paints one icon into its cell.
    fn paint_item(&self, painter: &mut Painter<'_, '_>, look: &Look, cell: Rect) {
        // A little room between the marks of two icons that are neighbours; at
        // the sides, a name that fills the cell needs that room itself.
        let inside = cell.inset(2);
        let full = look.lines.iter().any(|line| font::text_width(line) > inside.w);
        let cell = if full { Rect::new(cell.x, inside.y, cell.w, inside.h) } else { inside };
        // Fainter while the keyboard is elsewhere.
        let (fill, line) = if self.focused { (46, 120) } else { (24, 60) };
        if look.takes {
            painter.panel(
                cell,
                theme::RADIUS_CONTROL,
                self.backdrop.blend(theme::ACCENT, 90),
                self.backdrop.blend(theme::ACCENT_MARK, 200),
            );
        } else if look.chosen {
            painter.panel(
                cell,
                theme::RADIUS_CONTROL,
                self.backdrop.blend(theme::ACCENT, fill),
                self.backdrop.blend(theme::ACCENT_MARK, if look.marked { 220 } else { line }),
            );
        } else if look.marked {
            painter.stroke(cell, theme::RADIUS_CONTROL, self.backdrop.blend(theme::ACCENT_MARK, 220));
        } else if look.hovered {
            painter.round(cell, theme::RADIUS_CONTROL, self.backdrop.blend(theme::SURFACE, 130));
        }
        // What was cut is on its way out of here, and looks it.
        let ink = if look.leaving { self.backdrop.blend(theme::TEXT, 110) } else { theme::TEXT };
        self.paint_look(painter, look, cell, ink, None);
    }

    /// Paints the picture of an icon and, unless that is in a field, its name:
    /// into the part of a cell that the mark of a chosen icon fills. With an
    /// `opacity` both are faint, and what is below them shows through: an
    /// icon that goes with the pointer.
    fn paint_look(&self, painter: &mut Painter<'_, '_>, look: &Look, cell: Rect, ink: Color, opacity: Option<u8>) {
        let x = cell.x + (cell.w - SIDE) / 2;
        let y = cell.y + PICTURE_TOP;
        let mut picture = |icon: Icon, size: usize, x: i32, y: i32| match opacity {
            Some(opacity) => painter.icon_faint(icon, size, x, y, ink, opacity),
            None => painter.icon(icon, size, x, y, ink),
        };
        picture(look.icon, icons::HUGE, x, y);
        if look.link {
            // The mark of a shortcut, in the lower left corner of the
            // picture: an arrow, or a warning where it leads nowhere.
            let small = icons::SMALL as i32;
            let mark = if look.nowhere { Icon::Warning } else { Icon::Shortcut };
            picture(mark, icons::SMALL, x - 2, y + SIDE - small + 2);
        }
        if !look.named {
            return;
        }
        let ink = match opacity {
            Some(opacity) => self.backdrop.blend(ink, opacity),
            None => ink,
        };
        for (row, line) in look.lines.iter().enumerate() {
            painter.text(
                cell.x + (cell.w - font::text_width(line)) / 2,
                y + SIDE + NAME_GAP + row as i32 * NAME_LINE,
                line,
                ink,
            );
        }
    }

    /// Draws one rectangle of the background: the colour, the icons whose
    /// cells reach into it, and what lies over them while the mouse or the
    /// keyboard is at work.
    fn draw_rect(&self, rect: Rect) {
        self.pixels.set(self.pixels.get() + (rect.w * rect.h) as u64);
        self.window.draw_part(rect, |painter| {
            painter.fill(rect, self.backdrop);
            if !self.shown {
                return;
            }
            for index in 0..self.items.len() {
                if let Some(cell) = self.rect_of_item(index)
                    && !cell.intersect(&rect).is_empty()
                    && let Some(look) = self.look_of(index)
                {
                    self.paint_item(painter, &look, cell);
                }
            }
            // The icons that are dragged, as far from their cells as the
            // pointer has taken them: faint, over whatever stands there.
            if let Some((across, down)) = self.going {
                for &index in self.selection.chosen() {
                    if let Some(cell) = self.rect_of_item(index).map(|cell| cell.translate(across, down))
                        && !cell.intersect(&rect).is_empty()
                        && let Some(look) = self.look_of(index)
                    {
                        self.paint_look(painter, &look, cell.inset(2), theme::TEXT, Some(CARRIED_OPACITY));
                    }
                }
            }
            // The cell things from elsewhere would stand in.
            if let Drop::From(cell) = &self.drop
                && let Some(cell) = self.rect_of(*cell)
                && !cell.intersect(&rect).is_empty()
            {
                painter.stroke(cell.inset(2), theme::RADIUS_CONTROL, self.backdrop.blend(theme::ACCENT_MARK, 200));
            }
            // The frame that is being drawn.
            if let Drag::Frame { from, to, .. } = &self.drag {
                let frame = frame_of(*from, *to);
                if !frame.intersect(&rect).is_empty() {
                    painter.stroke(frame, 0, self.backdrop.blend(theme::ACCENT_MARK, 220));
                }
            }
            // The name that is being typed.
            if let Some(naming) = &self.naming
                && !naming.field.rect().intersect(&rect).is_empty()
            {
                naming.field.paint(painter);
            }
        });
    }

    /// Draws the whole background, in pieces of [`PIECE_PIXELS`] at most:
    /// bands as high as a row of cells, each cut into as many pieces as it
    /// takes. The program never holds more than one piece of it.
    fn draw_all(&self) {
        let (width, height) = (self.size.0 as i32, self.size.1 as i32);
        let band = duffos_desk::grid::CELL.1;
        // The first band ends where the first row of cells ends, and is the
        // highest: its pieces are the largest, and every later one fits
        // into the memory of the first.
        let first = duffos_desk::grid::MARGIN + band;
        let piece = (PIECE_PIXELS / first).max(1);
        let mut y = 0;
        while y < height {
            let bottom = if y == 0 { first } else { y + band }.min(height);
            let mut x = 0;
            while x < width {
                let right = (x + piece).min(width);
                self.draw_rect(Rect::new(x, y, right - x, bottom - y));
                x = right;
            }
            y = bottom;
        }
    }

    /// Draws a rectangle that changed, in pieces that are no larger than
    /// those of [`Self::draw_all`].
    fn draw_changed(&self, rect: Rect) {
        let rect = rect.intersect(&Rect::new(0, 0, self.size.0 as i32, self.size.1 as i32));
        if rect.is_empty() {
            return;
        }
        let rows = (CHANGED_PIXELS / rect.w).max(1);
        let mut y = rect.y;
        while y < rect.bottom() {
            let bottom = (y + rows).min(rect.bottom());
            self.draw_rect(Rect::new(rect.x, y, rect.w, bottom - y));
            y = bottom;
        }
    }

    /// Notes that a rectangle of the background looks different now. It
    /// is drawn when everything that has piled up has been looked at
    /// ([`Self::show`]).
    fn change(&mut self, rect: Rect) {
        if !rect.is_empty() && !self.changed.contains(&rect) {
            self.changed.push(rect);
        }
    }

    /// Notes that the cell of an icon looks different now.
    fn change_item(&mut self, index: Option<usize>) {
        if let Some(rect) = index.and_then(|index| self.rect_of_item(index)) {
            self.change(rect);
        }
    }

    /// Notes that what a drop would do looks different now: `drop` is
    /// what it was, or what it becomes.
    fn change_drop(&mut self, drop: &Drop) {
        match drop {
            Drop::Nowhere => {}
            Drop::Into(index) | Drop::Open(index) => self.change_item(Some(*index)),
            Drop::From(cell) => {
                if let Some(rect) = self.rect_of(*cell) {
                    self.change(rect);
                }
            }
            // Nothing marks the cells the dragged icons would stand in:
            // the icons themselves are shown on their way there.
            Drop::Cells(_) => {}
        }
    }

    /// Shows the icons that are dragged this far from their cells, where
    /// the pointer has taken them; `None` shows them no more.
    fn go_with(&mut self, by: Option<(i32, i32)>) {
        if by == self.going {
            return;
        }
        let before = core::mem::replace(&mut self.going, by);
        let cells: Vec<Rect> = self.selection.chosen().iter().filter_map(|&index| self.rect_of_item(index)).collect();
        for cell in cells {
            let was = before.map(|(across, down)| cell.translate(across, down));
            let is = by.map(|(across, down)| cell.translate(across, down));
            match (was, is) {
                // From one move of the pointer to the next the two lie
                // over each other: drawn as one piece.
                (Some(was), Some(is)) if !was.intersect(&is).is_empty() => self.change(was.union(&is)),
                (was, is) => {
                    for rect in [was, is].into_iter().flatten() {
                        self.change(rect);
                    }
                }
            }
        }
    }

    /// Brings to the screen what has changed.
    fn show(&mut self) {
        let changed = core::mem::take(&mut self.changed);
        if core::mem::take(&mut self.all_changed) {
            self.draw_all();
        } else {
            for rect in changed {
                self.draw_changed(rect);
            }
        }
    }

    // --- Choosing ----------------------------------------------------------------

    /// What the test scenarios are told is chosen. For one icon, and for
    /// none, these are the words the system used while it drew the icons
    /// itself.
    fn told_now(&self) -> String {
        let label = |index: usize| self.items.get(index).map_or("?", |item| item.label.as_str());
        match (self.selection.single(), self.selection.mark()) {
            (Some(one), Some(mark)) if one == mark => format!("icon {} selected", label(one)),
            (None, None) if self.selection.is_empty() => String::from("no icon selected"),
            _ => format!("icons selected: {}", self.selection.describe(label)),
        }
    }

    /// After what is chosen may have changed: `before` is what it was.
    /// The icons that look different are drawn again, and the scenarios
    /// are told.
    fn chosen_changed(&mut self, before: &Selection) {
        if *before == self.selection {
            return;
        }
        for index in 0..self.items.len() {
            let touched = |selection: &Selection| selection.is_chosen(index) || selection.mark() == Some(index);
            if touched(before) || touched(&self.selection) {
                self.change_item(Some(index));
            }
        }
        let told = self.told_now();
        if told != self.told {
            test_line!("desktop", "{told}");
            self.told = told;
        }
    }

    /// Does something to what is chosen, and shows what came of it.
    fn choose(&mut self, how: impl FnOnce(&mut Selection)) {
        let before = self.selection.clone();
        how(&mut self.selection);
        self.chosen_changed(&before);
    }

    /// Chooses the icons of the things with these names, and no others.
    fn choose_names(&mut self, names: &[String]) {
        let found: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| names.iter().any(|name| name.eq_ignore_ascii_case(&item.entry.name)))
            .map(|(index, _)| index)
            .collect();
        self.choose(|selection| selection.set(&found));
    }

    /// The entries of the icons that are chosen, in the order of their
    /// cells.
    fn chosen_entries(&self) -> Vec<Metadata> {
        self.selection.chosen().iter().filter_map(|&index| self.items.get(index)).map(|item| item.entry.clone()).collect()
    }

    /// The names of what is chosen.
    fn chosen_names(&self) -> Vec<String> {
        self.chosen_entries().into_iter().map(|entry| entry.name).collect()
    }

    /// An arrow key: to the next icon in a direction. Alone it chooses
    /// the icon it comes to; with Shift, everything from where the Shift
    /// began to there, in the order of the cells; with Ctrl it moves the
    /// mark and leaves what is chosen. With no mark, the first icon is the
    /// one it comes to.
    fn step(&mut self, direction: Direction, held: Modifiers) {
        let cells: Vec<Cell> = self.items.iter().filter_map(|item| item.cell).collect();
        let from = self.selection.mark().and_then(|index| self.items.get(index)).and_then(|item| item.cell);
        let to = match from {
            Some(from) => Grid::neighbour(from, direction, &cells),
            None => self.grid.order().find(|cell| cells.contains(cell)),
        };
        let Some(index) = to.and_then(|cell| self.item_in(cell)) else {
            return;
        };
        self.choose(|selection| {
            if held.shift {
                selection.extend(index);
            } else if held.ctrl {
                selection.mark_at(index);
            } else {
                selection.only(index);
            }
        });
    }

    /// A letter or a digit: to the next icon whose name begins with it,
    /// from the mark on and round again.
    fn jump_to(&mut self, typed: char) {
        let begins = |item: &Item| item.title.chars().next().is_some_and(|first| first.to_lowercase().eq(typed.to_lowercase()));
        let count = self.items.len();
        let start = self.selection.mark().map_or(0, |mark| mark + 1);
        let found = (0..count).map(|step| (start + step) % count).find(|&index| self.items[index].cell.is_some() && begins(&self.items[index]));
        if let Some(index) = found {
            self.choose(|selection| selection.only(index));
        }
    }

    // --- Telling and asking ----------------------------------------------------------

    /// Takes the question that is on the screen off it: nobody waits for
    /// its answer any more.
    fn withdraw(&mut self) {
        if let Some(question) = self.question.take() {
            question.withdraw();
        }
        self.pending = Pending::Nothing;
    }

    /// Shows something the user has to know: with the sign for something
    /// that went wrong, or without.
    fn show_words(&mut self, title: &str, text: &str, warning: bool) {
        test_line!("icons", "tells: {title}: {}", text.replace('\n', " / "));
        self.withdraw();
        match ask::tell(title, text, warning) {
            Ok(question) => self.question = Some(question),
            Err(error) => test_line!("icons", "that could not be shown: {error}"),
        }
    }

    /// Asks something. What the answers mean is what is `pending` then.
    fn ask(&mut self, words: &Words, pending: Pending) {
        test_line!("icons", "asks: {}: {}", words.title, words.text);
        self.withdraw();
        match ask::ask(&words.title, &words.text, &pending.answers().map(tr), true) {
            Ok(question) => {
                self.question = Some(question);
                self.pending = pending;
            }
            Err(error) => test_line!("icons", "that could not be asked: {error}"),
        }
    }

    /// Shows something in place of what was shown before.
    fn bring_up(&mut self, notice: Notice) {
        match notice {
            Notice::Tell(words) => self.tell(&words.title, &words.text),
            Notice::Facts(words) => self.show_words(&words.title, &words.text, false),
            Notice::Ask(words, pending) => self.ask(&words, pending),
        }
    }

    /// Shows something that went wrong.
    fn tell(&mut self, title: &str, text: &str) {
        self.show_words(title, text, true);
    }

    /// Starts a program: for itself, or with a file to open. `name` is what
    /// the user knows as the thing that is started or opened.
    fn start(&mut self, name: &str, program: &str, file: Option<&str>) {
        match files::launch(program, file) {
            Ok(_) => match file {
                Some(file) => test_line!("icons", "opened {file} with {program}"),
                None => test_line!("icons", "started {program}"),
            },
            Err((title, error)) => {
                let title = tf!("{name} could not be started", name = tr_name(&title));
                let text = match file {
                    Some(_) => tf!("{name} was not opened: {why}.", name = name, why = error),
                    None => tf!("{name} was not started: {why}.", name = name, why = error),
                };
                self.tell(&title, &text);
            }
        }
    }

    // --- Doing things with what is chosen -----------------------------------------------

    /// Opens an icon: what the File Explorer does with the same file.
    fn open(&mut self, index: usize) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        let (title, entry) = (item.title.clone(), item.entry.clone());
        let target = path::join(FOLDER, &entry.name);
        test_line!("desktop", "icon {} opened", item.label);
        match files::opening_of(&mut self.kinds, &target, &entry) {
            // A folder is shown by the File Explorer.
            Ok(Opening::Folder(folder)) => match programs::file_of(programs::EXPLORER) {
                Some(explorer) => self.start(&title, &explorer, Some(&folder)),
                None => self.tell(tr("The folder could not be opened"), tr("The system has no File Explorer to show it.")),
            },
            Ok(Opening::Program(program)) => self.start(&title, &program, None),
            Ok(Opening::File {
                path,
                program: Some(program),
                ..
            }) => self.start(&title, &program, Some(&path)),
            Ok(Opening::File { shown, .. }) => {
                test_line!("icons", "no program is set for {}", entry.name);
                self.tell(
                    tr("No program is set for this file"),
                    &tf!(
                        "{name} is a {kind}, and no program is set for such files. The File Explorer lets you choose one: open the folder Desktop there and use \"Open with\".",
                        name = entry.name,
                        kind = lang::shown(&shown.kind.name)
                    ),
                );
            }
            Err(refusal) => {
                test_line!("icons", "{}", refusal.told);
                match act::nowhere_question(&refusal, &target) {
                    // A shortcut that leads nowhere can go to the bin.
                    Some(words) => self.ask(&words, Pending::Bin(alloc::vec![target])),
                    None => self.tell(&refusal.title, &refusal.text),
                }
                self.stale |= refusal.stale;
            }
        }
    }

    /// Opens every icon that is chosen.
    fn open_chosen(&mut self) {
        let chosen = self.selection.chosen().to_vec();
        if chosen.len() > act::MAX_OPENED {
            let words = several::too_many_to_open(chosen.len(), act::MAX_OPENED);
            self.tell(&words.title, &words.text);
            return;
        }
        for index in chosen {
            self.open(index);
        }
    }

    /// Remembers what is chosen for pasting: as copies, or to be moved.
    fn copy(&mut self, cut: bool) {
        let entries = self.chosen_entries();
        if entries.is_empty() {
            return;
        }
        let said = act::copy(FOLDER, &entries, cut);
        test_line!("icons", "{said}");
        self.mark_leaving();
    }

    /// Puts what was copied or cut on the desktop. `moves` says that Shift is
    /// held.
    fn paste(&mut self, moves: bool) {
        let (paths, cut) = clipboard::files().unwrap_or_default();
        // What was cut stays there to be pasted until all of it has arrived.
        if cut && self.jobs.iter().any(|job| job.coming.as_ref().is_some_and(|coming| coming.cut == paths)) {
            test_line!("icons", "that is on its way already");
            return;
        }
        let task = Task::bringing(&paths, act::pastes_by_moving(&paths, cut, FOLDER, moves), FOLDER);
        let mut coming = Coming::to(self.wanted.take(), &paths);
        if cut {
            coming.cut = paths.clone();
        }
        self.begin(&task, Some(coming), move |files, go_on| Outcome::Put {
            into: FOLDER.into(),
            is_paste: true,
            pasted: act::paste(files, paths, cut, FOLDER, PLACE, moves, go_on),
        });
    }

    /// Puts shortcuts to what was copied or cut on the desktop: the things
    /// themselves stay where they are.
    fn paste_shortcuts(&mut self) {
        match act::paste_shortcuts(&mut Disk) {
            Pasted::Nothing => test_line!("icons", "{}", several::NOTHING_TO_PASTE),
            Pasted::Done { names, .. } => {
                test_line!("icons", "pasted shortcuts {} into {FOLDER}", names.join(", "));
                self.put_at_wanted(&names);
                self.read();
                self.choose_names(&names);
            }
            Pasted::Failed(words) | Pasted::Stopped { words, .. } => {
                self.stale = true;
                self.tell(&words.title, &words.text);
            }
        }
    }

    /// Gives things that are new on the desktop the cell the menu was
    /// opened in and the free cells that follow it, down the column and
    /// on in the next. Everything else keeps its cell. Without such a cell
    /// the new things stand where there is room, like any others.
    fn put_at_wanted(&mut self, names: &[String]) {
        if let Some(wanted) = self.wanted.take().filter(|_| !names.is_empty()) {
            self.stand_from(wanted, names);
        }
    }

    /// Deletes what is chosen: it goes to the Recycle Bin, without a
    /// question. With `for_good` (Shift and Delete) it is deleted for good
    /// instead, after a question whose answer comes later
    /// ([`Self::look`]).
    fn delete(&mut self, for_good: bool) {
        let entries = self.chosen_entries();
        if entries.is_empty() {
            return;
        }
        let targets = act::paths_of(FOLDER, &entries);
        if !for_good && act::go_to_bin(&targets) {
            self.bin_now(targets);
            return;
        }
        // It says how much there is in the folders among them.
        self.begin(&Task::new(Kind::Count, &targets), None, move |files, _| {
            Outcome::Counted(Notice::Ask(act::delete_question(files, FOLDER, &entries), Pending::Delete(targets)))
        });
    }

    /// Puts the things at these paths into the Recycle Bin. On a volume
    /// that has no room for what the bin writes down, it asks whether
    /// they are to be deleted for good.
    fn bin_now(&mut self, targets: Vec<String>) {
        self.begin(&Task::new(Kind::Bin, &targets), None, move |files, go_on| {
            Outcome::Binned(act::bin_while(files, &targets, go_on), targets.len())
        });
    }

    /// Asks whether the Recycle Bin is to be emptied.
    fn empty_bin(&mut self) {
        self.begin(&Task::new(Kind::Count, &[]), None, |files, _| match act::empty_question(files) {
            Some(words) => Outcome::Counted(Notice::Ask(words, Pending::Empty)),
            None => Outcome::BinIsEmpty,
        });
    }

    /// Empties the Recycle Bin: the answer was yes.
    fn empty_bin_now(&mut self) {
        self.begin(&Task::new(Kind::EmptyBin, &[bin::FOLDER.into()]), None, |files, go_on| Outcome::Emptied(bin::empty(files, go_on)));
    }

    /// Deletes the things at these paths for good: the answer was yes.
    fn delete_now(&mut self, targets: Vec<String>) {
        self.begin(&Task::new(Kind::Delete, &targets), None, move |files, go_on| {
            Outcome::Deleted(act::delete(files, &targets, go_on), targets.len())
        });
    }

    /// Shows what there is to know about what is chosen.
    fn properties(&mut self) {
        let entries = self.chosen_entries();
        if entries.is_empty() {
            return;
        }
        if !act::properties_take_time(&entries) {
            let facts = facts_in_words(&act::properties(&mut self.kinds, &mut Disk, FOLDER, &entries));
            self.bring_up(facts);
            return;
        }
        let task = Task::new(Kind::Count, &act::paths_of(FOLDER, &entries));
        self.begin(&task, None, move |files, _| {
            Outcome::Counted(facts_in_words(&act::properties(&mut Kinds::default(), files, FOLDER, &entries)))
        });
    }

    // --- Work that takes a while -----------------------------------------------------------

    /// Does something with files, on a thread of its own. What is over in a moment is as if
    /// it had been done here. Everything else goes on while the desktop is used, and what
    /// came of it is looked at when it is over ([`Self::look_after_jobs`]). `coming` says that
    /// it brings things onto the desktop.
    fn begin(
        &mut self,
        task: &Task,
        coming: Option<Coming>,
        work: impl FnOnce(&mut dyn Files, &mut dyn FnMut() -> bool) -> Outcome + Send + 'static,
    ) {
        if self.jobs.len() >= MOST_JOBS {
            self.tell(
                tr("The desktop is busy"),
                &tf!("{count} other things are being done already. Try again when one of them is finished.", count = MOST_JOBS),
            );
            return;
        }
        let chosen = self.chosen_names();
        let job = Job { work: Work::start(task, Disk, self.window.poster(), work), coming, chosen };
        if let Some(over) = self.answer_of(job, AT_ONCE_MS) {
            self.ended(over, false);
        }
    }

    /// What came of a job, if it is over within so many milliseconds. Otherwise it goes on.
    fn answer_of(&mut self, mut job: Job, milliseconds: u64) -> Option<Over> {
        match job.work.answer(milliseconds) {
            Some((outcome, _)) => {
                Some(Over { outcome, was_stopped: job.work.was_stopped(), coming: job.coming, chosen: job.chosen })
            }
            None => {
                self.jobs.push(job);
                None
            }
        }
    }

    /// Looks after the work that goes on: how far it is, and what came of it.
    fn look_after_jobs(&mut self) {
        // A window that comes takes the keyboard from the field a name is typed into, and what
        // is dragged must find the icons where they are.
        let is_free = self.naming.is_none() && matches!(self.drag, Drag::Nothing) && self.over.is_none();
        for mut job in core::mem::take(&mut self.jobs) {
            if is_free || job.work.window().is_some() {
                job.work.follow(false);
            }
            let over = self.answer_of(job, 0);
            self.over_jobs.extend(over);
        }
        if is_free {
            for over in core::mem::take(&mut self.over_jobs) {
                self.ended(over, true);
            }
        }
        // One after the other: what the user is just reading stays.
        if self.question.is_none() && !self.waiting.is_empty() {
            let notice = self.waiting.remove(0);
            self.bring_up(notice);
        }
    }

    /// Something was done with files: says what came of it, and shows it. `is_late` says that
    /// the user has gone on with something else since.
    fn ended(&mut self, over: Over, is_late: bool) {
        let Over { outcome, was_stopped, coming, chosen } = over;
        let notice = match outcome {
            // Nobody wants to know any more.
            Outcome::Counted(_) | Outcome::BinIsEmpty | Outcome::ForBin(_) if was_stopped => return,
            Outcome::Counted(notice) => Some(notice),
            Outcome::BinIsEmpty => {
                test_line!("icons", "{}", several::BIN_IS_EMPTY);
                return;
            }
            Outcome::ForBin(targets) => {
                self.bin_now(targets);
                return;
            }
            Outcome::Put { into, is_paste, pasted } => {
                let mut names = Vec::new();
                let notice = match pasted {
                    Pasted::Nothing => {
                        if is_paste {
                            test_line!("icons", "{}", several::NOTHING_TO_PASTE);
                        }
                        return;
                    }
                    Pasted::Done { names: done, cut, unread } => {
                        let how = match (is_paste, cut) {
                            (true, _) => "pasted",
                            (false, true) => "moved",
                            (false, false) => "copied",
                        };
                        test_line!("icons", "{how} {} into {into}", done.join(", "));
                        names = done;
                        // What of them could not be read.
                        unread.map(Notice::Tell)
                    }
                    Pasted::Stopped { words, is_news } => {
                        test_line!("icons", "{}", words.text);
                        is_news.then_some(Notice::Tell(words))
                    }
                    Pasted::Failed(words) => Some(Notice::Tell(words)),
                };
                if let Some(coming) = coming {
                    names.retain(|name| !coming.placed.contains(name));
                    if let Some(cell) = coming.cell.filter(|_| !names.is_empty()) {
                        self.stand_from(cell, &names);
                    }
                    names.extend(coming.placed);
                    self.read();
                    // Who has chosen something else meanwhile is at work with that.
                    if notice.is_none() && self.chosen_names() == chosen {
                        self.choose_names(&names);
                    }
                } else {
                    self.read();
                }
                notice
            }
            Outcome::Binned(binned, count) => {
                for target in &binned.gone {
                    test_line!("icons", "binned {target}");
                }
                if let Some(said) = binned.said() {
                    test_line!("icons", "{said}");
                }
                self.read();
                let full = binned.full_question().map(|words| Notice::Ask(words, Pending::Delete(binned.full.clone())));
                full.or_else(|| binned.stopped(count).or_else(|| binned.failure()).map(Notice::Tell))
            }
            Outcome::Deleted(deleted, count) => {
                for target in &deleted.gone {
                    test_line!("icons", "deleted {target}");
                }
                self.read();
                deleted.stopped(count).or_else(|| deleted.failure()).map(Notice::Tell)
            }
            Outcome::Emptied(emptied) => {
                test_line!("icons", "{}", several::emptied(emptied.gone));
                self.read();
                emptied.halt.map(|(name, halt)| {
                    Notice::Tell(match halt {
                        Halt::Error(error) => several::not_deleted(&name, widgets::explain(error)),
                        Halt::Stopped => stopped::emptying(emptied.gone),
                    })
                })
            }
        };
        match notice {
            Some(notice) if is_late && self.question.is_some() => self.waiting.push(notice),
            Some(notice) => self.bring_up(notice),
            None => {}
        }
    }

    /// The program has to end, and the system waits for it a while: long enough to take away
    /// what is only half there.
    fn close(&mut self) {
        if let Some(question) = self.question.take() {
            question.withdraw();
        }
        for job in &self.jobs {
            job.work.stop();
        }
        let until = time::uptime_ms() + CLOSE_MS;
        for job in &mut self.jobs {
            let _ = job.work.answer(until.saturating_sub(time::uptime_ms()));
        }
    }

    // --- New things --------------------------------------------------------------------------

    /// Makes a folder or an empty text file on the desktop, with a name
    /// that is free and ready to be typed over.
    fn create(&mut self, folder: bool) {
        let wanted = if folder { tr("New folder") } else { tr("New text file.txt") };
        let wanted = path::join(FOLDER, wanted);
        let target = ops::free_path(&mut Disk, &wanted);
        let name: String = path::file_name(target.as_ref().unwrap_or(&wanted)).unwrap_or_default().into();
        let made = target.and_then(|target| {
            if folder { fs::create_dir(&target) } else { fs::write(&target, &[], WriteMode::Replace) }.map(|()| target)
        });
        match made {
            Ok(target) => {
                test_line!("icons", "made {target}");
                self.put_at_wanted(core::slice::from_ref(&name));
                self.read();
                self.choose_names(core::slice::from_ref(&name));
                if let Some(index) = self.selection.single() {
                    self.start_naming(index);
                }
            }
            Err(error) => {
                self.stale = true;
                self.tell(
                    tr("That did not work"),
                    &tf!("{name} could not be made. {why}", name = name, why = widgets::explain(error)),
                );
            }
        }
    }

    // --- Names ------------------------------------------------------------------------------

    /// Lets the user type another name for the one icon that is chosen.
    fn rename(&mut self) {
        match self.selection.single() {
            Some(index) => self.start_naming(index),
            None if self.selection.count() > 1 => test_line!("icons", "{}", several::ONE_NAME_AT_A_TIME),
            None => {}
        }
    }

    /// Puts a field under an icon, with its name in it, ready to be typed
    /// over: all of the name of a folder or a shortcut, of a file the part
    /// in front of its ending.
    fn start_naming(&mut self, index: usize) {
        self.end_naming(true);
        let (Some(item), Some(cell)) = (self.items.get(index), self.rect_of_item(index)) else {
            return;
        };
        let mut field = TextField::new("");
        field.place(self.name_rect(cell));
        field.set_text(&item.title);
        if item.entry.is_dir || item.link {
            field.select_all();
        } else {
            field.select_first(names::split(&item.title).0.chars().count());
        }
        field.set_focused(true);
        test_line!("icons", "a name for {}", item.label);
        let rect = field.rect();
        self.naming = Some(Naming {
            name: item.entry.name.clone(),
            title: item.title.clone(),
            link: item.link,
            field,
        });
        self.change(rect);
        self.change(cell);
    }

    /// Ends the typing of a name: with `keep`, the thing gets the name
    /// that was typed, if it can have it.
    fn end_naming(&mut self, keep: bool) {
        let Some(naming) = self.naming.take() else {
            return;
        };
        self.change(naming.field.rect());
        let index = self.items.iter().position(|item| item.entry.name == naming.name);
        self.change_item(index);
        let typed = String::from(naming.field.text().trim());
        let name = if naming.link { shortcut::file_name(&typed) } else { typed.clone() };
        if !keep || typed == naming.title || name == naming.name {
            test_line!("icons", "the name stays {}", naming.name);
            return;
        }
        if let Err(why) = names::check(&typed) {
            test_line!("icons", "the name stays {}", naming.name);
            self.tell(tr("This name cannot be used"), why);
            return;
        }
        let (source, target) = (path::join(FOLDER, &naming.name), path::join(FOLDER, &name));
        // The same name in other letters is no other thing.
        if !name.eq_ignore_ascii_case(&naming.name) && ops::is_there(&mut Disk, &target) == Ok(true) {
            test_line!("icons", "the name stays {}", naming.name);
            let words = several::name_taken(&typed, PLACE);
            self.tell(&words.title, &words.text);
            return;
        }
        match fs::rename(&source, &target) {
            Ok(()) => {
                test_line!("icons", "renamed {source} to {target}");
                // The icon stays where it stands, under its new name.
                self.keep_places();
                for (cell, kept) in Self::kept_places() {
                    if kept == naming.name {
                        Self::keep_place(cell, &name);
                    }
                }
                self.read();
                self.choose_names(core::slice::from_ref(&name));
            }
            Err(error) => {
                self.stale = true;
                self.tell(
                    tr("The name was not changed"),
                    &tf!("{name} could not be renamed. {why}", name = naming.name, why = widgets::explain(error)),
                );
            }
        }
    }

    /// A key while a name is typed.
    fn naming_key(&mut self, key: KeyEvent) {
        match key.key {
            Key::Enter => self.end_naming(true),
            Key::Escape => self.end_naming(false),
            Key::Tab | Key::Up | Key::Down => {}
            _ => {
                if let Some(naming) = &mut self.naming {
                    naming.field.key(&key);
                    let rect = naming.field.rect();
                    self.change(rect);
                }
            }
        }
    }

    // --- Moving icons -------------------------------------------------------------------------

    /// The cells of the icons that are chosen and of those that are not:
    /// the ones that move, each with its number, and the ones that stay.
    fn moving_and_standing(&self) -> (Vec<(usize, Cell)>, Vec<Cell>) {
        let mut moving = Vec::new();
        let mut standing = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            match item.cell {
                Some(cell) if self.selection.is_chosen(index) => moving.push((index, cell)),
                Some(cell) => standing.push(cell),
                None => {}
            }
        }
        (moving, standing)
    }

    /// Puts icons into other cells, and writes down where they stand now.
    fn move_to(&mut self, moves: &[(usize, Cell)]) {
        let moves: Vec<(String, String, Cell)> = moves
            .iter()
            .filter_map(|(index, cell)| self.items.get(*index).map(|item| (item.entry.name.clone(), item.label.clone(), *cell)))
            .filter(|(name, _, cell)| !self.items.iter().any(|item| item.entry.name == *name && item.cell == Some(*cell)))
            .collect();
        if moves.is_empty() {
            return;
        }
        // Every icon that is shown has a kept place from here on: the ones
        // that stay must not follow the order of their names again.
        self.keep_places();
        // The old places go first: one icon may move into the cell another
        // one leaves.
        for (cell, kept) in Self::kept_places() {
            if moves.iter().any(|(name, _, _)| *name == kept) {
                let _ = registry::remove(&places::key(cell));
            }
        }
        for (name, _, cell) in &moves {
            Self::keep_place(*cell, name);
        }
        let told: Vec<String> = moves.iter().map(|(_, label, cell)| format!("{label} to {}", places::name_of(*cell))).collect();
        test_line!("icons", "moved {}", told.join(", "));
        self.read();
    }

    /// Alt and an arrow key: the icons that are chosen move by a cell,
    /// past the icons that stay.
    fn nudge(&mut self, direction: Direction) {
        let (moving, standing) = self.moving_and_standing();
        let cells: Vec<Cell> = moving.iter().map(|(_, cell)| *cell).collect();
        match self.grid.stepped(&standing, &cells, direction) {
            Some(cells) => {
                let moves: Vec<(usize, Cell)> = moving.iter().map(|(index, _)| *index).zip(cells).collect();
                self.move_to(&moves);
            }
            None if moving.is_empty() => {}
            None => test_line!("icons", "there is no room that way"),
        }
    }

    /// The folder that things dropped on an icon go into: the icon is a
    /// folder, or a shortcut to one. The Recycle Bin is one of them: what
    /// is dropped on it is deleted.
    fn takes(&mut self, index: usize) -> Option<String> {
        if let Some((asked, folder)) = &self.asked
            && *asked == index
        {
            return folder.clone();
        }
        let item = self.items.get(index)?;
        let target = path::join(FOLDER, &item.entry.name);
        let folder = if item.entry.is_dir {
            Some(target)
        } else if item.link {
            match files::opening_of(&mut self.kinds, &target, &item.entry) {
                Ok(Opening::Folder(folder)) => Some(folder),
                _ => None,
            }
        } else {
            None
        };
        self.asked = Some((index, folder.clone()));
        folder
    }

    /// The program that files dropped on an icon are opened with: the icon
    /// is a program, or a shortcut to one.
    fn opens(&mut self, index: usize) -> Option<String> {
        if let Some((asked, program)) = &self.asked_program
            && *asked == index
        {
            return program.clone();
        }
        let item = self.items.get(index)?;
        let target = path::join(FOLDER, &item.entry.name);
        let program = files::program_of(&mut self.kinds, &target, &item.entry);
        self.asked_program = Some((index, program.clone()));
        program
    }

    /// What letting go of the dragged icons at a point would do. `from` is
    /// where the pointer took them, by the icon `grabbed`.
    fn drop_at(&mut self, x: i32, y: i32, grabbed: usize, from: (i32, i32)) -> Drop {
        if let Some(over) = self.item_at(x, y)
            && !self.selection.is_chosen(over)
            && let Some(folder) = self.takes(over)
        {
            // Not a folder into itself, and nothing to where it is.
            let sources = act::paths_of(FOLDER, &self.chosen_entries());
            return match act::would_drop(&sources, &folder, Wish::None) {
                Dropping::Nothing => Drop::Nowhere,
                Dropping::Move | Dropping::Copy => Drop::Into(over),
            };
        }
        // The icons are shown as far from their cells as the pointer has
        // gone, and each goes to the cell it is shown nearest to. The one
        // that was taken says how many cells that is, for all of them.
        let stood = self.items.get(grabbed).and_then(|item| item.cell);
        let Some((stood, area)) = stood.and_then(|cell| Some((cell, self.rect_of(cell)?))) else {
            return Drop::Nowhere;
        };
        let middle = (area.x + area.w / 2 + x - from.0, area.y + area.h / 2 + y - from.1);
        let Some(to) = self.grid.nearest_cell(middle.0, middle.1) else {
            return Drop::Nowhere;
        };
        let columns = i32::from(to.column) - i32::from(stood.column);
        let rows = i32::from(to.row) - i32::from(stood.row);
        if (columns, rows) == (0, 0) {
            return Drop::Nowhere;
        }
        let (moving, standing) = self.moving_and_standing();
        let cells: Vec<Cell> = moving.iter().map(|(_, cell)| *cell).collect();
        let placed = self.grid.dropped(&standing, &cells, columns, rows);
        Drop::Cells(moving.iter().map(|(index, _)| *index).zip(placed).collect())
    }

    /// Puts what is chosen into the folder of an icon.
    fn move_into(&mut self, index: usize, wish: Wish) {
        let Some(folder) = self.takes(index) else {
            return;
        };
        let sources = act::paths_of(FOLDER, &self.chosen_entries());
        let dropping = act::would_drop(&sources, &folder, wish);
        self.put_into(sources, folder, dropping);
    }

    /// What letting go of what is chosen over the icon of a folder would do.
    fn effect_into(&mut self, index: usize, wish: Wish) -> Effect {
        let sources = act::paths_of(FOLDER, &self.chosen_entries());
        let folder = self.takes(index);
        folder.map_or(Effect::Nothing, |folder| act::effect_of(act::would_drop(&sources, &folder, wish)))
    }

    /// Puts the things at these paths into a folder that an icon stands
    /// for: moved, or as copies. Into the Recycle Bin they go as Delete
    /// puts them there.
    fn put_into(&mut self, sources: Vec<String>, folder: String, dropping: Dropping) {
        if folder.eq_ignore_ascii_case(bin::FOLDER) {
            // The question says how much there is in the folders among them.
            self.begin(&Task::new(Kind::Count, &sources), None, move |files, _| match act::delete_question_at_bin(files, &sources) {
                Some(words) => Outcome::Counted(Notice::Ask(words, Pending::Delete(sources))),
                None => Outcome::ForBin(sources),
            });
            return;
        }
        let task = Task::bringing(&sources, dropping == Dropping::Move, &folder);
        self.begin(&task, None, move |files, go_on| {
            let pasted = act::drop_into(files, &sources, dropping, &folder, IN_THAT_FOLDER, go_on);
            Outcome::Put { into: folder, is_paste: false, pasted }
        });
    }

    /// Hands the files at these paths to the program of an icon, each to
    /// a window of its own.
    fn open_with(&mut self, index: usize, sources: &[String]) {
        let Some(program) = self.opens(index) else {
            return;
        };
        for source in sources {
            let name = String::from(path::file_name(source).unwrap_or(source));
            self.start(&name, &program, Some(source));
        }
    }

    /// The icons that were dragged inside the desktop are let go: `drop`
    /// is what that does, one of the things [`Self::drop_at`] says, and `wish`
    /// what the keys say.
    fn let_go(&mut self, drop: Drop, wish: Wish) {
        match drop {
            Drop::Nowhere | Drop::From(_) | Drop::Open(_) => test_line!("icons", "dropped where they were"),
            Drop::Into(index) => self.move_into(index, wish),
            Drop::Cells(cells) => self.move_to(&cells),
        }
    }

    // --- Things the system carries ----------------------------------------------------------

    /// The icons that are chosen begin to go with the pointer, and the
    /// system is asked to carry them. Returns whether it does. It does not
    /// if the button is up again already: then the icons go as they did
    /// before the system carried anything, inside the desktop.
    fn begin_carry(&mut self) -> bool {
        let items = &self.items;
        let label = |index: usize| items.get(index).map_or("?", |item| item.label.as_str());
        test_line!("icons", "dragging {}", self.selection.describe(label));
        let chosen: Vec<&Item> = self.selection.chosen().iter().filter_map(|&index| items.get(index)).collect();
        let paths: Vec<String> = chosen.iter().map(|item| path::join(FOLDER, &item.entry.name)).collect();
        let titles: Vec<&str> = chosen.iter().map(|item| item.title.as_str()).collect();
        let icon = match chosen.as_slice() {
            [one] => one.icon,
            _ => Icon::File,
        };
        drag::begin(&Carried::Files(paths), icon, &lang::shown(&several::called(&titles)).to_string())
    }

    /// What letting go of the things at `paths` at a point would do; the
    /// table in the plan of this phase, row by row. `wish` is what the keys
    /// say, `can_open` that a program can be handed them all.
    fn landing(&mut self, x: i32, y: i32, paths: &[String], wish: Wish, can_open: bool) -> Landing {
        if !self.shown || paths.is_empty() {
            return Landing::Nothing;
        }
        if let Some(index) = self.item_at(x, y) {
            if let Some(folder) = self.takes(index) {
                return match act::would_drop(paths, &folder, wish) {
                    Dropping::Nothing => Landing::Nothing,
                    dropping => Landing::Folder { index, folder, dropping },
                };
            }
            if self.opens(index).is_some() {
                return if can_open { Landing::Program { index } } else { Landing::Nothing };
            }
        }
        // The empty desktop, and the icon of a file: onto the desktop.
        let cell = self.grid.nearest_cell(x, y);
        match act::would_drop(paths, FOLDER, wish) {
            dropping @ (Dropping::Move | Dropping::Copy) => Landing::Desktop { cell, dropping },
            // They are on the desktop already, as a File Explorer shows it
            // that shows this folder: their icons go to where they are let
            // go. The desktop itself, and what it lies in, goes nowhere.
            Dropping::Nothing => match cell {
                Some(cell) if wish != Wish::Copy && paths.iter().all(|source| path::parent(source).eq_ignore_ascii_case(FOLDER)) => {
                    Landing::Places { cell }
                }
                _ => Landing::Nothing,
            },
        }
    }

    /// Something is carried over the desktop, and the pointer is here:
    /// shows where the things would go, and tells the system what letting
    /// go would do.
    fn carried_over(&mut self, x: i32, y: i32, wish: Wish, own: bool) {
        self.over = Some((x, y, wish, own));
        let before = self.hovered.take();
        self.change_item(before);
        let taken = match &self.drag {
            Drag::Icons {
                grabbed, from, carried: true, ..
            } if own && wish != Wish::Copy => Some((*grabbed, *from)),
            _ => None,
        };
        // Icons of the desktop go with the pointer, where they can be seen
        // on their way.
        self.go_with(taken.map(|(_, from)| (x - from.0, y - from.1)));
        let (drop, effect, told) = if let Some((grabbed, from)) = taken {
            // Icons of the desktop, on the desktop: as they always went.
            let drop = self.drop_at(x, y, grabbed, from);
            let effect = match drop {
                Drop::Nowhere | Drop::From(_) | Drop::Open(_) => Effect::Nothing,
                Drop::Into(index) => self.effect_into(index, wish),
                Drop::Cells(_) => Effect::Move,
            };
            (drop, effect, String::new())
        } else {
            let (paths, can_open) = self.carried.take().unwrap_or_else(|| {
                let paths = match drag::carried() {
                    Some(Carried::Files(paths)) => paths,
                    _ => Vec::new(),
                };
                let can_open = act::can_open_all(&mut Disk, &paths);
                (paths, can_open)
            });
            let landing = self.landing(x, y, &paths, wish, can_open);
            self.carried = Some((paths, can_open));
            let label = |index: usize| self.items.get(index).map_or("?", |item| item.label.as_str());
            match landing {
                Landing::Nothing => (Drop::Nowhere, Effect::Nothing, String::from("nothing")),
                Landing::Folder { index, folder, dropping } => {
                    let effect = act::effect_of(dropping);
                    (Drop::Into(index), effect, format!("{} into {folder}, on {}", effect.name(), label(index)))
                }
                Landing::Program { index } => (Drop::Open(index), Effect::Use, format!("open with {}", label(index))),
                Landing::Desktop { cell, dropping } => {
                    let at = cell.map_or_else(|| String::from("no cell"), places::name_of);
                    let effect = act::effect_of(dropping);
                    (cell.map_or(Drop::Nowhere, Drop::From), effect, format!("{} onto the desktop, at {at}", effect.name()))
                }
                Landing::Places { cell } => {
                    (Drop::From(cell), Effect::Move, format!("the icons go to {}", places::name_of(cell)))
                }
            }
        };
        if drop != self.drop {
            let before = core::mem::replace(&mut self.drop, drop.clone());
            self.change_drop(&before);
            self.change_drop(&drop);
        }
        // The system first, then whoever reads along: a button that is let go
        // after the line below finds the answer.
        self.window.answer_drop(effect);
        if told != self.told_over {
            if !told.is_empty() {
                test_line!("icons", "letting go here: {told}");
            }
            self.told_over = told;
        }
    }

    /// Nothing is carried over the desktop any more.
    fn carried_away(&mut self) {
        self.go_with(None);
        let before = core::mem::replace(&mut self.drop, Drop::Nowhere);
        self.change_drop(&before);
        self.carried = None;
        self.over = None;
        self.told_over.clear();
    }

    /// What was carried was let go over the desktop, at this point.
    fn dropped(&mut self, x: i32, y: i32, wish: Wish, own: bool) {
        self.carried_away();
        // What was being typed is the name.
        self.end_naming(true);
        let taken = match &self.drag {
            Drag::Icons {
                grabbed, from, carried: true, ..
            } if own && wish != Wish::Copy => Some((*grabbed, *from)),
            _ => None,
        };
        if own {
            // The drag that began here is over with this.
            self.drag = Drag::Nothing;
        }
        if let Some((grabbed, from)) = taken {
            // Icons of the desktop, on the desktop: as they always went.
            // Decided again, from where the button was let go.
            let drop = self.drop_at(x, y, grabbed, from);
            self.let_go(drop, wish);
            return;
        }
        let paths = match drag::carried() {
            Some(Carried::Files(paths)) => paths,
            _ => Vec::new(),
        };
        let can_open = act::can_open_all(&mut Disk, &paths);
        match self.landing(x, y, &paths, wish, can_open) {
            Landing::Nothing => test_line!("icons", "let go where nothing takes it"),
            Landing::Folder { folder, dropping, .. } => self.put_into(paths, folder, dropping),
            Landing::Program { index } => self.open_with(index, &paths),
            // They stand where they were let go.
            Landing::Desktop { cell, dropping } => {
                let task = Task::bringing(&paths, dropping == Dropping::Move, FOLDER);
                self.begin(&task, Some(Coming::to(cell, &paths)), move |files, go_on| Outcome::Put {
                    into: FOLDER.into(),
                    is_paste: false,
                    pasted: act::drop_into(files, &paths, dropping, FOLDER, PLACE, go_on),
                });
            }
            Landing::Places { cell } => {
                let names: Vec<String> = act::names_in(&paths).into_iter().map(String::from).collect();
                test_line!("icons", "put {} at {}", names.join(", "), places::name_of(cell));
                self.stand_from(cell, &names);
                self.read();
                self.choose_names(&names);
            }
        }
    }

    /// Puts icons that stand on the desktop into a cell and the free cells
    /// that follow it, by the names of their files. Everything else keeps
    /// its cell.
    fn stand_from(&self, first: Cell, names: &[String]) {
        if !self.grid.has(first) {
            return;
        }
        self.keep_places();
        // The cells these icons leave are free for them.
        let mut taken = Vec::new();
        for (cell, kept) in Self::kept_places() {
            if names.iter().any(|name| name.eq_ignore_ascii_case(&kept)) {
                let _ = registry::remove(&places::key(cell));
            } else {
                taken.push(cell);
            }
        }
        let free = self.grid.order().skip_while(|cell| *cell != first).filter(|cell| !taken.contains(cell));
        for (name, cell) in names.iter().zip(free) {
            Self::keep_place(cell, name);
        }
    }

    /// The system says how the drag that began here ended.
    fn drag_ended(&mut self, taken: bool) {
        self.carried_away();
        if matches!(self.drag, Drag::Icons { carried: true, .. }) {
            self.drag = Drag::Nothing;
            let how = if taken { "it was taken" } else { "nothing took it" };
            test_line!("icons", "the drag is over, {how}");
        }
    }

    /// Puts all icons in order, down the columns from the first cell: by
    /// their names, or by their kinds and then by their names.
    fn arrange(&mut self, by_kind: bool) {
        let mut order: Vec<(String, String, String)> = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let kind = if by_kind { lang::shown(&self.kinds.name_of(&item.entry)).to_string().to_lowercase() } else { String::new() };
            order.push((kind, item.title.to_lowercase(), item.entry.name.clone()));
        }
        order.sort();
        for (cell, _) in Self::kept_places() {
            let _ = registry::remove(&places::key(cell));
        }
        for ((_, _, name), cell) in order.iter().zip(self.grid.order()) {
            Self::keep_place(cell, name);
        }
        test_line!("icons", "arranged by {}", if by_kind { "kind" } else { "name" });
        self.read();
    }

    // --- Menus -------------------------------------------------------------------

    /// The menu for what is chosen, or for the desktop if nothing is.
    fn show_menu(&mut self, x: i32, y: i32) {
        let chosen = self.selection.chosen().to_vec();
        // Whether the icons show: a mark beside the item says that they do,
        // and choosing the item turns it around.
        let view = |shown: bool| {
            let icons = MenuItem::new(SHOW_ICONS, tr("Show the icons"));
            MenuItem::new(MORE, tr("View"))
                .icon(Icon::Grid)
                .submenu(alloc::vec![if shown { icons.icon(Icon::Check) } else { icons }])
        };
        let items = match chosen.as_slice() {
            [] if !self.shown => alloc::vec![
                view(false),
                MenuItem::new(REFRESH, tr("Refresh")).shortcut("F5").icon(Icon::Restart),
                MenuItem::separator(),
                MenuItem::new(OPEN_FOLDER, tr("Open the folder Desktop")).icon(Icon::FolderOutline),
                MenuItem::new(SETTINGS, tr("Settings")).icon(Icon::Settings),
            ],
            [] => {
                let folder = match self.hidden {
                    0 => String::from(tr("Open the folder Desktop")),
                    hidden => tf!("Open the folder Desktop ({count} more there)", count = hidden),
                };
                alloc::vec![
                    view(true),
                    MenuItem::new(MORE, tr("Sort by")).icon(Icon::Sort).submenu(alloc::vec![
                        MenuItem::new(ARRANGE_BY_NAME, tr("Name")),
                        MenuItem::new(ARRANGE_BY_KIND, tr("Kind")),
                    ]),
                    MenuItem::new(REFRESH, tr("Refresh")).shortcut("F5").icon(Icon::Restart),
                    MenuItem::separator(),
                    MenuItem::new(MORE, tr("New")).icon(Icon::Plus).submenu(alloc::vec![
                        MenuItem::new(NEW_FOLDER, tr("Folder")).shortcut("Ctrl+Shift+N").icon(Icon::Folder),
                        MenuItem::new(NEW_TEXT_FILE, tr("Text file")).icon(Icon::TextFile),
                    ]),
                    MenuItem::new(PASTE, tr("Paste")).shortcut("Ctrl+V").icon(Icon::Clipboard).enabled(act::can_paste()),
                    MenuItem::new(PASTE_SHORTCUT, tr("Paste shortcut")).icon(Icon::Link).enabled(act::can_paste()),
                    MenuItem::separator(),
                    MenuItem::new(OPEN_FOLDER, &folder).icon(Icon::FolderOutline),
                    MenuItem::new(SETTINGS, tr("Settings")).icon(Icon::Settings),
                ]
            }
            [one] => {
                let mut items = alloc::vec![MenuItem::new(OPEN, tr("Open")).shortcut("Enter")];
                // The Recycle Bin can be emptied from its icon.
                if self.items.get(*one).is_some_and(|item| item.bin) {
                    items.push(MenuItem::new(EMPTY_BIN, tr("Empty the Recycle Bin...")).enabled(self.bin_full));
                }
                items.extend([
                    MenuItem::separator(),
                    MenuItem::new(CUT, tr("Cut")).shortcut("Ctrl+X"),
                    MenuItem::new(COPY, tr("Copy")).shortcut("Ctrl+C"),
                    MenuItem::separator(),
                    MenuItem::new(RENAME, tr("Rename")).shortcut("F2"),
                    MenuItem::new(DELETE, tr("Delete")).shortcut("Del"),
                    MenuItem::separator(),
                    MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
                ]);
                items
            }
            _ => alloc::vec![
                MenuItem::new(OPEN, tr("Open")).shortcut("Enter"),
                MenuItem::separator(),
                MenuItem::new(CUT, tr("Cut")).shortcut("Ctrl+X"),
                MenuItem::new(COPY, tr("Copy")).shortcut("Ctrl+C"),
                MenuItem::separator(),
                MenuItem::new(DELETE, tr("Delete")).shortcut("Del"),
                MenuItem::separator(),
                MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
            ],
        };
        match chosen.as_slice() {
            [] => test_line!("icons", "menu of the desktop"),
            [one] => test_line!("icons", "menu of {}", self.items.get(*one).map_or("?", |item| item.label.as_str())),
            many => test_line!("icons", "menu of {} icons", many.len()),
        }
        self.window.popup_menu(x, y, items);
    }

    /// The right button of the mouse: the menu of the icon under the
    /// pointer, of everything that is chosen if that icon is part of it,
    /// or of the desktop.
    fn menu(&mut self, x: i32, y: i32) {
        self.end_naming(true);
        let over = self.item_at(x, y);
        self.choose(|selection| match over {
            Some(index) if selection.is_chosen(index) => {}
            Some(index) => selection.only(index),
            None => selection.clear(),
        });
        // A new thing goes where the menu was asked for.
        self.wanted = if over.is_none() { self.grid.cell_at(x, y) } else { None };
        self.show_menu(x, y);
    }

    /// Shift+F10: the same menu, beside the icon the mark is on, or in the
    /// corner of the desktop.
    fn menu_by_key(&mut self) {
        self.wanted = None;
        let marked = self.selection.mark().filter(|mark| self.selection.is_chosen(*mark));
        match marked.and_then(|mark| self.rect_of_item(mark)) {
            Some(cell) => self.show_menu(cell.x + cell.w / 2, cell.y + cell.h / 2),
            None => {
                self.choose(Selection::clear);
                self.show_menu(duffos_desk::grid::MARGIN, duffos_desk::grid::MARGIN);
            }
        }
    }

    fn chose(&mut self, id: u16) {
        match id {
            OPEN => self.open_chosen(),
            CUT => self.copy(true),
            COPY => self.copy(false),
            PASTE => self.paste(false),
            PASTE_SHORTCUT => self.paste_shortcuts(),
            RENAME => self.rename(),
            DELETE => self.delete(false),
            EMPTY_BIN => self.empty_bin(),
            PROPERTIES => self.properties(),
            NEW_FOLDER => self.create(true),
            NEW_TEXT_FILE => self.create(false),
            ARRANGE_BY_NAME => self.arrange(false),
            ARRANGE_BY_KIND => self.arrange(true),
            SHOW_ICONS => {
                let shown = !self.shown;
                // Settings shows the same switch: the registry is where it
                // is kept, and the answer comes back from there.
                if let Err(error) = registry::write(&registry::settings_key(system::DESKTOP_ICONS), &Value::YesNo(shown)) {
                    test_line!("icons", "the switch could not be stored: {}", error.message());
                }
            }
            REFRESH => {
                self.kinds.forget();
                self.kinds.forget_pictures();
                self.read();
                self.all_changed = true;
            }
            OPEN_FOLDER => match programs::file_of(programs::EXPLORER) {
                Some(explorer) => self.start(tr("Desktop"), &explorer, Some(FOLDER)),
                None => self.tell(tr("The folder could not be opened"), tr("The system has no File Explorer to show it.")),
            },
            SETTINGS => match programs::file_of(programs::SETTINGS) {
                Some(settings) => self.start(tr("Settings"), &settings, None),
                None => self.tell(tr("Settings could not be opened"), tr("The system has no program called Settings.")),
            },
            _ => {}
        }
    }

    // --- What the user does --------------------------------------------------------

    fn key(&mut self, key: KeyEvent) {
        if self.naming.is_some() {
            self.naming_key(key);
            return;
        }
        let held = key.modifiers;
        let ctrl = held.ctrl && !held.alt;
        let alt = held.alt && !held.ctrl;
        let direction = match key.key {
            Key::Up => Some(Direction::Up),
            Key::Down => Some(Direction::Down),
            Key::Left => Some(Direction::Left),
            Key::Right => Some(Direction::Right),
            _ => None,
        };
        if let Some(direction) = direction {
            // With Alt the icons themselves move; without, what is chosen.
            if alt {
                self.nudge(direction);
            } else {
                self.step(direction, held);
            }
            return;
        }
        match key.key {
            Key::Enter if alt => self.properties(),
            _ if alt => {}
            Key::Enter => self.open_chosen(),
            Key::Escape => self.choose(Selection::clear),
            // With Shift, for good.
            Key::Delete => self.delete(held.shift),
            Key::Function(2) => self.rename(),
            Key::Function(5) => self.chose(REFRESH),
            Key::Function(10) if held.shift => self.menu_by_key(),
            // Test builds of the system only: the Desktop does what no
            // program may do, so that a scenario can see what the system
            // makes of a Desktop that falls.
            Key::Function(12) if env::is_crash_test() => {
                // SAFETY: none, and none is meant: there is no memory at this
                // address, and writing to it is the point.
                unsafe { core::ptr::write_volatile(NOWHERE as *mut u8, 1) };
            }
            // The space bar takes the marked icon in or out.
            Key::Character(' ') => self.choose(|selection| {
                selection.toggle_mark();
            }),
            Key::Character('a') if ctrl => {
                let count = self.items.iter().filter(|item| item.cell.is_some()).count();
                self.choose(|selection| selection.all(count));
            }
            Key::Character('c') if ctrl => self.copy(false),
            Key::Character('x') if ctrl => self.copy(true),
            Key::Character('v') if ctrl => {
                self.wanted = None;
                // With Shift, what comes from another disk is moved.
                self.paste(held.shift);
            }
            Key::Character('n') if ctrl && held.shift => {
                self.wanted = None;
                self.create(true);
            }
            _ if !ctrl => {
                if let Some(typed) = key.character.filter(|typed| typed.is_alphanumeric()) {
                    self.jump_to(typed);
                }
            }
            _ => {}
        }
    }

    /// The left button of the mouse went down.
    fn press(&mut self, x: i32, y: i32, clicks: u8, held: Modifiers) {
        if let Some(naming) = &mut self.naming {
            if naming.field.contains(x, y) {
                naming.field.press(x, clicks, held.shift);
                let rect = naming.field.rect();
                self.drag = Drag::Name;
                self.change(rect);
                return;
            }
            // A click anywhere else: the name is what was typed.
            self.end_naming(true);
        }
        let Some(index) = self.item_at(x, y) else {
            // The empty desktop: nothing is chosen any more, unless Ctrl
            // says that more is to come, and a frame begins.
            let kept = if held.ctrl { self.selection.chosen().to_vec() } else { Vec::new() };
            if !held.ctrl {
                self.choose(Selection::clear);
            }
            self.drag = Drag::Frame {
                from: (x, y),
                to: (x, y),
                kept,
            };
            return;
        };
        // One of several that are chosen: they stay chosen for now, because
        // this may be the beginning of dragging them all.
        let among = self.selection.is_chosen(index) && self.selection.count() > 1;
        if clicks == 2 && !held.ctrl && !held.shift {
            self.choose(|selection| selection.only(index));
            self.open(index);
            return;
        }
        self.choose(|selection| {
            if held.ctrl {
                selection.toggle(index);
            } else if held.shift {
                selection.extend(index);
            } else if !among {
                selection.only(index);
            }
        });
        if !held.ctrl && !held.shift {
            self.drag = Drag::Icons {
                grabbed: index,
                from: (x, y),
                moving: false,
                alone: among,
                carried: false,
            };
        }
    }

    /// The pointer moved.
    fn pointer_at(&mut self, x: i32, y: i32) {
        match &mut self.drag {
            Drag::Nothing => {
                let over = self.item_at(x, y);
                if over != self.hovered {
                    let before = core::mem::replace(&mut self.hovered, over);
                    self.change_item(before);
                    self.change_item(over);
                }
            }
            Drag::Name => {
                if let Some(naming) = &mut self.naming {
                    naming.field.drag(x);
                    let rect = naming.field.rect();
                    self.change(rect);
                }
            }
            Drag::Icons {
                grabbed,
                from,
                moving,
                carried,
                ..
            } => {
                // The system has the mouse: this was on its way before.
                if *carried {
                    return;
                }
                let (grabbed, from) = (*grabbed, *from);
                let far = (x - from.0).abs() > drag::START_DISTANCE || (y - from.1).abs() > drag::START_DISTANCE;
                let begins = !*moving && far;
                if begins {
                    *moving = true;
                }
                if !*moving {
                    return;
                }
                if begins && self.begin_carry() {
                    // From here on the system says where the icons are.
                    if let Drag::Icons { carried, .. } = &mut self.drag {
                        *carried = true;
                    }
                    return;
                }
                self.go_with(Some((x - from.0, y - from.1)));
                let drop = self.drop_at(x, y, grabbed, from);
                if drop != self.drop {
                    let before = core::mem::replace(&mut self.drop, drop.clone());
                    self.change_drop(&before);
                    self.change_drop(&drop);
                }
            }
            Drag::Frame { from, to, kept } => {
                let before = frame_of(*from, *to);
                *to = (x, y);
                let frame = frame_of(*from, *to);
                let kept = kept.clone();
                for side in sides_of(before).into_iter().chain(sides_of(frame)) {
                    self.change(side);
                }
                // What the frame touches is chosen.
                let mut touched: Vec<usize> = Vec::new();
                for index in 0..self.items.len() {
                    if let Some(cell) = self.rect_of_item(index)
                        && !cell.inset(2).intersect(&frame).is_empty()
                    {
                        touched.push(index);
                    }
                }
                self.choose(|selection| {
                    selection.set(&kept);
                    selection.add(&touched);
                });
            }
        }
    }

    /// The left button of the mouse was let go.
    fn release(&mut self) {
        // The system has the mouse, and says itself when the button is let
        // go: this was on its way before.
        if matches!(self.drag, Drag::Icons { carried: true, .. }) {
            return;
        }
        match core::mem::replace(&mut self.drag, Drag::Nothing) {
            Drag::Nothing => {}
            Drag::Name => {
                if let Some(naming) = &mut self.naming {
                    naming.field.release();
                }
            }
            Drag::Icons { grabbed, moving: false, alone, .. } => {
                if alone {
                    self.choose(|selection| selection.only(grabbed));
                }
            }
            Drag::Icons { .. } => {
                self.go_with(None);
                let drop = core::mem::replace(&mut self.drop, Drop::Nowhere);
                self.change_drop(&drop);
                self.let_go(drop, Wish::None);
            }
            Drag::Frame { from, to, .. } => {
                for side in sides_of(frame_of(from, to)) {
                    self.change(side);
                }
                if from != to {
                    test_line!("icons", "a frame from {} {} to {} {}", from.0, from.1, to.0, to.1);
                }
            }
        }
    }

    fn event(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::Key(key) if key.pressed && self.shown => self.key(key),
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => self.press(x, y, clicks, modifiers),
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Right,
                ..
            } => self.menu(x, y),
            WindowEvent::MouseMove { x, y } => self.pointer_at(x, y),
            WindowEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => self.release(),
            WindowEvent::MouseLeave => {
                let before = self.hovered.take();
                self.change_item(before);
            }
            WindowEvent::Focus(focused) => {
                if focused != self.focused {
                    self.focused = focused;
                    if !focused {
                        // What was being typed is the name.
                        self.end_naming(true);
                    }
                    for index in 0..self.items.len() {
                        if self.selection.is_chosen(index) || self.selection.mark() == Some(index) {
                            self.change_item(Some(index));
                        }
                    }
                }
            }
            WindowEvent::DragOver { x, y, modifiers, own } if self.shown => {
                self.carried_over(x, y, Wish::of(modifiers.ctrl, modifiers.shift), own);
            }
            WindowEvent::DragLeave => self.carried_away(),
            WindowEvent::Drop { x, y, modifiers, own } => {
                self.dropped(x, y, Wish::of(modifiers.ctrl, modifiers.shift), own);
            }
            WindowEvent::DragEnd { taken } => self.drag_ended(taken),
            WindowEvent::Menu(Some(id)) => self.chose(id),
            WindowEvent::Menu(None) => self.wanted = None,
            WindowEvent::Resized => {
                let size = self.window.size();
                // The same size means that things are to look otherwise, or to
                // be called otherwise. The icons and their cells stay as they
                // are then.
                if size != self.size {
                    self.naming = None;
                    self.drag = Drag::Nothing;
                    self.drop = Drop::Nowhere;
                    self.going = None;
                    self.size = size;
                    self.grid = Grid::new(size.0, size.1);
                    self.read();
                } else {
                    self.name_items();
                }
                self.all_changed = true;
            }
            _ => {}
        }
    }

    /// Whether the folder has to be read again: something was done in it or
    /// in the Recycle Bin, something that a shortcut leads to may be something
    /// else, or the registry says that the icons stand elsewhere. That files
    /// are written anywhere else is no reason.
    fn has_news(&mut self) -> bool {
        self.read_at = time::uptime_ms();
        let is_elsewhere = self.places.as_mut().is_some_and(|watch| watch.wait(0).unwrap_or(false));
        let is_other = self.kinds.have_news();
        self.stale |= is_elsewhere || is_other || self.follower.has_news();
        self.stale
    }

    /// Looks at what may have changed without the user doing anything here:
    /// the folder, the registry, the answer to a question.
    fn look(&mut self) {
        if let Some(answer) = self.question.as_ref().and_then(Question::answer) {
            self.question = None;
            match (core::mem::replace(&mut self.pending, Pending::Nothing), answer) {
                (Pending::Delete(targets), 0) => self.delete_now(targets),
                (Pending::Bin(targets), 0) => self.bin_now(targets),
                (Pending::Empty, 0) => self.empty_bin_now(),
                (Pending::Delete(_) | Pending::Bin(_) | Pending::Empty, _) | (Pending::Nothing, _) => {}
            }
        }
        self.look_after_jobs();
        if let Some(watch) = &mut self.types
            && watch.wait(0).unwrap_or(false)
        {
            self.kinds.forget();
            self.stale = true;
        }
        // Each of them is asked, or the one that was not would say so the next time.
        let has_changed = self.settings.iter_mut().filter_map(|watch| watch.wait(0).ok()).fold(false, |any, news| any | news);
        if has_changed && self.read_settings() {
            let (red, green, blue) = self.backdrop.rgb();
            test_line!(
                "icons",
                "the registry says: icons {}, colour {red:02x}{green:02x}{blue:02x}",
                if self.shown { "shown" } else { "hidden" }
            );
            if !self.shown {
                self.naming = None;
                self.drag = Drag::Nothing;
                self.drop = Drop::Nowhere;
                self.going = None;
                self.over = None;
                self.selection.clear();
                self.told = self.told_now();
                self.hovered = None;
            }
            self.all_changed = true;
        }
        // Not while a name is typed or icons are dragged: the numbers of
        // the icons must not change under the hand.
        let busy = self.naming.is_some() || !matches!(self.drag, Drag::Nothing);
        if busy || time::uptime_ms().saturating_sub(self.read_at) < SETTLE_MS {
            return;
        }
        self.mark_leaving();
        if self.has_news() {
            // Reading the folder takes a while. A change in how things look
            // may come together with a reason to read: the background is not
            // to follow the windows only when that is done.
            self.show();
            // The icons get other numbers, and another one may stand under
            // the pointer: where something that is carried over them would go is
            // worked out again. The pointer may rest there and not move again
            // before it lets go.
            let drop = core::mem::replace(&mut self.drop, Drop::Nowhere);
            self.change_drop(&drop);
            self.read();
            if let Some((x, y, wish, own)) = self.over {
                self.carried_over(x, y, wish, own);
            }
        }
    }
}

/// Where the program begins.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!(
            "{}",
            tr("The Desktop draws the icons of the desktop, and the system has not given it the desktop to draw on.")
        );
        return 1;
    };
    let size = window.size();
    let mut view = View {
        window,
        size,
        grid: Grid::new(size.0, size.1),
        backdrop: theme::DESKTOP,
        shown: true,
        items: Vec::new(),
        hidden: 0,
        selection: Selection::new(),
        told: String::from("no icon selected"),
        told_places: String::new(),
        hovered: None,
        focused: false,
        drag: Drag::Nothing,
        drop: Drop::Nowhere,
        asked: None,
        asked_program: None,
        going: None,
        carried: None,
        over: None,
        told_over: String::new(),
        naming: None,
        wanted: None,
        kinds: Kinds::default(),
        follower: Follower::new(),
        places: Watch::new(places::BRANCH).ok(),
        read_at: 0,
        stale: false,
        settings: ["system/desktop", "user/desktop"].into_iter().filter_map(|branch| Watch::new(branch).ok()).collect(),
        types: Watch::new(programs::types::BRANCH).ok(),
        question: None,
        pending: Pending::Nothing,
        waiting: Vec::new(),
        jobs: Vec::new(),
        over_jobs: Vec::new(),
        changed: Vec::new(),
        all_changed: true,
        bin_full: false,
        reads: 0,
        pixels: cell::Cell::new(0),
    };
    view.read_settings();
    // What a cut left in the Recycle Bin is taken away before anything is
    // shown of it, and the log says what was found.
    match bin::tidy(&mut Disk) {
        Ok(tidied) => {
            if let Some(found) = tidied.said() {
                let _ = write_log(LogLevel::Ok, &format!("Tidied the Recycle Bin ({found})"));
            }
        }
        Err(error) => {
            let why = widgets::explain_in_english(error);
            let _ = write_log(LogLevel::Warn, &format!("Recycle Bin — it could not be tidied: {why}"));
        }
    }
    test_line!(
        "icons",
        "the desktop is {}x{}: {} columns of {} cells",
        size.0,
        size.1,
        view.grid.columns(),
        view.grid.rows()
    );
    view.read();
    view.show();
    let mut daily = daily::Daily::new();
    let mut backups = backup::Backups::new();
    loop {
        let mut wait = if view.jobs.is_empty() { WATCH_MS } else { FOLLOW_MS };
        loop {
            let windows: Vec<&Window> = view.jobs.iter().filter_map(|job| job.work.window()).chain([&*view.window]).collect();
            let Some((id, event)) = next_event(&windows, Some(wait)) else {
                break;
            };
            wait = 0;
            if event == WindowEvent::Close {
                view.close();
                return 0;
            }
            if id == view.window.id() {
                view.event(event);
            } else if let Some(job) = view.jobs.iter_mut().find(|job| job.work.window().is_some_and(|window| window.id() == id)) {
                job.work.handle(event);
            }
        }
        view.look();
        view.show();
        daily.look();
        backups.look();
    }
}
