//! The File Explorer: the program behind the "File Explorer" windows.
//!
//! What a window shows of a folder, and what copying, moving and deleting
//! mean, is in the `duffos-explorer` crate, which is tested on the machine
//! it is built on. This file is what the user sees and touches: the places
//! at the left, the bar with the way back and up and the search box, the
//! list with its columns, the menus of the right mouse button, and the
//! questions that are asked before something happens to a file.
//!
//! The Recycle Bin is one of the places. It is shown as the list of what
//! was deleted, with where each thing was and when it went, and what is
//! done there is another matter than in a folder: a thing is brought back
//! or deleted for good, and nothing is opened, named, made or pasted.
//!
//! "Computer" is another: it shows the disks as cards, which are in
//! [`disks`]. A disk is opened like a folder, and what is shown then is the
//! folder at its top. The bar at the top of the window says the way from there
//! to the folder that is shown, and a click on a step of it goes there. When
//! the disk goes that a window shows something of, the window shows what is
//! left: the disks.
//!
//! Everything is said in the language of the user, and follows at once when
//! another one is chosen. The places have a name in it too; the folders are
//! called as they are on the disk, in the list, in the way to them and in the
//! title. What the tests are told is English, but for the title, for what the
//! status bar says when something was done, and for the questions, which are
//! told as they are shown.

#![no_std]
#![no_main]

extern crate alloc;

mod disks;
mod rights;

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_desk::bin::{self, Thing};
use duffos_explorer::cards::Way;
use duffos_explorer::drop::{Dropping, Wish};
use duffos_explorer::ops::{self, Halt};
use duffos_explorer::several::{self, Words};
use duffos_explorer::words;
use duffos_explorer::{Column, Explorer, Files, Place, label_of, names, title_of};
use duffos_sdk::appearance::{self, Language};
use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::files::{self as fs, FsError, Listing, Metadata, Timestamp, WriteMode, path};
use duffos_sdk::follow::Follower;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent, Modifiers};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Chooser, Dialog, Edited, Look, Scrollbar, TextField, Touch};
use duffos_sdk::gui::window::{Cursor, MouseButton, Window, WindowEvent, next_event};
use duffos_sdk::lang::{self, Plain, Said, said, t, tf, tr, tr_name};
use duffos_sdk::programs::{Content, types};
use duffos_sdk::registry;
use duffos_sdk::volumes::{self, Volume};
use duffos_sdk::{clipboard, env, println, process, test_line, time};
use files::act::{self, Back, Pasted};
use files::work::{self, FOLLOW_MS, Task, Work};
use files::{Asker, Asking, Disk, Kinds, Opening, archive, stopped};

use disks::{Disks, Found};

// The size of the client area of a new window, and the smallest the
// program can work with.
duffos_sdk::program! {
    main: main,
    id: "explorer",
    name: "File Explorer",
    version: env!("CARGO_PKG_VERSION"),
    window: "720x470",
    window_min: "480x280",
    icon: "folder",
}

/// What the user sees the program called; also the end of the title of its
/// windows, behind the name of the folder.
const TITLE: &str = t!("File Explorer");

/// What the search box says while it is empty.
const SEARCH: &str = t!("Search this folder");

/// The folder a window shows if it is not told which.
const FIRST_FOLDER: &str = "/Home";
/// What the window shows at "Computer", where the model of the list keeps
/// the folder that is shown: the disks. It is no folder, and nothing on a
/// disk can be called so, because no name has a colon in it.
const COMPUTER: &str = "/:computer";
/// The picture of the place "Recycle Bin": a bin in lines of the colour of
/// the text, like the pictures of the other places. The picture the system
/// has for the bin is a coloured one, for the desktop and for menus.
const BIN_ICON: &str =
    "tint line 12 16 52 16 5, line 27 9 37 9 5, outline 16 14 32 44 5 5, line 27 27 27 48 4, line 37 27 37 48 4";
/// What the status bar says where something is asked for among the disks
/// that is done with files and folders.
const OPEN_THE_DISK: &str = t!("Open the disk to work with what is on it.");
/// What it says where something is asked for about a disk, and none is
/// selected.
const SELECT_A_DISK: &str = t!("Select a disk first.");
/// Where something is, in a sentence: in the folder that is shown, and in
/// another one.
const IN_THIS_FOLDER: &str = t!("in this folder");
const IN_THAT_FOLDER: &str = t!("in that folder");

const CELL: i32 = CELL_W as i32;
const SMALL: i32 = icons::SMALL as i32;
const HUGE: i32 = icons::HUGE as i32;
/// Room around the name of a step of the way, where a click counts and the
/// pointer shows.
const STEP_ROOM: i32 = 5;
/// Height of the bar along the top.
const TOOLBAR: i32 = theme::TOOLBAR_HEIGHT;
/// Height of a line of what stands above the list of a folder that cannot be read whole.
const NOTICE_LINE: i32 = 20;
/// Height of the headings of the columns.
const HEADER: i32 = 28;
/// Height of an entry of the list.
const ROW: i32 = theme::ROW_HEIGHT;
/// Height of a place at the left.
const PLACE_ROW: i32 = 32;
/// Width of the columns for the kind, for the size and for the date. In a
/// language with longer words they are wider: see [`Columns`].
const KIND_COLUMN: i32 = 100;
const SIZE_COLUMN: i32 = 84;
const DATE_COLUMN: i32 = 150;
/// Width of the column that says, in the Recycle Bin, where a thing was:
/// it stands where the kind does in a folder.
const WHERE_COLUMN: i32 = 150;
/// Room behind the heading of a column, for the arrow that says that the list
/// is in the order of it.
const HEADING_ARROW: i32 = SMALL + 4;
/// Room between the sizes, which end in a line, and the next column.
const SIZE_GAP: i32 = 18;
/// The date is left out of a list that is narrower than this, and the kind
/// out of one that is narrower than that; both are more where the columns are
/// wider.
const DATE_FROM_WIDTH: i32 = 400;
const KIND_FROM_WIDTH: i32 = 500;
/// Room that an arrow between two folders of the way takes.
const ARROW: i32 = SMALL + 8;
/// Entries the list moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;
/// How long the window waits for something to happen before it looks
/// whether the disk has changed.
const WATCH_MS: u64 = 500;
/// The folder is not read again sooner than this after it was read, however
/// much is going on on the disk.
const SETTLE_MS: u64 = 250;
/// How often the window asks what time it is, for "Today" and "Yesterday".
const CLOCK_MS: u64 = 20_000;
/// While something is carried this close to the upper or the lower edge of
/// the list, the list moves under it: one entry every so often.
const EDGE: i32 = 16;
const EDGE_MS: u64 = 120;
const OPEN: u16 = 1;
const OPEN_WINDOW: u16 = 2;
const CUT: u16 = 3;
const COPY: u16 = 4;
const PASTE: u16 = 5;
const RENAME: u16 = 6;
const DELETE: u16 = 7;
const PROPERTIES: u16 = 8;
const NEW_FOLDER: u16 = 9;
const NEW_TEXT_FILE: u16 = 10;
const REFRESH: u16 = 11;
const SORT_NAME: u16 = 12;
const SORT_SIZE: u16 = 13;
const SORT_MODIFIED: u16 = 14;
const SORT_KIND: u16 = 15;
const OPEN_WITH: u16 = 16;
const RESTORE: u16 = 17;
const EMPTY_BIN: u16 = 18;
const SHORTCUT: u16 = 19;
/// Work for the program Archive.
const EXTRACT_HERE: u16 = 40;
const EXTRACT_TO: u16 = 41;
const COMPRESS: u16 = 42;
/// What is done with a disk.
const EJECT: u16 = 43;
const CHECK: u16 = 44;
/// Work for the program Disks.
const MANAGE_DISKS: u16 = 45;
/// The items for the places follow from these numbers on.
const PLACE_OPEN: u16 = 20;
const PLACE_WINDOW: u16 = 30;

/// The picture of an entry in the list. A shortcut that leads nowhere
/// shows that it does.
fn picture_of(kinds: &mut Kinds, folder: &str, entry: &Metadata) -> Icon {
    if kinds.leads_nowhere(folder, entry) { Icon::Warning } else { kinds.icon_of(folder, entry) }
}

/// The name of an icon for the test scenarios.
fn icon_name(icon: Icon) -> &'static str {
    icon.name().unwrap_or("a drawing of its own")
}

/// What the Recycle Bin held when the window last read it; nothing while
/// another folder is shown.
type Things = Rc<RefCell<Vec<Thing>>>;

/// The volume as a window shows it: a folder as what lies in it, and the
/// Recycle Bin as the things that were deleted. Each of those is an entry
/// named by its number and its name (`7/letter.txt`, which is also where
/// it lies below the folder of the bin), with the moment it was deleted
/// for a date.
///
/// "Computer" is no folder at all: what is listed there are the disks.
struct Shown<'a> {
    things: Things,
    disks: Found,
    disk: Asking,
    /// Is told what is listed, before it is. Not of the disks, which the
    /// window asks for by itself.
    follower: &'a mut Follower,
}

impl Files for Shown<'_> {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        self.list_readable(folder)?.all()
    }

    fn list_readable(&mut self, folder: &str) -> Result<Listing, FsError> {
        let mut things = self.things.borrow_mut();
        things.clear();
        if folder == COMPUTER {
            return disks::entries(&self.disks).map(Listing::whole);
        }
        self.follower.look_at([folder]);
        if Place::of(folder) != Some(Place::Bin) {
            let listing = self.disk.list_readable(folder).inspect_err(|error| self.follower.was_refused(*error))?;
            if let Some(why) = listing.missing {
                self.follower.was_refused(why);
            }
            return Ok(listing);
        }
        *things = bin::list_and_follow(&mut self.disk, &mut |folder| self.follower.and_at(folder))
            .inspect_err(|error| self.follower.was_refused(*error))?;
        let entries = things
            .iter()
            .map(|thing| Metadata {
                name: thing.entry(),
                is_dir: thing.is_dir,
                size: thing.size,
                modified: thing.when,
            })
            .collect();
        Ok(Listing::whole(entries))
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        self.disk.metadata(path)
    }

    fn read_at(&mut self, path: &str, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        self.disk.read_at(path, offset, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8], mode: WriteMode) -> Result<(), FsError> {
        self.disk.write(path, data, mode)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.disk.create_dir(path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.disk.remove(path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.disk.rename(from, to)
    }

    fn sync(&mut self, path: &str) -> Result<(), FsError> {
        self.disk.sync(path)
    }

    fn is_in_order(&self, path: &str) -> bool {
        path == COMPUTER
    }
}

/// The volume for things that come into a folder, and what an administrator is asked for if he
/// has to allow that.
fn bringing(paths: &[String], moves: bool, folder: &str) -> Asking {
    let what = several::called(&act::names_in(paths));
    let place = act::said_path(folder);
    let reason = if moves {
        said!("Move {what} to {folder}", what = what, folder = Plain(&place))
    } else {
        said!("Copy {what} to {folder}", what = what, folder = Plain(&place))
    };
    Asking::to(reason, paths.iter().map(String::as_str).chain([folder]))
}

/// The thing in the bin that an entry of its list stands for.
fn thing_of<'a>(things: &'a [Thing], entry: &Metadata) -> Option<&'a Thing> {
    let (number, name) = entry.name.split_once(path::SEPARATOR)?;
    let number: u32 = number.parse().ok()?;
    things.iter().find(|thing| thing.number == number && thing.name == name)
}

/// Where a thing in the bin was, as its list says it: the folders from the
/// top on, without the volume in front where there is more to say.
fn where_was(thing: &Thing) -> String {
    if thing.from.is_none() {
        return String::from(tr("Not known"));
    }
    match act::way_to(thing.home()).as_slice() {
        [] => String::new(),
        [only] => String::from(*only),
        [_, folders @ ..] => folders.join(" > "),
    }
}

/// The parts of the window that do something when they are clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Nothing,
    Back,
    Up,
    New,
    Search,
    /// A step of the way in the bar that leads somewhere else than where
    /// the window is, by its number among the steps that are shown.
    Way(usize),
    /// A place at the left, by its number.
    Place(usize),
    /// The heading of a column.
    Header(Column),
    /// An entry of the list, by its number in the list. Among the disks
    /// of the computer, a disk.
    Row(usize),
    /// Among the disks, the part of one that closes it so that it can be taken
    /// out.
    Eject(usize),
    /// The part of the list where no entry is.
    List,
    Scrollbar,
}

/// What the mouse is doing while its left button is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Nothing,
    /// Holding something that acts when the button is let go on it.
    Button(Target),
    /// Moving the handle of the scroll bar.
    Scroll,
    /// Selecting text in the search box.
    Search,
    /// Holding an entry of the list, which goes with the pointer once the
    /// pointer has gone far enough. `narrow` says that the entry is one of
    /// several that are selected: they stay selected for as long as the
    /// button is held, to be dragged together, and a release without a
    /// drag selects this one alone.
    Rows { index: usize, narrow: bool },
    /// The system carries what was taken from the list. Until it says how
    /// that ended, the mouse is not this window's.
    Carried,
}

/// Where the things that are carried over the window would go if they were
/// let go now.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Over {
    /// Where the pointer is, and what the keys say that are held.
    x: i32,
    y: i32,
    wish: Wish,
    /// The part of the window the pointer is over.
    under: Target,
    /// The part that stands for the folder that would take the things: a
    /// place, an entry that is a folder, or the list for the folder that is
    /// shown.
    target: Target,
    /// That folder; `None` where the window takes nothing.
    folder: Option<String>,
    effect: Effect,
}

/// A step of the way to what the window shows, as the bar has it: the
/// computer, the disk, a folder.
struct Step {
    name: String,
    /// What a click on it shows.
    folder: String,
    /// Where its name stands, with a little room around it.
    area: Rect,
    /// An arrow stands before it.
    arrow: bool,
}

/// How wide the columns of the list are: as wide as the constants say, or as
/// the words of the language need.
struct Columns {
    kind: i32,
    /// What stands in place of the kind in the Recycle Bin: where a thing was.
    place: i32,
    size: i32,
    date: i32,
}

impl Columns {
    /// For the language in use.
    fn new() -> Self {
        let heading = |column, in_bin| font::text_width(tr(column_name(column, in_bin)));
        // The kinds the system has a name for: the longest of them is shown
        // whole, one that the registry names may be cut.
        let kinds = [types::PROGRAM, types::PACKAGE, types::SHORTCUT, "txt", "png", ""].map(|ending| types::of(ending, |_| None).name);
        let widest = kinds.iter().chain([&types::FOLDER]).map(|name| font::text_width(&lang::shown(name).to_string())).max();
        Self {
            kind: KIND_COLUMN.max(widest.unwrap_or(0) + 6).max(heading(Column::Kind, false) + HEADING_ARROW),
            place: WHERE_COLUMN.max(heading(Column::Kind, true) + HEADING_ARROW),
            size: SIZE_COLUMN.max(heading(Column::Size, false) + SIZE_GAP + 2),
            date: DATE_COLUMN.max(heading(Column::Modified, false).max(heading(Column::Modified, true)) + HEADING_ARROW),
        }
    }

    /// How much wider the list has to be than in English to have room for the
    /// date, and to have room for the kind as well.
    fn more(&self) -> (i32, i32) {
        let date = self.size - SIZE_COLUMN + self.date - DATE_COLUMN;
        (date, date + self.kind - KIND_COLUMN)
    }
}

/// Where the parts of the window are.
struct Layout {
    back: Rect,
    up: Rect,
    new: Rect,
    search: Rect,
    /// Where the way to the folder is written.
    way: Rect,
    sidebar: Rect,
    /// Where it stands that not all of the folder can be read; without height if it can.
    notice: Rect,
    header: Rect,
    /// The entries of the list.
    list: Rect,
    scrollbar: Rect,
    status: Rect,
    /// Where the columns for the kind, the size and the date begin; the
    /// name has what is in front. The date has no room in a narrow window:
    /// then it begins where the columns end. The kind has none in a window
    /// that is a little wider: then it begins where the size does.
    kind_x: i32,
    size_x: i32,
    date_x: i32,
    /// Where the columns end.
    right: i32,
    rows: usize,
}

struct View {
    window: Rc<Window>,
    model: Explorer,
    /// What the Recycle Bin holds, while it is the bin that is shown.
    things: Things,
    /// The disk of the system, for what it is called. Asked for when the window
    /// opens.
    disk: Option<Volume>,
    /// The disks of the computer, for when they are what is shown.
    disks: Disks,
    /// A click has just opened or closed a disk: the second one of a double click is not
    /// for what the list has shown since at that place.
    clicked_disk: bool,
    /// What the kinds of files are called and look like.
    kinds: Rc<RefCell<Kinds>>,
    /// Says when the registry names a kind differently.
    kinds_watch: Option<registry::Watch>,
    /// The language everything was last said in, and how wide the columns
    /// are for it.
    language: Language,
    columns: Columns,
    /// Size of the client area.
    size: (i32, i32),
    search: TextField,
    scrollbar: Scrollbar,
    /// Shown in the status bar until the next thing happens.
    message: String,
    /// The window is the one in front.
    focused: bool,
    hover: Target,
    drag: Drag,
    /// Where the button went down on an entry that may be dragged.
    start: drag::Start,
    /// What letting go of the things that are carried over the window
    /// would do; `None` while nothing is carried over it.
    over: Option<Over>,
    /// The files and folders that are carried over the window: asked for
    /// once, when they come. Nothing in it if something else is carried.
    carried: Option<Vec<String>>,
    /// The list moves up (-1) or down (1) under what is carried at its
    /// edge, and when it last did.
    edge: isize,
    edged_at: u64,
    /// The menu of the "New" button is open.
    new_open: bool,
    /// It was put away by the event before this one.
    new_closed: bool,
    /// The menu that is open is the one of the search box.
    menu_for_search: bool,
    /// Says when the folder that is shown may be another one by now.
    follower: Follower,
    /// When the folder was last read, and when it was last asked whether it
    /// has to be.
    read_at: u64,
    asked_at: u64,
    /// What time it is, more or less, and when the clock was last asked.
    now: Timestamp,
    clock_at: u64,
    /// Something changed that shows.
    stale: bool,
    title: String,
    /// What the test scenarios were last told.
    told: String,
    told_list: String,
    told_selected: String,
}

/// What came of some work, and the disk it was done with.
struct Done<T> {
    result: T,
    disk: Asking,
    was_stopped: bool,
}

/// What became of an event.
#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

/// The picture beside a place: a few lines in the colour of the text, for
/// every place alike. The drawing of the bin is read once and kept.
fn icon_of_place(place: Place) -> Icon {
    match place {
        Place::Home => Icon::Home,
        Place::Documents => Icon::Documents,
        Place::Pictures => Icon::Pictures,
        Place::Computer => Icon::Computer,
        Place::Bin => Icon::from_description(BIN_ICON).unwrap_or(Icon::Bin),
    }
}

/// What a click on a place shows: the folder it stands for, and at
/// "Computer" the disks.
fn shown_at(place: Place) -> &'static str {
    match place {
        Place::Computer => COMPUTER,
        place => place.path(),
    }
}

/// What a column is called, in English. In the Recycle Bin, two of them say
/// something else than in a folder.
fn column_name(column: Column, in_bin: bool) -> &'static str {
    match (column, in_bin) {
        (Column::Name, _) => t!("Name"),
        (Column::Kind, false) => t!("Kind"),
        (Column::Kind, true) => t!("Where it was"),
        (Column::Size, _) => t!("Size"),
        (Column::Modified, false) => t!("Date modified"),
        (Column::Modified, true) => t!("Date deleted"),
    }
}

impl View {
    fn new(window: Rc<Window>, folder: &str) -> Self {
        let (width, height) = window.size();
        // Asked for before the first kind is: a change in between is told.
        let kinds_watch = registry::Watch::new(types::BRANCH).ok();
        let kinds = Rc::new(RefCell::new(Kinds::default()));
        let things: Things = Rc::new(RefCell::new(Vec::new()));
        let disks = Disks::new();
        let mut follower = Follower::new();
        let shown =
            &mut Shown { things: things.clone(), disks: disks.found.clone(), disk: Asking::nobody(), follower: &mut follower };
        let mut model = Explorer::new(folder, 1, shown);
        let namer = kinds.clone();
        let binned = things.clone();
        // The column of the kinds says, in the bin, where a thing was, and
        // that is what the list is put in order by there.
        model.set_kinds(Box::new(move |entry| match thing_of(&binned.borrow(), entry) {
            Some(thing) => where_was(thing),
            None => lang::shown(&namer.borrow_mut().name_of(entry)).to_string(),
        }));
        let mut view = Self {
            window,
            model,
            things,
            disk: volumes::of(path::ROOT).ok(),
            disks,
            clicked_disk: false,
            kinds,
            kinds_watch,
            language: appearance::look().language,
            columns: Columns::new(),
            size: (width as i32, height as i32),
            search: TextField::new(tr(SEARCH)).with_icon(Icon::Search),
            scrollbar: Scrollbar::new(true),
            message: String::new(),
            focused: true,
            hover: Target::Nothing,
            drag: Drag::Nothing,
            start: drag::Start::new(),
            over: None,
            carried: None,
            edge: 0,
            edged_at: 0,
            new_open: false,
            new_closed: false,
            menu_for_search: false,
            follower,
            read_at: time::uptime_ms(),
            asked_at: time::uptime_ms(),
            now: fs::clock(),
            clock_at: time::uptime_ms(),
            stale: true,
            title: String::new(),
            told: String::new(),
            told_list: String::new(),
            told_selected: String::new(),
        };
        if view.in_computer() {
            view.sync();
        } else {
            view.leave_if_gone();
        }
        view
    }

    // --- Where things are --------------------------------------------------

    /// Whether the window shows the Recycle Bin.
    fn in_bin(&self) -> bool {
        Place::of(self.model.folder()) == Some(Place::Bin)
    }

    /// Whether the window shows the disks of the computer.
    fn in_computer(&self) -> bool {
        self.model.folder() == COMPUTER
    }

    /// What the disk of the system is called.
    fn disk_name(&self) -> String {
        String::from(self.disk.as_ref().map_or(tr(Place::Computer.label()), Volume::title))
    }

    /// What a folder is called where the window names it: as
    /// [`title_of`] calls it, but the folder at the top of the disk of the
    /// system as that disk, and what is above it "Computer".
    fn name_of(&self, folder: &str) -> String {
        if folder == COMPUTER {
            String::from(tr(Place::Computer.label()))
        } else if folder == path::ROOT {
            self.disk_name()
        } else {
            String::from(title_of(folder))
        }
    }

    /// The list summed up in a few words, for the status bar.
    fn status(&self) -> Said {
        if !self.in_computer() {
            return self.model.status();
        }
        match self.model.total() {
            _ if self.disks.is_looking() => said!("Looking at the disks..."),
            1 => said!("1 disk"),
            disks => said!("{count} disks", count = Plain(disks)),
        }
    }

    /// Whether there is something above what is shown: above a folder the
    /// folder it lies in, above the top of the disk the disks.
    fn can_go_up(&self) -> bool {
        !self.in_computer()
    }

    fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let control_y = (TOOLBAR - theme::CONTROL_HEIGHT) / 2;
        let back = Rect::new(8, control_y, theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let up = Rect::new(back.right() + 4, control_y, theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let search_width = (width / 3).clamp(120, 220);
        let search = Rect::new(width - 10 - search_width, control_y, search_width, theme::CONTROL_HEIGHT);
        let new_width = SMALL + 6 + font::text_width(tr("New")) + 24;
        let new = Rect::new(search.x - 8 - new_width, control_y, new_width, theme::CONTROL_HEIGHT);
        let way_x = up.right() + 12;
        let way = Rect::new(way_x, 0, (new.x - 12 - way_x).max(0), TOOLBAR);

        let status = Rect::new(0, height - theme::STATUS_HEIGHT, width, theme::STATUS_HEIGHT);
        let sidebar_width = if width < 580 { 132 } else { 156 };
        let sidebar = Rect::new(0, TOOLBAR, sidebar_width, (status.y - TOOLBAR).max(0));
        // The disks have no columns, and so no headings.
        let in_computer = self.in_computer();
        let header_height = if in_computer { 0 } else { HEADER };
        let beside = (width - sidebar.right()).max(0);
        let lines = self.notice(beside).len() as i32;
        let notice = Rect::new(sidebar.right(), TOOLBAR, beside, if lines > 0 { lines * NOTICE_LINE + 12 } else { 0 });
        let header = Rect::new(notice.x, notice.bottom(), beside, header_height);
        let list = Rect::new(header.x, header.bottom(), header.w, (status.y - header.bottom()).max(0));
        // The room of the scroll bar stays free whether there is one or
        // not, so that the columns stay where they are.
        let right = width - theme::SCROLLBAR;
        let (more_for_date, more_for_kind) = self.columns.more();
        let date_x = if header.w < DATE_FROM_WIDTH + more_for_date { right } else { right - self.columns.date };
        let size_x = date_x - self.columns.size;
        Layout {
            back,
            up,
            new,
            search,
            way,
            sidebar,
            notice,
            header,
            list,
            scrollbar: Rect::new(right, list.y, theme::SCROLLBAR, list.h),
            status,
            kind_x: if header.w < KIND_FROM_WIDTH + more_for_kind {
                size_x
            } else if self.in_bin() {
                size_x - self.columns.place
            } else {
                size_x - self.columns.kind
            },
            size_x,
            date_x,
            right,
            // The disks are scrolled by themselves.
            rows: if in_computer { self.model.entries().len().max(1) } else { (list.h / ROW).max(1) as usize },
        }
    }

    /// What stands above the list where not all of the folder can be read, in lines for a
    /// place that is so wide.
    fn notice(&self, width: i32) -> Vec<String> {
        match self.model.missing() {
            Some(why) => {
                let room = (width - 14 - SMALL - 8 - 14) / CELL;
                widgets::wrap(&several::not_whole(widgets::explain(why)), room.max(1) as usize)
            }
            None => Vec::new(),
        }
    }

    /// The way to what the window shows, a step for each thing on it: the
    /// computer, the disk, and the folders down to the one that is shown.
    /// Of a long way, the end. The Recycle Bin is a place of its own,
    /// wherever its folder lies.
    fn way(&self, layout: &Layout) -> Vec<Step> {
        let mut steps: Vec<(String, String)> = Vec::new();
        if self.in_bin() {
            steps.push((String::from(tr(Place::Bin.label())), String::from(Place::Bin.path())));
        } else {
            steps.push((String::from(tr(Place::Computer.label())), String::from(COMPUTER)));
            if !self.in_computer() {
                // The folder the other volumes are in is none that people see.
                let is_beside = path::volume_of(self.model.folder()).is_some();
                if !is_beside {
                    steps.push((self.disk_name(), String::from(path::ROOT)));
                }
                let mut folder = String::new();
                for (index, name) in path::components(self.model.folder()).enumerate() {
                    folder.push(path::SEPARATOR);
                    folder.push_str(name);
                    if index > 0 || !is_beside {
                        steps.push((String::from(name), folder.clone()));
                    }
                }
            }
        }
        let width = |steps: &[(String, String)]| {
            steps.iter().map(|(name, _)| font::text_width(name)).sum::<i32>() + (steps.len() as i32 - 1) * ARROW
        };
        let mut first = 0;
        while first + 1 < steps.len() && width(&steps[first..]) > layout.way.w {
            first += 1;
        }
        let top = layout.way.y + (layout.way.h - theme::CONTROL_HEIGHT) / 2;
        let mut x = layout.way.x;
        let mut way = Vec::new();
        for (index, (name, folder)) in steps.into_iter().enumerate().skip(first) {
            let arrow = index > first;
            if arrow {
                x += ARROW;
            }
            let width = font::text_width(&name).min((layout.way.right() - x).max(0));
            way.push(Step {
                name,
                folder,
                area: Rect::new(x - STEP_ROOM, top, width + 2 * STEP_ROOM, theme::CONTROL_HEIGHT),
                arrow,
            });
            x += width;
        }
        way
    }

    fn place_rect(&self, layout: &Layout, index: usize) -> Rect {
        Rect::new(
            6,
            layout.sidebar.y + 8 + index as i32 * PLACE_ROW,
            layout.sidebar.w - 12,
            PLACE_ROW - 2,
        )
    }

    fn row_rect(&self, layout: &Layout, row: usize) -> Rect {
        Rect::new(layout.list.x, layout.list.y + row as i32 * ROW, layout.right - layout.list.x, ROW)
    }

    /// Where the heading of a column is. The kind and the date may have no
    /// room.
    fn header_rect(&self, layout: &Layout, column: Column) -> Rect {
        let (from, to) = match column {
            Column::Name => (layout.header.x, layout.kind_x),
            Column::Kind => (layout.kind_x, layout.size_x),
            Column::Size => (layout.size_x, layout.date_x),
            Column::Modified => (layout.date_x, layout.right),
        };
        Rect::new(from, layout.header.y, (to - from).max(0), layout.header.h - 1)
    }

    fn target_at(&self, x: i32, y: i32) -> Target {
        let layout = self.layout();
        if self.search.contains(x, y) {
            return Target::Search;
        }
        for (target, rect) in [(Target::Back, layout.back), (Target::Up, layout.up), (Target::New, layout.new)] {
            if rect.contains(x, y) {
                return target;
            }
        }
        if layout.way.contains(x, y) {
            // The last step is where the window is already.
            let way = self.way(&layout);
            let leading = way.len().saturating_sub(1);
            let step = way.iter().take(leading).position(|step| step.area.contains(x, y));
            return step.map_or(Target::Nothing, Target::Way);
        }
        if let Some(index) = (0..Place::ALL.len()).find(|&index| self.place_rect(&layout, index).contains(x, y)) {
            return Target::Place(index);
        }
        if self.scrollbar.contains(x, y) {
            return Target::Scrollbar;
        }
        if self.in_computer() {
            // The disks stand where the list of a folder does.
            return if layout.list.contains(x, y) { self.disk_target(&layout, x, y) } else { Target::Nothing };
        }
        for column in [Column::Name, Column::Kind, Column::Size, Column::Modified] {
            if self.header_rect(&layout, column).contains(x, y) {
                return Target::Header(column);
            }
        }
        if layout.list.contains(x, y) {
            let row = ((y - layout.list.y) / ROW) as usize;
            let index = self.model.top() + row;
            return if row < layout.rows && index < self.model.entries().len() && x < layout.right {
                Target::Row(index)
            } else {
                Target::List
            };
        }
        Target::Nothing
    }

    /// Tells the parts that keep their own place where they are.
    fn arrange(&mut self) {
        let layout = self.layout();
        self.search.place(layout.search);
        self.model.set_rows(layout.rows);
        if self.in_computer() {
            self.arrange_disks(&layout);
        } else {
            self.scrollbar
                .set(layout.scrollbar, self.model.entries().len(), layout.rows, self.model.top());
        }
    }

    /// The scroll bar was moved.
    fn scroll_to(&mut self, top: usize) {
        if self.in_computer() {
            self.disks.top = top as i32;
        } else {
            self.model.scroll_to(top);
        }
        self.stale = true;
    }

    /// Scrolls by so many entries. Returns whether there was room for that.
    fn scroll(&mut self, rows: isize) -> bool {
        if self.in_computer() {
            return self.scroll_disks(rows);
        }
        let top = self.model.top();
        self.model.scroll(rows);
        self.model.top() != top
    }

    // --- Drawing -----------------------------------------------------------

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let layout = self.layout();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        if self.in_computer() {
            self.paint_disks(&mut painter, &layout);
        } else {
            self.paint_list(&mut painter, &layout);
        }
        self.paint_sidebar(&mut painter, &layout);
        self.paint_toolbar(&mut painter, &layout, bounds);

        // The status bar.
        painter.fill(layout.status, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, layout.status.y, bounds.w, 1), theme::DIVIDER);
        let y = text_y(layout.status) + 1;
        // While the disks are looked for, that stands where they will be.
        let status = if self.in_computer() && self.disks.is_looking() {
            String::new()
        } else {
            lang::shown(&self.status()).to_string()
        };
        let after = painter.text(theme::PADDING, y, &status, theme::TEXT_MUTED);
        let about;
        let words = if !self.message.is_empty() {
            &self.message
        } else if self.in_computer() {
            // The disk that is selected, and the room on it.
            about = self.about_chosen_disk();
            &about
        } else if let Some(entry) = self.model.selected_entry() {
            let kind = self.kinds.borrow_mut().name_of(entry);
            let (name, kind) = (label_of(&entry.name), lang::shown(&kind));
            about = if entry.is_dir {
                format!("{name} - {kind}")
            } else {
                format!("{name} - {kind}, {}", words::size(entry.size))
            };
            &about
        } else if self.model.chosen().len() > 1 {
            // Several: how many, and how large if they are all files.
            let chosen = self.model.chosen_entries();
            about = if chosen.iter().any(|entry| entry.is_dir) {
                tf!("{count} things selected", count = chosen.len())
            } else {
                let bytes: u64 = chosen.iter().map(|entry| entry.size).sum();
                tf!("{count} things selected, {size}", count = chosen.len(), size = words::size(bytes))
            };
            &about
        } else {
            ""
        };
        let room = bounds.w - theme::PADDING - after - 3 * CELL;
        if !words.is_empty() && room > 4 * CELL {
            let width = font::text_width(words).min(room);
            painter.text_fitted(
                bounds.w - theme::PADDING - width,
                y,
                words,
                width,
                theme::TEXT_MUTED,
                Weight::Regular,
            );
        }
        if self.in_computer() {
            self.paint_disk_hint(&mut painter, &layout);
        }
    }

    fn paint_toolbar(&self, painter: &mut Painter<'_, '_>, layout: &Layout, bounds: Rect) {
        painter.fill(Rect::new(0, 0, bounds.w, TOOLBAR), theme::SURFACE);
        painter.fill(Rect::new(0, TOOLBAR - 1, bounds.w, 1), theme::DIVIDER);
        let touch = |target: Target| Touch::new(self.hover == target, self.drag == Drag::Button(target));
        widgets::icon_button(
            painter,
            layout.back,
            Icon::Back,
            touch(Target::Back).disabled(!self.model.can_go_back()),
        );
        widgets::icon_button(
            painter,
            layout.up,
            Icon::Up,
            touch(Target::Up).disabled(!self.can_go_up()),
        );

        // The way to what is shown. Every step but the last leads
        // somewhere else, and shows under the pointer that it does.
        let way = self.way(layout);
        let y = text_y(layout.way);
        for (index, step) in way.iter().enumerate() {
            let x = step.area.x + STEP_ROOM;
            if step.arrow {
                painter.icon(
                    Icon::ChevronRight,
                    icons::SMALL,
                    x - ARROW + 4,
                    layout.way.y + (layout.way.h - SMALL) / 2,
                    theme::TEXT_FAINT,
                );
            }
            if index + 1 == way.len() {
                let room = step.area.w - 2 * STEP_ROOM;
                painter.text_fitted(x, y, &step.name, room, theme::TEXT, Weight::Bold);
                continue;
            }
            let target = Target::Way(index);
            let touched = self.hover == target;
            if touched {
                let held = self.drag == Drag::Button(target);
                painter.round(step.area, theme::RADIUS_CONTROL, if held { theme::PRESSED } else { theme::HOVER });
            }
            painter.text(x, y, &step.name, if touched { theme::TEXT } else { theme::TEXT_MUTED });
        }

        let new = Touch {
            hovered: self.hover == Target::New || self.new_open,
            pressed: self.new_open,
            ..Touch::default()
        };
        // Nothing is made in the Recycle Bin, and nothing among the disks.
        let nothing_new = self.in_bin() || self.in_computer();
        widgets::icon_text_button(painter, layout.new, Icon::Plus, tr("New"), Look::Plain, new.disabled(nothing_new));
        self.search.paint(painter);
    }

    fn paint_sidebar(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.sidebar, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(layout.sidebar.right() - 1, layout.sidebar.y, 1, layout.sidebar.h), theme::DIVIDER);
        // "Computer" is where the disks are shown; the folder at the top
        // of a disk is a step further, and no place.
        let here = if self.in_computer() {
            Some(Place::Computer)
        } else {
            Place::of(self.model.folder()).filter(|&place| place != Place::Computer)
        };
        for (index, place) in Place::ALL.into_iter().enumerate() {
            let area = self.place_rect(layout, index);
            if area.bottom() > layout.sidebar.bottom() {
                break;
            }
            let target = Target::Place(index);
            if self.takes() == Some(target) {
                // What is carried would go here.
                painter.panel(area, theme::RADIUS_CONTROL, theme::SELECTION, theme::ACCENT_MARK);
            } else if self.drag == Drag::Button(target) && self.hover == target {
                painter.round(area, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if here == Some(place) {
                painter.round(area, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == target {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            painter.icon(icon_of_place(place), icons::SMALL, area.x + 10, area.y + (area.h - SMALL) / 2, theme::TEXT);
            let x = area.x + 10 + SMALL + 10;
            painter.text_fitted(x, text_y(area), tr(place.label()), area.right() - 6 - x, theme::TEXT, Weight::Regular);
        }
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let entries = self.model.entries();
        let folder = self.model.folder();
        let name_x = layout.list.x + 14 + SMALL + 8;
        let size_right = layout.date_x - SIZE_GAP;
        let with_kind = layout.kind_x < layout.size_x;
        let with_date = layout.date_x < layout.right;
        let mut kinds = self.kinds.borrow_mut();
        let things = self.things.borrow();
        // What was cut is on its way out of here, and looks it.
        let cut = match clipboard::files() {
            Some((paths, true)) => paths,
            _ => Vec::new(),
        };

        for row in 0..layout.rows {
            let index = self.model.top() + row;
            let Some(entry) = entries.get(index) else {
                break;
            };
            let area = self.row_rect(layout, row);
            if area.bottom() > layout.list.bottom() {
                break;
            }
            let band = Rect::new(area.x + 4, area.y + 1, area.w - 8, area.h - 2);
            let active = self.focused && !self.search.is_focused();
            let fill = if self.model.is_chosen(index) {
                Some(if active { theme::SELECTION } else { theme::HOVER_CHROME })
            } else if self.hover == Target::Row(index) {
                Some(theme::HOVER)
            } else {
                None
            };
            // The mark has a line around it where it is not simply the one
            // entry that is chosen: that is where the keys go on from.
            let marked = active && self.model.mark() == Some(index) && self.model.selected() != Some(index);
            // A folder that would take what is carried shows it.
            let (fill, marked) = if self.takes() == Some(Target::Row(index)) {
                (Some(theme::SELECTION), true)
            } else {
                (fill, marked)
            };
            match (fill, marked) {
                (Some(color), true) => painter.panel(band, theme::RADIUS_CONTROL, color, theme::ACCENT_MARK),
                (None, true) => painter.panel(band, theme::RADIUS_CONTROL, theme::SURFACE, theme::ACCENT_MARK),
                (Some(color), false) => painter.round(band, theme::RADIUS_CONTROL, color),
                (None, false) => {}
            }
            let leaving = !cut.is_empty() && {
                let full = path::join(folder, &entry.name);
                cut.iter().any(|other| other.eq_ignore_ascii_case(&full))
            };
            let icon = picture_of(&mut kinds, folder, entry);
            painter.icon(icon, icons::SMALL, area.x + 14, area.y + (area.h - SMALL) / 2, theme::TEXT);
            let y = text_y(area);
            painter.text_fitted(
                name_x,
                y,
                label_of(&entry.name),
                layout.kind_x - 6 - name_x,
                if leaving { theme::TEXT_FAINT } else { theme::TEXT },
                Weight::Regular,
            );
            if with_kind {
                // In the bin, where the thing was.
                let kind = match thing_of(&things, entry) {
                    Some(thing) => where_was(thing),
                    None => lang::shown(&kinds.name_of(entry)).to_string(),
                };
                let room = layout.size_x - layout.kind_x - 6;
                painter.text_fitted(layout.kind_x, y, &kind, room, theme::TEXT_MUTED, Weight::Regular);
            }
            if !entry.is_dir {
                let size = words::size(entry.size);
                painter.text(size_right - font::text_width(&size), y, &size, theme::TEXT_MUTED);
            }
            if with_date {
                let date = words::date(entry.modified, self.now);
                painter.text_fitted(
                    layout.date_x,
                    y,
                    &date,
                    layout.right - layout.date_x,
                    theme::TEXT_MUTED,
                    Weight::Regular,
                );
            }
        }
        if entries.is_empty() {
            let words = match (self.model.error(), path::volume_of(folder)) {
                // Nobody can use the files of a disk meanwhile.
                (Some(FsError::InUse), Some(disk)) => {
                    tf!("The disk {disk} is being checked. What is on it is shown again when that is done.", disk = disk)
                }
                (Some(error), _) => tf!("This folder cannot be shown. {why}", why = widgets::explain(error)),
                (None, _) => match (self.model.search(), self.in_bin()) {
                    ("", true) => String::from(tr(several::BIN_IS_EMPTY)),
                    ("", false) => String::from(tr("This folder is empty.")),
                    (words, true) => tf!("Nothing in the Recycle Bin has \"{words}\" in its name.", words = words),
                    (words, false) => tf!("Nothing in this folder has \"{words}\" in its name.", words = words),
                },
            };
            let columns = ((layout.right - layout.list.x - 28) / CELL).max(1) as usize;
            for (index, line) in widgets::wrap(&words, columns).iter().enumerate() {
                painter.text(layout.list.x + 14, layout.list.y + 12 + index as i32 * 20, line, theme::TEXT_MUTED);
            }
        }
        if self.takes() == Some(Target::List) {
            // What is carried would go into the folder that is shown.
            let around = Rect::new(layout.list.x + 2, layout.list.y + 1, layout.right - layout.list.x - 4, layout.list.h - 2);
            painter.stroke(around, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        self.scrollbar.paint(painter, self.hover == Target::Scrollbar);

        if layout.notice.h > 0 {
            painter.fill(layout.notice, theme::SURFACE);
            let (x, y) = (layout.notice.x + 14, layout.notice.y + 6);
            painter.icon(Icon::Warning, icons::SMALL, x, y + (NOTICE_LINE - SMALL) / 2, theme::TEXT);
            for (index, line) in self.notice(layout.notice.w).iter().enumerate() {
                painter.text(x + SMALL + 8, y + 2 + index as i32 * NOTICE_LINE, line, theme::TEXT);
            }
        }

        // The headings of the columns.
        painter.fill(layout.header, theme::SURFACE);
        painter.fill(Rect::new(layout.header.x, layout.header.bottom() - 1, layout.header.w, 1), theme::DIVIDER);
        let sorting = self.model.sorting();
        for column in [Column::Name, Column::Kind, Column::Size, Column::Modified] {
            let area = self.header_rect(layout, column);
            if area.w == 0 {
                continue;
            }
            let target = Target::Header(column);
            if self.drag == Drag::Button(target) && self.hover == target {
                painter.fill(area, theme::PRESSED);
            } else if self.hover == target {
                painter.fill(area, theme::HOVER);
            }
            let label = tr(column_name(column, self.in_bin()));
            let sorted = sorting.column == column;
            let color = if sorted { theme::TEXT } else { theme::TEXT_MUTED };
            let arrow = if sorting.ascending { Icon::ChevronUp } else { Icon::ChevronDown };
            let arrow_y = area.y + (area.h - SMALL) / 2;
            match column {
                // The sizes are in a line at their right ends, and so is
                // their heading.
                Column::Size => {
                    let x = size_right - font::text_width(label);
                    painter.text(x, text_y(area), label, color);
                    if sorted {
                        // The arrow stands in front, or behind where a long
                        // heading leaves no room for it there.
                        let front = x - SMALL - 2;
                        let arrow_x = if front < area.x { size_right + 1 } else { front };
                        painter.icon(arrow, icons::SMALL, arrow_x, arrow_y, theme::TEXT_MUTED);
                    }
                }
                Column::Name | Column::Kind | Column::Modified => {
                    let x = if column == Column::Name { area.x + 14 } else { area.x };
                    let after = painter.text(x, text_y(area), label, color);
                    if sorted {
                        painter.icon(arrow, icons::SMALL, after + 4, arrow_y, theme::TEXT_MUTED);
                    }
                }
            }
        }
    }

    /// Looks whether the user has chosen another language, and says in it what
    /// the window keeps. Everything else is said anew whenever it is drawn.
    fn follow_language(&mut self) {
        let language = appearance::look().language;
        if language == self.language {
            return;
        }
        self.language = language;
        self.columns = Columns::new();
        self.search.set_hint(tr(SEARCH));
        // It was said in the other language, about something that is done.
        self.message.clear();
        self.model.kinds_changed();
        if self.in_computer() {
            // A disk without a name of its own is called something else.
            self.sync();
            self.stale = false;
        }
    }

    /// Brings the window up to date with the list.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.follow_language();
        self.arrange();
        let title = format!("{} - {}", self.name_of(self.model.folder()), tr(TITLE));
        if title != self.title {
            self.window.set_title(&title);
            test_line!("explorer", "title: {title}");
            self.title = title;
        }
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            let sorting = self.model.sorting();
            let holds = match self.model.error() {
                Some(error) => format!("cannot be shown ({error})"),
                None => self.status().to_string(),
            };
            // The disks are no folder, and are told by their name.
            let shown = if self.in_computer() { Place::Computer.label() } else { self.model.folder() };
            let told = format!(
                "{shown}: {holds}, selected {}, search {:?}, by {} {}, top {}, status {:?}",
                self.model.told_selection(),
                self.model.search(),
                column_name(sorting.column, self.in_bin()),
                if sorting.ascending { "up" } else { "down" },
                self.model.top(),
                self.message
            );
            if told != self.told {
                test_line!("explorer", "{told}");
                if let Some(why) = self.model.missing() {
                    test_line!("explorer", "{shown} is not shown whole ({why})");
                }
                self.told = told;
            }
            let names: Vec<&str> = self.model.entries().iter().take(12).map(|entry| entry.name.as_str()).collect();
            let list = names.join(", ");
            if list != self.told_list {
                test_line!("explorer", "shows: {list}");
                self.told_list = list;
                // Of what is in the bin, where it was.
                for thing in self.things.borrow().iter().take(12) {
                    let from = thing.from.as_deref().unwrap_or("nobody knows where");
                    test_line!("explorer", "in the bin: {} from {from}", thing.entry());
                }
            }
            // What the selected entry is taken for.
            let selected = match self.model.selected_entry() {
                // Of a disk, the room on it.
                Some(entry) if self.in_computer() => match self.chosen_disk() {
                    Some(disk) => format!("kind of {}: Disk, {}", entry.name, disks::about(&disk)),
                    None => format!("kind of {}: Disk", entry.name),
                },
                Some(entry) => {
                    let mut kinds = self.kinds.borrow_mut();
                    let icon = picture_of(&mut kinds, self.model.folder(), entry);
                    format!("kind of {}: {}, picture {}", entry.name, kinds.name_of(entry), icon_name(icon))
                }
                None => String::new(),
            };
            if selected != self.told_selected {
                if !selected.is_empty() {
                    test_line!("explorer", "{selected}");
                }
                self.told_selected = selected;
            }
        }
    }

    // --- The disk ----------------------------------------------------------

    /// Does something with the list that reads the disk.
    fn with_disk(&mut self, disk: Asking, read: impl FnOnce(&mut Explorer, &mut Shown)) {
        let (things, disks) = (self.things.clone(), self.disks.found.clone());
        read(&mut self.model, &mut Shown { things, disks, disk, follower: &mut self.follower });
        self.read_at = time::uptime_ms();
        self.read_clock();
        self.stale = true;
        // Another entry may be under what is carried now.
        if let Some(over) = &mut self.over {
            over.under = Target::Nothing;
        }
    }

    fn read_clock(&mut self) {
        self.now = fs::clock();
        self.clock_at = time::uptime_ms();
    }

    /// Reads the folder again, or asks again which disks there are.
    fn sync(&mut self) {
        if self.in_computer() {
            self.ask_for_disks();
        } else if self.leave_if_gone() {
            return;
        }
        self.with_disk(Asking::nobody(), |model, disk| model.refresh(disk));
    }

    /// Whether what is shown may be something else by now: the folder, or the
    /// disks, on which every file that is written leaves less room.
    fn has_news(&mut self) -> bool {
        if self.in_computer() { self.disks.follower.has_news() } else { self.follower.has_news() }
    }

    /// Looks whether something else changed what is shown, or the day, and
    /// shows what is there now.
    fn follow_disk(&mut self) {
        // The kinds of files are in the registry, and somebody may just
        // have called one of them something else.
        if self.kinds_watch.as_mut().is_some_and(|watch| watch.wait(0).unwrap_or(false)) {
            self.forget_kinds();
        }
        self.follow_disks();
        let now = time::uptime_ms();
        let asks = now.saturating_sub(self.read_at.max(self.asked_at)) >= SETTLE_MS;
        if asks {
            self.asked_at = now;
            // What a shortcut leads to may have come or gone.
            if self.kinds.borrow_mut().have_news() {
                self.stale = true;
            }
        }
        let is_busy = self.in_computer() && self.disks_are_busy();
        if (asks && self.has_news()) || (is_busy && now.saturating_sub(self.read_at) >= WATCH_MS) {
            self.sync();
        } else if now.saturating_sub(self.clock_at) >= CLOCK_MS {
            let day = self.now.day;
            self.read_clock();
            self.stale |= self.now.day != day;
        }
    }

    /// What is known of the kinds of files is asked for again.
    fn forget_kinds(&mut self) {
        self.kinds.borrow_mut().forget();
        self.model.kinds_changed();
        self.told_selected.clear();
        self.stale = true;
    }

    /// Does something that can take a while, on a thread of its own: the status
    /// bar says what, and a window in front of this one how far it is, if it
    /// takes longer than a moment. What the user types and clicks in this window
    /// is kept for later as long as nothing has told him that he has to wait.
    /// The work is told to stop with Escape, with "Cancel", and when the window
    /// has to close.
    fn busy<T: Send + 'static>(
        &mut self,
        what: &str,
        task: &Task,
        disk: Asking,
        work: impl FnOnce(&mut dyn Files, &mut dyn FnMut() -> bool) -> T + Send + 'static,
    ) -> Done<T> {
        self.message = String::from(what);
        self.stale = true;
        self.refresh();
        let main = self.window.clone();
        // That the window has to close is for the program to know afterwards.
        let mut closes: Option<WindowEvent> = None;
        let mut kept: Vec<WindowEvent> = Vec::new();
        let mut work = Work::start(task, disk, main.poster(), work);
        let (result, disk) = loop {
            if let Some(done) = work.answer(0) {
                break done;
            }
            work.follow(true);
            let windows: Vec<&Window> = work.window().into_iter().chain([&*main]).collect();
            let Some((id, event)) = next_event(&windows, Some(FOLLOW_MS)) else {
                continue;
            };
            match event {
                event @ WindowEvent::Close => {
                    work.stop();
                    closes = Some(event);
                }
                event if id != main.id() => work.handle(event),
                event @ WindowEvent::CloseRequest => {
                    work.stop();
                    closes.get_or_insert(event);
                }
                WindowEvent::Key(key) if key.pressed && key.key == Key::Escape => work.stop(),
                event @ (WindowEvent::Resized | WindowEvent::Focus(_)) => {
                    let _ = self.handle(event);
                    self.refresh();
                }
                event @ (WindowEvent::Key(_) | WindowEvent::MouseDown { .. } | WindowEvent::MouseUp { .. }) => kept.push(event),
                _ => {}
            }
        };
        if work.window().is_none() {
            kept.into_iter().rev().for_each(|event| main.unread(event));
        }
        if let Some(event) = closes {
            main.unread(event);
        }
        self.message.clear();
        self.stale = true;
        Done { result, disk, was_stopped: work.was_stopped() }
    }

    /// Adds up what there is, which can take a while and changes nothing. `None` if
    /// the user does not want to wait for it.
    fn count<T: Send + 'static>(&mut self, things: &[String], work: impl FnOnce(&mut dyn Files) -> T + Send + 'static) -> Option<T> {
        let task = Task::new(work::Kind::Count, things);
        let counted = self.busy(tr("Counting..."), &task, Asking::nobody(), |files, _| work(files));
        (!counted.was_stopped).then_some(counted.result)
    }

    // --- Questions ---------------------------------------------------------

    /// Shows a dialog over the window. Returns the number of the button the
    /// user chose, and what the text field of the dialog held.
    fn ask(&mut self, mut dialog: Dialog) -> (usize, String) {
        (self.ask_with(&mut dialog), dialog.value())
    }

    /// The same for a dialog that has more to say afterwards than a text.
    fn ask_with(&mut self, dialog: &mut Dialog) -> usize {
        self.arrange();
        let window = self.window.clone();
        let choice = dialog.run(&window, &mut |canvas| self.paint(canvas));
        self.window_is_back();
        choice
    }

    /// The window is the program's own again, after a dialog had it.
    fn window_is_back(&mut self) {
        self.drag = Drag::Nothing;
        self.start.release();
        self.forget_carried();
        self.hover = Target::Nothing;
        self.scrollbar.release();
        self.search.release();
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.stale = true;
    }

    fn tell(&mut self, title: &str, text: &str) {
        self.ask(Dialog::message(title, text).warning());
    }

    /// Tells why something could not be done. Whoever was just asked for an administrator and
    /// has left the question knows why, and the status bar says what came of it.
    fn tell_why(&mut self, disk: &Asking, title: &str, text: &str) {
        if disk.was_left() {
            test_line!("explorer", "no administrator has allowed it");
            self.say(tr("No administrator has allowed it."));
        } else {
            self.tell(title, text);
        }
    }

    /// Tells what of the things that were copied could not be read, if there is any.
    fn tell_of_unread(&mut self, unread: Option<Words>) {
        if let Some(words) = unread {
            self.tell(&words.title, &words.text);
        }
    }

    /// Asks for a name until the user gives one that can be used, or gives
    /// up. `stem` selects the name without its ending, which is what one
    /// mostly wants to type over.
    fn ask_name(&mut self, title: &str, text: &str, offered: &str, action: &'static str, stem: bool) -> Option<String> {
        let mut offered = String::from(offered);
        loop {
            let mut dialog = Dialog::prompt(title, text, &offered, action);
            if stem {
                dialog = dialog.select_first(names::split(&offered).0.chars().count());
            }
            let (choice, typed) = self.ask(dialog);
            if choice != 0 {
                return None;
            }
            let name = String::from(typed.trim());
            match names::check(&name) {
                Ok(()) => return Some(name),
                Err(why) => {
                    self.tell(tr("This name cannot be used"), why);
                    offered = name;
                }
            }
        }
    }

    // --- Going places -------------------------------------------------------

    /// After another folder is shown.
    fn moved(&mut self) {
        self.search.set_text("");
        self.search.set_focused(false);
        self.message.clear();
    }

    /// Shows another folder. Where only an administrator may look, one is asked: the user wants
    /// to go there. For what the window reads by itself nobody is asked, nor for going back.
    fn go_to(&mut self, folder: &str) {
        if folder == COMPUTER || volumes::is_their_folder(folder) {
            self.show_disks(None);
            return;
        }
        self.with_disk(Self::looking_into(folder), |model, disk| model.go_to(folder, disk));
        self.moved();
        self.leave_if_gone();
    }

    fn looking_into(folder: &str) -> Asking {
        Asking::to(said!("Open {folder}", folder = Plain(folder)), [folder])
    }

    fn go_back(&mut self) {
        if !self.model.can_go_back() {
            return;
        }
        // Coming back out of a disk, that disk is the selected one.
        let from = String::from(self.model.folder());
        self.with_disk(Asking::nobody(), |model, disk| {
            model.go_back(disk);
        });
        if self.in_computer() {
            self.sync();
            if path::is_a_volume(&from) {
                self.select_disk(path::volume_of(&from).unwrap_or(""));
            }
        }
        self.moved();
        self.leave_if_gone();
    }

    /// Shows what is above what is shown: the folder a folder lies in, and
    /// above the folder at the top of a disk the disks, with that disk
    /// selected.
    fn go_up(&mut self) {
        if self.in_computer() {
            return;
        }
        let from = String::from(self.model.folder());
        if path::is_a_volume(&from) {
            self.show_disks(Some(path::volume_of(&from).unwrap_or("")));
        } else {
            self.with_disk(Self::looking_into(path::parent(&from)), |model, disk| {
                model.go_up(disk);
            });
            self.moved();
            self.leave_if_gone();
        }
    }

    /// The text of the search box changed.
    fn searched(&mut self) {
        self.model.set_search(&self.search.text());
        self.message.clear();
        self.stale = true;
    }

    fn clear_search(&mut self) {
        self.search.set_text("");
        self.searched();
    }

    /// Shows a folder in a window of its own.
    fn open_window(&mut self, folder: &str) {
        // Another one of this program, which is let go of at once.
        if let Err(error) = process::spawn_detached(env::path(), &[folder]) {
            let error = process::describe(error);
            self.tell(tr("Another window could not be opened"), &tf!("The folder was not opened: {why}.", why = error));
        }
    }

    // --- Doing things with files ---------------------------------------------

    /// The one selected entry and its full path; `None` if nothing is
    /// selected, or more than one entry.
    fn chosen(&self) -> Option<(Metadata, String)> {
        Some((self.model.selected_entry()?.clone(), self.model.selected_path()?))
    }

    /// Everything that is selected, in the order of the list.
    fn chosen_all(&self) -> Vec<Metadata> {
        self.model.chosen_entries().into_iter().cloned().collect()
    }

    /// Says in the status bar what was done, or what stands in the way of doing
    /// something.
    fn say(&mut self, words: &str) {
        self.message = String::from(words);
        self.stale = true;
    }

    /// Like [`Self::chosen_all`], and says so if nothing is selected:
    /// then there is nothing in what it returns.
    fn chosen_all_or_say(&mut self) -> Vec<Metadata> {
        let chosen = self.chosen_all();
        if chosen.is_empty() {
            self.say(tr(several::NOTHING_CHOSEN));
        }
        chosen
    }

    /// The things in the Recycle Bin that are selected, in the order of
    /// the list.
    fn chosen_things(&self) -> Vec<Thing> {
        let things = self.things.borrow();
        self.model.chosen_entries().into_iter().filter_map(|entry| thing_of(&things, entry).cloned()).collect()
    }

    /// Like [`Self::chosen_things`], and says so if nothing is selected.
    fn chosen_things_or_say(&mut self) -> Vec<Thing> {
        let chosen = self.chosen_things();
        if chosen.is_empty() {
            self.say(tr(several::NOTHING_CHOSEN));
        }
        chosen
    }

    /// In the Recycle Bin, says that what was asked for is done with a
    /// thing once it is back where it was. Returns whether the bin is what
    /// the window shows.
    fn only_out_of_bin(&mut self) -> bool {
        if !self.in_bin() {
            return false;
        }
        let nothing = self.model.chosen().is_empty();
        self.say(tr(if nothing { several::NOTHING_CHOSEN } else { several::RESTORE_IT_FIRST }));
        true
    }

    /// In the Recycle Bin, says that nothing is made there or put there.
    /// Returns whether the bin is what the window shows.
    fn nothing_into_bin(&mut self) -> bool {
        if !self.in_bin() {
            return false;
        }
        self.say(tr(several::BIN_TAKES_DELETED));
        true
    }

    /// Among the disks of the computer, says that files and folders are
    /// worked with on a disk that is open. Returns whether the disks are
    /// what the window shows.
    fn only_on_a_disk(&mut self) -> bool {
        if !self.in_computer() {
            return false;
        }
        self.say(tr(OPEN_THE_DISK));
        true
    }

    /// Like [`Self::chosen`], and says so if nothing is selected, or more
    /// than one entry.
    fn chosen_one_or_say(&mut self) -> Option<(Metadata, String)> {
        let chosen = self.chosen();
        if chosen.is_none() {
            let several = self.model.chosen().len() > 1;
            self.say(tr(if several { several::ONE_NAME_AT_A_TIME } else { several::NOTHING_CHOSEN }));
        }
        chosen
    }

    /// Opens what is selected. One entry: see [`Self::open_entry`].
    /// Several: each of them, the folders among them in windows of their
    /// own, because this window can show only one.
    fn open_selected(&mut self, choosing: bool) {
        // A disk is opened as the folder at its top.
        if self.in_computer() {
            self.open_disk();
            return;
        }
        // A thing in the bin is brought back before it is opened.
        if self.in_bin() {
            if !self.model.chosen().is_empty() {
                self.say(tr(several::RESTORE_IT_FIRST));
            }
            return;
        }
        let folder = String::from(self.model.folder());
        let entries = self.chosen_all();
        match entries.as_slice() {
            [] => {}
            [one] => self.open_entry(&folder, one, choosing, false),
            many if many.len() > act::MAX_OPENED => {
                let words = several::too_many_to_open(many.len(), act::MAX_OPENED);
                self.tell(&words.title, &words.text);
            }
            many => {
                for entry in many {
                    self.open_entry(&folder, entry, false, true);
                }
            }
        }
    }

    /// Opens an entry of `folder`: goes into a folder (or, with `apart`,
    /// shows it in a window of its own), starts a program, and hands any
    /// other file to the program that opens files of its kind. A shortcut
    /// is opened as what it leads to. With `choosing`, the user is asked
    /// which program is to open the file.
    fn open_entry(&mut self, folder: &str, entry: &Metadata, choosing: bool, apart: bool) {
        let target = path::join(folder, &entry.name);
        let opening = files::opening_of(&mut self.kinds.borrow_mut(), &target, entry);
        match opening {
            Ok(Opening::Folder(folder)) if apart => self.open_window(&folder),
            Ok(Opening::Folder(folder)) => self.go_to(&folder),
            Ok(Opening::Program(program)) => self.start(&entry.name, &program, None),
            Ok(Opening::File { path: file, shown, program }) => {
                // The program the system has for files of this kind, unless
                // the user is to say which.
                let program = match program {
                    Some(program) if !choosing => program,
                    _ => {
                        // A shortcut leads to a file with a name of its own.
                        let name = String::from(path::file_name(&file).unwrap_or(&entry.name));
                        match files::ask_program(self, &name, &shown.kind) {
                            Some(program) => program,
                            None => return,
                        }
                    }
                };
                self.start(&entry.name, &program, Some(&file));
            }
            Err(refusal) => {
                test_line!("explorer", "{}", refusal.told);
                match act::nowhere_question(&refusal, &target) {
                    // A shortcut that leads nowhere can go to the bin.
                    Some(question) => {
                        let asked = Dialog::confirm(&question.title, &question.text, &several::NOWHERE_ANSWERS.map(tr)).warning();
                        if self.ask(asked).0 == 0 {
                            self.bin_now(&[target]);
                        }
                    }
                    None => self.tell(&refusal.title, &refusal.text),
                }
                if refusal.stale {
                    self.sync();
                }
            }
        }
    }

    /// Starts a program: for itself, or with a `file` to open, which `name`
    /// is the name of then.
    fn start(&mut self, name: &str, program: &str, file: Option<&str>) {
        match files::launch(program, file) {
            Ok(title) => {
                let title = tr_name(&title);
                self.message = match file {
                    Some(file) => {
                        test_line!("explorer", "opened {file} with {program}");
                        tf!("Opened {name} in {program}.", name = name, program = title)
                    }
                    None => {
                        test_line!("explorer", "started {program}");
                        tf!("Started {name}.", name = title)
                    }
                };
                self.stale = true;
            }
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

    /// Makes a folder or an empty text file in the folder that is shown,
    /// with a name the user is asked for.
    fn create(&mut self, folder: bool) {
        if self.only_on_a_disk() || self.nothing_into_bin() {
            return;
        }
        let here = String::from(self.model.folder());
        let (title, question, wanted) = if folder {
            (tr("New folder"), tr("Name of the new folder:"), tr("New folder"))
        } else {
            (tr("New text file"), tr("Name of the new text file:"), tr("New text file.txt"))
        };
        // A disk that does not say what is there refuses the thing itself as well, and that
        // is told then.
        let free = ops::free_path(&mut Disk, &path::join(&here, wanted)).unwrap_or_default();
        let mut offered = String::from(path::file_name(&free).unwrap_or(wanted));
        loop {
            let Some(typed) = self.ask_name(title, question, &offered, tr("Create"), !folder) else {
                return;
            };
            let name = if folder { typed } else { names::with_text_ending(&typed) };
            let target = path::join(&here, &name);
            if ops::is_there(&mut Disk, &target) == Ok(true) {
                let words = several::name_taken(&name, IN_THIS_FOLDER);
                self.tell(&words.title, &words.text);
                offered = name;
                continue;
            }
            // Without the dialog, should there be a question now.
            self.refresh();
            let reason = said!("Make {name} in {folder}", name = Plain(&name), folder = Plain(&here));
            let mut disk = Asking::to(reason, [&target]);
            let made = if folder { disk.create_dir(&target) } else { disk.write(&target, &[], WriteMode::Replace) };
            match made {
                Ok(()) => {
                    test_line!("explorer", "made {target}");
                    // The new thing is shown whatever was searched for.
                    self.search.set_text("");
                    self.model.set_search("");
                    self.sync();
                    self.model.select_name(&name);
                    self.message = tf!("Made {name}.", name = name);
                }
                Err(error) => {
                    self.sync();
                    let why = widgets::explain(error);
                    let text = tf!("{name} could not be made. {why}", name = name, why = why);
                    self.tell_why(&disk, tr("That did not work"), &text);
                }
            }
            return;
        }
    }

    fn rename(&mut self) {
        if self.only_on_a_disk() || self.only_out_of_bin() {
            return;
        }
        let Some((entry, source)) = self.chosen_one_or_say() else {
            return;
        };
        let here = String::from(self.model.folder());
        let question = tf!("New name for {name}:", name = entry.name);
        let mut offered = entry.name.clone();
        loop {
            let Some(name) = self.ask_name(tr("Rename"), &question, &offered, tr("Rename"), !entry.is_dir) else {
                return;
            };
            if name == entry.name {
                return;
            }
            let target = path::join(&here, &name);
            // The same name in other letters is no other thing.
            if !name.eq_ignore_ascii_case(&entry.name) && ops::is_there(&mut Disk, &target) == Ok(true) {
                let words = several::name_taken(&name, IN_THIS_FOLDER);
                self.tell(&words.title, &words.text);
                offered = name;
                continue;
            }
            self.refresh();
            let mut disk = Asking::to(said!("Rename {name}", name = Plain(&entry.name)), [&source]);
            let renamed = disk.rename(&source, &target);
            self.sync();
            match renamed {
                Ok(()) => {
                    test_line!("explorer", "renamed {source} to {target}");
                    self.model.select_name(&name);
                    self.message = tf!("{name} is called {now} now.", name = entry.name, now = name);
                }
                Err(error) => self.tell_why(
                    &disk,
                    tr("The name was not changed"),
                    &tf!("{name} could not be renamed. {why}", name = entry.name, why = widgets::explain(error)),
                ),
            }
            return;
        }
    }

    /// Deletes what is selected: it goes to the Recycle Bin, and the
    /// status bar says so. With `for_good` (Shift and Delete), and where
    /// the bin takes nothing from, it is deleted for good instead, after
    /// one question for all of it. In the bin itself, deleting is always
    /// for good.
    fn delete(&mut self, for_good: bool) {
        if self.only_on_a_disk() {
            return;
        }
        if self.in_bin() {
            self.remove_things();
            return;
        }
        let entries = self.chosen_all_or_say();
        if entries.is_empty() {
            return;
        }
        let here = String::from(self.model.folder());
        let targets = act::paths_of(&here, &entries);
        if !for_good && act::go_to_bin(&targets) {
            self.bin_now(&targets);
            return;
        }
        let question = act::delete_question(&mut Disk, &here, &entries);
        self.delete_after(&question, &targets);
    }

    /// Asks a question to which "Delete" deletes the things at these paths
    /// for good, and does that on a yes.
    fn delete_after(&mut self, question: &several::Words, targets: &[String]) {
        let asked = Dialog::confirm(&question.title, &question.text, &[tr("Delete"), tr("Cancel")]).warning();
        if self.ask(asked).0 != 0 {
            return;
        }
        let called = several::called(&act::names_in(targets));
        let what = tf!("Deleting {what}...", what = lang::shown(&called));
        let disk = Asking::to(said!("Delete {what}", what = called), targets);
        let (task, all) = (Task::new(work::Kind::Delete, targets), targets.to_vec());
        let Done { result: deleted, disk, .. } =
            self.busy(&what, &task, disk, move |files, go_on| act::delete(files, &all, go_on));
        self.sync();
        for target in &deleted.gone {
            test_line!("explorer", "deleted {target}");
        }
        if let Some(said) = deleted.said() {
            self.message = lang::shown(&said).to_string();
        }
        if let Some(words) = deleted.stopped(targets.len()) {
            self.message = words.text;
        }
        if let Some(words) = deleted.failure() {
            self.tell_why(&disk, &words.title, &words.text);
        }
    }

    /// Puts the things at these paths into the Recycle Bin. On a volume
    /// without room for what the bin writes down, it asks whether they are
    /// to be deleted for good.
    fn bin_now(&mut self, targets: &[String]) {
        let disk = Asking::to(said!("Delete {what}", what = several::called(&act::names_in(targets))), targets);
        let (task, all) = (Task::new(work::Kind::Bin, targets), targets.to_vec());
        let Done { result: binned, disk, .. } =
            self.busy(&work::heading(&task), &task, disk, move |files, go_on| act::bin_while(files, &all, go_on));
        self.sync();
        for target in &binned.gone {
            test_line!("explorer", "binned {target}");
        }
        if let Some(said) = binned.said() {
            self.message = lang::shown(&said).to_string();
        }
        if let Some(words) = binned.stopped(targets.len()) {
            self.message = words.text;
        }
        if let Some(question) = binned.full_question() {
            self.delete_after(&question, &binned.full);
        } else if let Some(words) = binned.failure() {
            self.tell_why(&disk, &words.title, &words.text);
        }
    }

    /// Deletes the things in the Recycle Bin that are selected for good,
    /// after one question for all of them.
    fn remove_things(&mut self) {
        let things = self.chosen_things_or_say();
        if things.is_empty() {
            return;
        }
        let question = act::remove_question(&mut Disk, &things);
        let asked = Dialog::confirm(&question.title, &question.text, &[tr("Delete"), tr("Cancel")]).warning();
        if self.ask(asked).0 != 0 {
            return;
        }
        let names: Vec<&str> = things.iter().map(|thing| thing.name.as_str()).collect();
        let what = tf!("Deleting {what}...", what = lang::shown(&several::called(&names)));
        let paths: Vec<String> = things.iter().map(Thing::path).collect();
        let (task, count) = (Task::new(work::Kind::Delete, &paths), things.len());
        let Done { result: deleted, .. } =
            self.busy(&what, &task, Asking::nobody(), move |files, go_on| act::remove(files, &things, go_on));
        self.sync();
        for target in &deleted.gone {
            test_line!("explorer", "deleted {target}");
        }
        if let Some(said) = deleted.said() {
            self.message = lang::shown(&said).to_string();
        }
        if let Some(words) = deleted.stopped(count) {
            self.message = words.text;
        }
        if let Some(words) = deleted.failure() {
            self.tell(&words.title, &words.text);
        }
    }

    /// Brings the things in the Recycle Bin that are selected back to where
    /// they were, one after the other. Where the name of one is taken, the
    /// user says whether both are kept; a no leaves that one in the bin.
    fn restore(&mut self) {
        let things = self.chosen_things_or_say();
        let mut back: Vec<String> = Vec::new();
        for thing in &things {
            // Where it lay may be a place that is not the user's.
            let mut disk = Asking::to(said!("Restore {name}", name = Plain(&thing.name)), &thing.from);
            let mut result = act::restore(&mut disk, thing, false);
            if let Back::Taken(question) = &result {
                // The list as it is now stands behind the question.
                self.sync();
                let asked = Dialog::confirm(&question.title, &question.text, &[tr("Keep both"), tr("Cancel")]);
                if self.ask(asked).0 != 0 {
                    test_line!("explorer", "left {} in the Recycle Bin", thing.entry());
                    continue;
                }
                result = act::restore(&mut disk, thing, true);
            }
            match result {
                Back::Done(now) => {
                    test_line!("explorer", "restored {} to {now}", thing.entry());
                    back.push(String::from(path::file_name(&now).unwrap_or(&thing.name)));
                }
                Back::Taken(words) | Back::Failed(words) => {
                    self.sync();
                    self.tell_why(&disk, &words.title, &words.text);
                    break;
                }
            }
        }
        self.sync();
        if !back.is_empty() {
            let names: Vec<&str> = back.iter().map(String::as_str).collect();
            self.message = lang::shown(&several::restored(&names)).to_string();
        }
    }

    /// Empties the Recycle Bin, after a question that says how much goes.
    fn empty_bin(&mut self) {
        let Some(question) = act::empty_question(&mut Disk) else {
            self.say(tr(several::BIN_IS_EMPTY));
            return;
        };
        let asked = Dialog::confirm(&question.title, &question.text, &[tr("Empty"), tr("Cancel")]).warning();
        if self.ask(asked).0 != 0 {
            return;
        }
        let task = Task::new(work::Kind::EmptyBin, &[bin::FOLDER.into()]);
        let Done { result: emptied, .. } = self.busy(&work::heading(&task), &task, Asking::nobody(), |files, go_on| bin::empty(files, go_on));
        self.sync();
        test_line!("explorer", "emptied the Recycle Bin: {} gone", emptied.gone);
        if emptied.gone > 0 {
            self.message = lang::shown(&several::emptied(emptied.gone)).to_string();
        }
        match &emptied.halt {
            Some((name, Halt::Error(error))) => {
                let words = several::not_deleted(name, widgets::explain(*error));
                self.tell(&words.title, &words.text);
            }
            Some((_, Halt::Stopped)) => self.message = stopped::emptying(emptied.gone).text,
            None => {}
        }
    }

    /// Remembers what is selected for pasting: as copies, or to be moved.
    fn copy(&mut self, cut: bool) {
        if self.only_on_a_disk() || self.only_out_of_bin() {
            return;
        }
        let entries = self.chosen_all_or_say();
        if entries.is_empty() {
            return;
        }
        let said = act::copy(self.model.folder(), &entries, cut);
        self.say(&lang::shown(&said).to_string());
    }

    /// Puts a shortcut to what is selected on the desktop.
    fn shortcut_on_desktop(&mut self) {
        if self.only_on_a_disk() || self.only_out_of_bin() {
            return;
        }
        let Some((_, target)) = self.chosen_one_or_say() else {
            return;
        };
        match act::shortcut_on_desktop(&mut Disk, &target) {
            Ok(made) => {
                test_line!("explorer", "shortcut to {target} on the desktop: {}", made.file);
                self.say(&made.said);
            }
            Err(words) => self.tell(&words.title, &words.text),
        }
    }

    /// Has the archive that is selected unpacked: here, or into a folder that
    /// is called like it. The program Archive does it meanwhile, and what comes
    /// of it shows in the list by itself: nobody says here when it is done.
    fn extract(&mut self, into_folder: bool) {
        let Some((entry, target)) = self.chosen_one_or_say() else {
            return;
        };
        match archive::extract(&target, into_folder) {
            Ok(()) => self.say(&tf!("Archive was started to extract {name}.", name = entry.name)),
            Err(why) => self.no_archive(&why),
        }
    }

    /// Has what is selected packed into a ZIP archive beside it, in the same
    /// way.
    fn compress(&mut self) {
        let entries: Vec<(String, bool)> =
            self.chosen_all_or_say().into_iter().map(|entry| (entry.name, entry.is_dir)).collect();
        if entries.is_empty() {
            return;
        }
        let folder = String::from(self.model.folder());
        match archive::compress(&mut Disk, &folder, &entries) {
            Ok(name) => self.say(&tf!("Archive was started to make {name}.", name = name)),
            Err(why) => self.no_archive(&why),
        }
    }

    fn no_archive(&mut self, why: &str) {
        let title = tf!("{name} could not be started", name = tr_name("Archive"));
        self.tell(&title, &tf!("{name} was not started: {why}.", name = tr_name("Archive"), why = why));
    }

    /// Pastes what was copied or cut into the folder that is shown. `moves` says
    /// that Shift is held: what was copied on another disk is moved then.
    fn paste(&mut self, moves: bool) {
        if self.only_on_a_disk() || self.nothing_into_bin() {
            return;
        }
        if !act::can_paste() {
            self.say(tr(several::NOTHING_TO_PASTE));
            return;
        }
        let here = String::from(self.model.folder());
        let (paths, cut) = clipboard::files().unwrap_or_default();
        let moving = act::pastes_by_moving(&paths, cut, &here, moves);
        let (task, disk) = (Task::bringing(&paths, moving, &here), bringing(&paths, moving, &here));
        let into = here.clone();
        let Done { result, disk, .. } = self.busy(act::pasting(moving), &task, disk, move |files, go_on| {
            act::paste(files, paths, cut, &into, IN_THIS_FOLDER, moves, go_on)
        });
        self.search.set_text("");
        self.model.set_search("");
        self.sync();
        match result {
            Pasted::Nothing => self.say(tr(several::NOTHING_TO_PASTE)),
            Pasted::Done { names, cut, unread } => {
                test_line!("explorer", "pasted {} into {here}", names.join(", "));
                // What came is what is selected now.
                self.model.select_names(&names);
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                self.message = lang::shown(&several::pasted(&names, cut)).to_string();
                self.tell_of_unread(unread);
            }
            Pasted::Stopped { words, .. } => self.message = words.text,
            Pasted::Failed(words) => self.tell_why(&disk, &words.title, &words.text),
        }
    }

    // --- Things that are dragged ---------------------------------------------

    /// The part of the window that would take what is carried, if it would
    /// take it.
    fn takes(&self) -> Option<Target> {
        self.over.as_ref().filter(|over| over.effect != Effect::Nothing).map(|over| over.target)
    }

    /// The pointer has gone far enough from where it took an entry: from
    /// here on the system carries what is selected, to wherever the user
    /// lets go of it.
    fn begin_drag(&mut self) {
        self.drag = Drag::Nothing;
        let entries = self.chosen_all();
        if entries.is_empty() {
            return;
        }
        let folder = String::from(self.model.folder());
        let paths = act::paths_of(&folder, &entries);
        let labels: Vec<&str> = entries.iter().map(|entry| label_of(&entry.name)).collect();
        let label = several::called(&labels);
        let icon = match entries.as_slice() {
            [one] => picture_of(&mut self.kinds.borrow_mut(), &folder, one),
            _ => Icon::File,
        };
        // The system says no if the button is up again already: then
        // nothing was dragged.
        if drag::begin(&Carried::Files(paths), icon, &lang::shown(&label).to_string()) {
            test_line!("explorer", "dragging {label}");
            self.drag = Drag::Carried;
            self.hover = Target::Nothing;
            self.stale = true;
        }
    }

    /// The part of the window that stands for the folder which takes what
    /// is let go over `under`, and that folder: a place at the left, an
    /// entry that is a folder or a shortcut to one, and for the rest of
    /// the list the folder that is shown. In the Recycle Bin the whole
    /// list is the bin.
    fn drop_place(&self, under: Target) -> (Target, Option<String>) {
        let shown = || String::from(if self.in_bin() { Place::Bin.path() } else { self.model.folder() });
        match under {
            Target::Place(index) => (under, Some(String::from(Place::ALL[index].path()))),
            // Among the disks, one that is open takes what is carried into the
            // folder at its top, and the room around the disks nothing.
            Target::Row(index) | Target::Eject(index) if self.in_computer() => {
                let folder = self.disk_at(index).filter(|disk| disk.remark().is_none()).and_then(|disk| disk.path);
                (if folder.is_some() { Target::Row(index) } else { Target::Nothing }, folder)
            }
            Target::List if self.in_computer() => (Target::Nothing, None),
            Target::Row(index) if !self.in_bin() => {
                let here = self.model.folder();
                let inside = self
                    .model
                    .entries()
                    .get(index)
                    .and_then(|entry| files::folder_of(&mut self.kinds.borrow_mut(), &path::join(here, &entry.name), entry));
                match inside {
                    Some(inside) => (under, Some(inside)),
                    None => (Target::List, Some(shown())),
                }
            }
            Target::Row(_) | Target::List | Target::Header(_) => (Target::List, Some(shown())),
            _ => (Target::Nothing, None),
        }
    }

    /// Works out what letting go at this point would do with what is
    /// carried, shows where it would go, and tells the system.
    fn aim(&mut self, x: i32, y: i32, wish: Wish) {
        if self.carried.is_none() {
            self.carried = Some(match drag::carried() {
                Some(Carried::Files(paths)) => paths,
                _ => Vec::new(),
            });
        }
        let under = self.target_at(x, y);
        // An entry is asked what it is once, not at every move over it.
        let (target, folder) = match &self.over {
            Some(over) if over.under == under => (over.target, over.folder.clone()),
            _ => self.drop_place(under),
        };
        let effect = match (&self.carried, &folder) {
            (Some(paths), Some(folder)) => act::effect_of(act::would_drop(paths, folder, wish)),
            _ => Effect::Nothing,
        };
        // The system first, then whoever reads along: a button that is let go
        // after the line below finds the answer.
        self.window.answer_drop(effect);
        let changed = self.over.as_ref().is_none_or(|over| over.effect != effect || over.folder != folder);
        if changed {
            match (&folder, effect) {
                (Some(folder), Effect::Nothing) => test_line!("explorer", "letting go here: nothing, over {folder}"),
                (Some(folder), effect) => test_line!("explorer", "letting go here: {} into {folder}", effect.name()),
                (None, _) => test_line!("explorer", "letting go here: nothing"),
            }
        }
        // The same folder can be shown in two places: as a row of the list
        // and at the left.
        if changed || self.over.as_ref().is_some_and(|over| over.target != target) {
            self.stale = true;
        }
        self.over = Some(Over {
            x,
            y,
            wish,
            under,
            target,
            folder,
            effect,
        });
    }

    /// Something is carried over the window, and the pointer is here.
    fn carried_over(&mut self, x: i32, y: i32, wish: Wish) {
        if self.hover != Target::Nothing {
            self.hover = Target::Nothing;
            self.stale = true;
        }
        self.aim(x, y, wish);
        let list = self.layout().list;
        self.edge = if !list.contains(x, y) {
            0
        } else if y < list.y + EDGE {
            -1
        } else if y >= list.bottom() - EDGE {
            1
        } else {
            0
        };
        self.edge_scroll();
    }

    /// While something is carried at the upper or the lower edge of the
    /// list, the list moves under it, so that a folder further up or down
    /// can be reached.
    fn edge_scroll(&mut self) {
        if self.edge == 0 {
            return;
        }
        let now = time::uptime_ms();
        if now.saturating_sub(self.edged_at) < EDGE_MS {
            return;
        }
        self.edged_at = now;
        if !self.scroll(self.edge) {
            return;
        }
        self.stale = true;
        // Another entry is under the pointer now.
        if let Some((x, y, wish)) = self.over.as_ref().map(|over| (over.x, over.y, over.wish)) {
            self.aim(x, y, wish);
        }
    }

    /// Nothing is carried over the window any more.
    fn forget_carried(&mut self) {
        if self.over.take().is_some() {
            self.stale = true;
        }
        self.carried = None;
        self.edge = 0;
    }

    /// What was carried was let go over the window, at this point: it is
    /// moved or copied into the folder that part of the window stands for,
    /// and into the Recycle Bin as Delete would put it there. What comes
    /// of it is said as for a paste.
    fn dropped(&mut self, x: i32, y: i32, wish: Wish, own: bool) {
        self.forget_carried();
        if own {
            // The drag that began here is over with this.
            self.drag = Drag::Nothing;
        }
        let paths = match drag::carried() {
            Some(Carried::Files(paths)) => paths,
            _ => Vec::new(),
        };
        // Decided again, from where the button was let go.
        let (_, folder) = self.drop_place(self.target_at(x, y));
        let Some(folder) = folder else {
            test_line!("explorer", "let go where nothing takes it");
            return;
        };
        let dropping = act::would_drop(&paths, &folder, wish);
        if dropping == Dropping::Nothing {
            test_line!("explorer", "let go over {folder}: nothing to do");
            return;
        }
        if Place::of(&folder) == Some(Place::Bin) {
            match act::delete_question_at_bin(&mut Disk, &paths) {
                Some(question) => self.delete_after(&question, &paths),
                None => self.bin_now(&paths),
            }
            return;
        }
        let copy = dropping == Dropping::Copy;
        let shown = folder.eq_ignore_ascii_case(self.model.folder());
        let place = if shown { IN_THIS_FOLDER } else { IN_THAT_FOLDER };
        let what = act::pasting(!copy);
        let (task, disk) = (Task::bringing(&paths, !copy, &folder), bringing(&paths, !copy, &folder));
        let into = folder.clone();
        let Done { result, disk, .. } = self.busy(what, &task, disk, move |files, go_on| {
            act::drop_into(files, &paths, dropping, &into, place, go_on)
        });
        if shown {
            // What came is to be seen, whatever was searched for.
            self.search.set_text("");
            self.model.set_search("");
        }
        self.sync();
        match result {
            Pasted::Done { names, cut, unread } => {
                let done = if cut { "moved" } else { "copied" };
                test_line!("explorer", "{done} {} into {folder}", names.join(", "));
                if shown {
                    // What came is what is selected now.
                    self.model.select_names(&names);
                }
                let said: Vec<&str> = names.iter().map(String::as_str).collect();
                let into = self.name_of(&folder);
                self.message = lang::shown(&several::dropped(&said, cut, (!shown).then_some(into.as_str()))).to_string();
                self.tell_of_unread(unread);
            }
            Pasted::Nothing => {}
            Pasted::Stopped { words, .. } => self.message = words.text,
            Pasted::Failed(words) => self.tell_why(&disk, &words.title, &words.text),
        }
    }

    /// The system says how the drag that began here ended.
    fn drag_ended(&mut self, taken: bool) {
        self.forget_carried();
        if self.drag == Drag::Carried {
            self.drag = Drag::Nothing;
            let how = if taken { "it was taken" } else { "nothing took it" };
            test_line!("explorer", "the drag is over, {how}: selected {}", self.model.told_selection());
            self.stale = true;
        }
    }

    /// Shows what there is to know about what is selected: one entry,
    /// several together, or the folder that is shown if nothing is
    /// selected.
    fn properties(&mut self) {
        let kinds = self.kinds.clone();
        // Among the disks, the one that is selected.
        if self.in_computer() {
            match self.disk_facts() {
                Some(facts) => _ = self.ask(Dialog::facts(tr("Properties"), &facts)),
                None => self.say(tr(SELECT_A_DISK)),
            }
            return;
        }
        if self.in_bin() {
            // The things in the bin that are selected, or the bin.
            let things = self.chosen_things();
            let paths: Vec<String> = things.iter().map(Thing::path).collect();
            let facts: Option<Vec<(&str, String)>> = match things.as_slice() {
                [] => self.count(&paths, act::properties_of_bin),
                [one] if !one.is_dir => Some(act::properties_of_thing(&mut kinds.borrow_mut(), &mut Disk, one)),
                [one] => {
                    let one = one.clone();
                    self.count(&paths, move |files| act::properties_of_thing(&mut Kinds::default(), files, &one))
                }
                _ => self.count(&paths, move |files| act::properties_of_things(files, &things)),
            };
            if let Some(facts) = facts {
                self.ask(Dialog::facts(tr("Properties"), &facts));
            }
            return;
        }
        let entries = self.chosen_all();
        let here = String::from(self.model.folder());
        // What the rights are of that Properties lead on to.
        let thing = match entries.as_slice() {
            [] => Some((here.clone(), true)),
            [one] => Some((path::join(&here, &one.name), one.is_dir)),
            _ => None,
        };
        let facts: Option<Vec<(&str, String)>> = if !entries.is_empty() {
            if act::properties_take_time(&entries) {
                let paths = act::paths_of(&here, &entries);
                let here = here.clone();
                self.count(&paths, move |files| act::properties(&mut Kinds::default(), files, &here, &entries))
            } else {
                Some(act::properties(&mut kinds.borrow_mut(), &mut Disk, &here, &entries))
            }
        } else if path::is_a_volume(&here)
            && let Some(facts) = self.disk_facts()
        {
            // The disk as a whole.
            Some(facts)
        } else {
            // The folder that is shown.
            match fs::metadata(&here) {
                Ok(found) => {
                    let here = here.clone();
                    self.count(core::slice::from_ref(&here.clone()), move |files| {
                        act::properties_of_one(&mut Kinds::default(), files, &here, &found)
                    })
                }
                Err(error) => {
                    self.sync();
                    self.tell(tr("Nothing to show"), widgets::explain(error));
                    return;
                }
            }
        };
        if let Some(facts) = facts {
            self.show_facts(&facts, thing);
        }
    }

    // --- Menus -------------------------------------------------------------

    fn popup(&mut self, x: i32, y: i32, items: Vec<MenuItem>) {
        self.menu_for_search = false;
        self.window.popup_menu(x, y, items);
        self.stale = true;
    }

    /// The menu for what is selected in the Recycle Bin, one thing or
    /// several.
    fn thing_menu(&self) -> Vec<MenuItem> {
        alloc::vec![
            MenuItem::new(RESTORE, tr("Restore")),
            MenuItem::new(DELETE, tr("Delete for good...")).shortcut("Del"),
            MenuItem::separator(),
            MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
        ]
    }

    /// What the item that deletes these things is called: with dots where
    /// a question comes first, which is where the Recycle Bin takes
    /// nothing from.
    fn delete_label(targets: &[String]) -> &'static str {
        if act::go_to_bin(targets) { tr("Delete") } else { tr("Delete...") }
    }

    /// The menu for an entry of the list.
    fn entry_menu(&self, entry: &Metadata) -> Vec<MenuItem> {
        if self.in_computer() {
            return self.disk_menu();
        }
        if self.in_bin() {
            return self.thing_menu();
        }
        let delete = Self::delete_label(&[path::join(self.model.folder(), &entry.name)]);
        let mut items = alloc::vec![MenuItem::new(OPEN, tr("Open")).shortcut("Enter")];
        if entry.is_dir {
            items.push(MenuItem::new(OPEN_WINDOW, tr("Open in a new window")));
        } else if self.kinds.borrow_mut().of(&entry.name).kind.content != Content::Program {
            // A program is started; no other program opens it.
            items.push(MenuItem::new(OPEN_WITH, tr("Open with...")));
        }
        let is_archive = !entry.is_dir && archive::is_one(&entry.name);
        if is_archive {
            let folder = archive::folder_of(&entry.name);
            items.push(MenuItem::separator());
            items.push(MenuItem::new(EXTRACT_HERE, tr("Extract here")));
            items.push(MenuItem::new(EXTRACT_TO, &tf!("Extract to \"{folder}\"", folder = folder)));
        }
        items.extend([
            MenuItem::separator(),
            MenuItem::new(CUT, tr("Cut")).shortcut("Ctrl+X"),
            MenuItem::new(COPY, tr("Copy")).shortcut("Ctrl+C"),
            MenuItem::separator(),
            MenuItem::new(SHORTCUT, tr("Shortcut on the desktop")),
        ]);
        // Packed once more it would only be larger.
        if !is_archive {
            items.push(MenuItem::new(COMPRESS, tr("Compress to ZIP")));
        }
        items.extend([
            MenuItem::new(RENAME, tr("Rename...")).shortcut("F2"),
            MenuItem::new(DELETE, delete).shortcut("Del"),
            MenuItem::separator(),
            MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
        ]);
        items
    }

    /// The menu for several entries that are selected together: what can
    /// be done with all of them at once.
    fn several_menu(&self) -> Vec<MenuItem> {
        if self.in_bin() {
            return self.thing_menu();
        }
        alloc::vec![
            MenuItem::new(OPEN, tr("Open")).shortcut("Enter"),
            MenuItem::separator(),
            MenuItem::new(CUT, tr("Cut")).shortcut("Ctrl+X"),
            MenuItem::new(COPY, tr("Copy")).shortcut("Ctrl+C"),
            MenuItem::separator(),
            MenuItem::new(COMPRESS, tr("Compress to ZIP")),
            MenuItem::new(DELETE, Self::delete_label(&self.model.chosen_paths())).shortcut("Del"),
            MenuItem::separator(),
            MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
        ]
    }

    /// The menu for what is selected, where the keyboard asks for it:
    /// beside the entry the mark is on, or in the corner of the list.
    fn open_menu_by_key(&mut self) {
        let layout = self.layout();
        let row = self.model.mark().and_then(|mark| mark.checked_sub(self.model.top())).filter(|&row| row < layout.rows);
        let (x, y) = match row {
            Some(row) if self.in_computer() => self.disk_menu_place(&layout, row),
            Some(row) => {
                let area = self.row_rect(&layout, row);
                (area.x + 14 + SMALL + 8, area.bottom() - 4)
            }
            None => (layout.list.x + 14, layout.list.y + 4),
        };
        let items = match self.chosen_all().as_slice() {
            [] => self.folder_menu(),
            [one] => self.entry_menu(one),
            _ => self.several_menu(),
        };
        self.popup(x, y, items);
    }

    /// The menu for the folder that is shown.
    fn folder_menu(&self) -> Vec<MenuItem> {
        // Nothing is made or pasted among the disks either.
        if self.in_computer() {
            return alloc::vec![
                MenuItem::new(REFRESH, tr("Refresh")).shortcut("F5"),
                MenuItem::separator(),
                MenuItem::new(MANAGE_DISKS, tr("Manage disks...")),
            ];
        }
        // The Recycle Bin is emptied; nothing is made or pasted there.
        if self.in_bin() {
            return alloc::vec![
                MenuItem::new(EMPTY_BIN, tr("Empty the Recycle Bin..."))
                    .icon(Icon::Bin)
                    .enabled(self.model.total() > 0),
                MenuItem::separator(),
                MenuItem::new(REFRESH, tr("Refresh")).shortcut("F5"),
                MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
            ];
        }
        let usable = self.model.error().is_none();
        alloc::vec![
            MenuItem::new(NEW_FOLDER, tr("New folder..."))
                .shortcut("Ctrl+Shift+N")
                .icon(Icon::Folder)
                .enabled(usable),
            MenuItem::new(NEW_TEXT_FILE, tr("New text file..."))
                .icon(Icon::TextFile)
                .enabled(usable),
            MenuItem::separator(),
            MenuItem::new(PASTE, tr("Paste"))
                .shortcut("Ctrl+V")
                .enabled(usable && clipboard::has_files()),
            MenuItem::separator(),
            MenuItem::new(REFRESH, tr("Refresh")).shortcut("F5"),
            MenuItem::new(PROPERTIES, tr("Properties")).shortcut("Alt+Enter"),
        ]
    }

    fn sort_menu(&self) -> Vec<MenuItem> {
        let in_bin = self.in_bin();
        alloc::vec![
            MenuItem::new(SORT_NAME, tr("Sort by name")),
            MenuItem::new(SORT_KIND, if in_bin { tr("Sort by where it was") } else { tr("Sort by kind") }),
            MenuItem::new(SORT_SIZE, tr("Sort by size")),
            MenuItem::new(SORT_MODIFIED, if in_bin { tr("Sort by date deleted") } else { tr("Sort by date modified") }),
        ]
    }

    fn place_menu(&self, index: usize) -> Vec<MenuItem> {
        let mut items = alloc::vec![
            MenuItem::new(PLACE_OPEN + index as u16, tr("Open")),
            MenuItem::new(PLACE_WINDOW + index as u16, tr("Open in a new window")),
        ];
        if Place::ALL.get(index) == Some(&Place::Computer) {
            items.extend([MenuItem::separator(), MenuItem::new(MANAGE_DISKS, tr("Manage disks..."))]);
        }
        items
    }

    fn open_new_menu(&mut self) {
        if self.only_on_a_disk() || self.nothing_into_bin() {
            return;
        }
        let layout = self.layout();
        let items = alloc::vec![
            MenuItem::new(NEW_FOLDER, tr("Folder...")).shortcut("Ctrl+Shift+N").icon(Icon::Folder),
            MenuItem::new(NEW_TEXT_FILE, tr("Text file...")).icon(Icon::TextFile),
        ];
        self.popup(layout.new.x, layout.new.bottom() + 2, items);
        self.new_open = true;
    }

    fn command(&mut self, id: u16) {
        let place = |base: u16| Place::ALL.get(id.wrapping_sub(base) as usize).copied();
        match id {
            OPEN => self.open_selected(false),
            OPEN_WITH => self.open_selected(true),
            // The menu of a disk has no such item.
            OPEN_WINDOW if self.in_computer() => {}
            OPEN_WINDOW => {
                if let Some((_, target)) = self.chosen() {
                    self.open_window(&target);
                }
            }
            CUT => self.copy(true),
            COPY => self.copy(false),
            PASTE => self.paste(false),
            RENAME => self.rename(),
            SHORTCUT => self.shortcut_on_desktop(),
            EXTRACT_HERE => self.extract(false),
            EXTRACT_TO => self.extract(true),
            COMPRESS => self.compress(),
            EJECT => self.eject_disk(),
            CHECK => self.check_disk(),
            MANAGE_DISKS => self.manage_disks(),
            DELETE => self.delete(false),
            RESTORE => self.restore(),
            EMPTY_BIN => self.empty_bin(),
            PROPERTIES => self.properties(),
            NEW_FOLDER => self.create(true),
            NEW_TEXT_FILE => self.create(false),
            REFRESH => {
                self.sync();
                self.message.clear();
            }
            SORT_NAME => self.model.sort_by(Column::Name),
            SORT_KIND => self.model.sort_by(Column::Kind),
            SORT_SIZE => self.model.sort_by(Column::Size),
            SORT_MODIFIED => self.model.sort_by(Column::Modified),
            _ => {
                if let Some(place) = place(PLACE_OPEN) {
                    self.go_to(shown_at(place));
                } else if let Some(place) = place(PLACE_WINDOW) {
                    // A window that is started for the top of the disk
                    // shows the disks: see `run`.
                    self.open_window(place.path());
                }
            }
        }
        self.stale = true;
    }

    // --- Keyboard and mouse --------------------------------------------------

    /// An arrow key: up or down the list by `delta` entries. Alone it
    /// selects the entry it comes to; with Shift, everything from where
    /// the Shift began to there; with Ctrl it moves the mark and leaves
    /// what is selected.
    fn step(&mut self, delta: isize, ctrl: bool, shift: bool) {
        if shift {
            self.model.extend_selection(delta);
        } else if ctrl {
            self.model.move_mark(delta);
        } else {
            self.model.move_selection(delta);
        }
    }

    /// Home or End: like [`Self::step`], to an entry of the list.
    fn step_to(&mut self, index: Option<usize>, ctrl: bool, shift: bool) {
        match index {
            Some(index) if shift => self.model.extend_to(index),
            Some(index) if ctrl => self.model.mark_at(index),
            index => self.model.select(index),
        }
    }

    fn key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.ctrl && !key.modifiers.alt;
        let alt = key.modifiers.alt && !key.modifiers.ctrl;
        let shift = key.modifiers.shift;
        self.stale = true;
        if self.search.is_focused() && !alt {
            match key.key {
                Key::Escape => {
                    self.clear_search();
                    self.search.set_focused(false);
                }
                // On to the list, with what was found.
                Key::Enter | Key::Down | Key::Tab => {
                    self.search.set_focused(false);
                    if self.model.selected().is_none() {
                        self.model.move_selection(1);
                    }
                }
                _ => {
                    if self.search.key(&key) == Edited::Text {
                        self.searched();
                    }
                }
            }
            return;
        }
        let page = self.model.rows().saturating_sub(1).max(1) as isize;
        let last = self.model.entries().len().checked_sub(1);
        match key.key {
            Key::Up if alt => self.go_up(),
            Key::Left if alt => self.go_back(),
            Key::Enter if alt => self.properties(),
            _ if alt => {}
            // The disks stand beside each other as well, and are dealt with one
            // at a time.
            Key::Up if self.in_computer() => self.step_disks(Way::Up),
            Key::Down if self.in_computer() => self.step_disks(Way::Down),
            Key::Left if self.in_computer() => self.step_disks(Way::Left),
            Key::Right if self.in_computer() => self.step_disks(Way::Right),
            Key::Home | Key::PageUp if self.in_computer() => self.choose_disk(last.map(|_| 0)),
            Key::End | Key::PageDown if self.in_computer() => self.choose_disk(last),
            Key::Character(' ' | 'a') if self.in_computer() && (ctrl || key.key == Key::Character(' ')) => {}
            Key::Up => self.step(-1, ctrl, shift),
            Key::Down => self.step(1, ctrl, shift),
            Key::PageUp => self.step(-page, ctrl, shift),
            Key::PageDown => self.step(page, ctrl, shift),
            Key::Home => self.step_to(last.map(|_| 0), ctrl, shift),
            Key::End => self.step_to(last, ctrl, shift),
            // The space bar takes the marked entry in or out. (A search
            // does not begin with a blank.)
            Key::Character(' ') => self.model.toggle_mark(),
            Key::Character('a') if ctrl => self.model.select_all(),
            Key::Function(10) if shift => self.open_menu_by_key(),
            Key::Enter => self.open_selected(false),
            Key::Backspace => self.go_up(),
            // With Shift, for good.
            Key::Delete => self.delete(shift),
            Key::Function(2) => self.rename(),
            Key::Function(5) => self.command(REFRESH),
            Key::Escape if !self.model.search().is_empty() => self.clear_search(),
            Key::Escape => {
                self.model.select(None);
                self.message.clear();
            }
            Key::Tab => self.search.set_focused(true),
            Key::Character('c') if ctrl => self.copy(false),
            Key::Character('x') if ctrl => self.copy(true),
            Key::Character('v') if ctrl => self.paste(shift),
            Key::Character('n') if ctrl && shift => self.create(true),
            Key::Character('f') if ctrl => {
                self.search.set_focused(true);
                self.search.select_all();
            }
            // Typing looks for something.
            _ if !ctrl && key.character.is_some_and(|typed| !typed.is_control()) => {
                self.search.set_focused(true);
                if self.search.key(&key) == Edited::Text {
                    self.searched();
                }
            }
            _ => {}
        }
    }

    /// A button of the mouse went down, with these keys held.
    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8, held: Modifiers, new_closed: bool) {
        // Shift goes on from where the last click was, Ctrl adds to it.
        let (extend, add) = (held.shift, held.ctrl);
        if core::mem::take(&mut self.clicked_disk) && clicks > 1 {
            return;
        }
        let target = self.target_at(x, y);
        if target == Target::Search {
            self.search.set_focused(true);
            match button {
                MouseButton::Left => {
                    self.search.press(x, clicks, extend);
                    self.drag = Drag::Search;
                }
                MouseButton::Right => {
                    let items = self.search.menu_items();
                    self.popup(x, y, items);
                    self.menu_for_search = true;
                }
                MouseButton::Middle => {}
            }
            self.stale = true;
            return;
        }
        // The list has the keyboard from here on.
        if self.search.is_focused() {
            self.search.set_focused(false);
            self.stale = true;
        }
        match (button, target) {
            // A press on the button whose menu is open puts the menu away,
            // and that has happened already.
            (MouseButton::Left, Target::New) => {
                if !new_closed {
                    self.open_new_menu();
                }
            }
            // A disk is opened when the button is let go on it, like a place.
            (MouseButton::Left, Target::Row(index) | Target::Eject(index)) if self.in_computer() => {
                self.choose_disk(Some(index));
                self.message.clear();
                self.drag = Drag::Button(target);
                self.hover = target;
                self.stale = true;
            }
            (MouseButton::Left, Target::Back | Target::Up | Target::Way(_) | Target::Place(_) | Target::Header(_)) => {
                self.drag = Drag::Button(target);
                self.hover = target;
                self.stale = true;
            }
            (MouseButton::Left, Target::Scrollbar) => {
                self.drag = Drag::Scroll;
                if let Some(top) = self.scrollbar.press(x, y) {
                    self.scroll_to(top);
                }
                self.stale = true;
            }
            (MouseButton::Left, Target::Row(index)) => {
                // Ctrl takes the entry in or out, Shift selects everything
                // from the last one to this, a plain click this one alone.
                // One of several that are selected leaves them selected
                // while the button is held: they may be dragged together.
                let plain = !add && !extend;
                let narrow = plain && self.model.is_chosen(index) && self.model.chosen().len() > 1;
                if add {
                    self.model.toggle(index);
                } else if extend {
                    self.model.extend_to(index);
                } else if !narrow {
                    self.model.select(Some(index));
                }
                self.message.clear();
                self.stale = true;
                if clicks == 2 && plain {
                    self.model.select(Some(index));
                    self.open_selected(false);
                } else if plain {
                    self.start.press(x, y);
                    self.drag = Drag::Rows { index, narrow };
                }
            }
            (MouseButton::Left, Target::List) => {
                self.model.select(None);
                self.message.clear();
                self.stale = true;
            }
            (MouseButton::Right, Target::Row(index) | Target::Eject(index)) => {
                // On one of several that are selected, the menu is for all
                // of them; anywhere else, for the entry under the pointer.
                if self.model.is_chosen(index) && self.model.chosen().len() > 1 {
                    let items = self.several_menu();
                    self.popup(x, y, items);
                } else {
                    self.model.select(Some(index));
                    if let Some(entry) = self.model.selected_entry().cloned() {
                        let items = self.entry_menu(&entry);
                        self.popup(x, y, items);
                    }
                }
            }
            (MouseButton::Right, Target::Place(index)) => {
                let items = self.place_menu(index);
                self.popup(x, y, items);
            }
            (MouseButton::Right, Target::Header(_)) => {
                let items = self.sort_menu();
                self.popup(x, y, items);
            }
            // Everywhere else, the menu is about the folder that is shown.
            (MouseButton::Right, _) => {
                if target == Target::List {
                    self.model.select(None);
                }
                let items = self.folder_menu();
                self.popup(x, y, items);
            }
            _ => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        match self.drag {
            Drag::Scroll => {
                if let Some(top) = self.scrollbar.drag(x, y) {
                    self.scroll_to(top);
                }
            }
            Drag::Search => {
                self.search.drag(x);
                self.stale = true;
            }
            // The system has the mouse: this was on its way before.
            Drag::Carried => {}
            // Nothing is dragged out of the Recycle Bin: a thing there is
            // brought back first.
            Drag::Rows { .. } if !self.in_bin() && self.start.moved(x, y) => self.begin_drag(),
            Drag::Button(_) | Drag::Rows { .. } | Drag::Nothing => {
                let hover = self.target_at(x, y);
                if hover != self.hover {
                    // Only what looks different under the pointer.
                    let shows = |target: Target| !matches!(target, Target::Nothing | Target::List | Target::Search);
                    self.stale |= shows(hover) || shows(self.hover);
                    self.hover = hover;
                }
                self.window
                    .set_cursor(if hover == Target::Search { Cursor::Text } else { Cursor::Arrow });
            }
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        // The system has the mouse, and says itself when the button is let
        // go: this was on its way before.
        if self.drag == Drag::Carried {
            return;
        }
        let drag = core::mem::replace(&mut self.drag, Drag::Nothing);
        self.start.release();
        self.scrollbar.release();
        self.search.release();
        match drag {
            Drag::Nothing => return,
            // A click on one of several that were selected: this one alone.
            Drag::Rows { index, narrow: true } => self.model.select(Some(index)),
            Drag::Button(target) if self.target_at(x, y) == target => match target {
                Target::Back => self.go_back(),
                Target::Up => self.go_up(),
                Target::Way(index) => {
                    let layout = self.layout();
                    let folder = self.way(&layout).get(index).map(|step| step.folder.clone());
                    if let Some(folder) = folder {
                        self.go_to(&folder);
                    }
                }
                Target::Place(index) => self.go_to(shown_at(Place::ALL[index])),
                Target::Header(column) => self.model.sort_by(column),
                target @ (Target::Row(_) | Target::Eject(_)) => {
                    self.clicked_disk = true;
                    if matches!(target, Target::Eject(_)) { self.eject_disk() } else { self.open_disk() }
                }
                _ => {}
            },
            _ => {}
        }
        self.stale = true;
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        let new_closed = core::mem::take(&mut self.new_closed);
        match event {
            // There is nothing here that could be lost.
            WindowEvent::Close | WindowEvent::CloseRequest => return Flow::End,
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => self.mouse_down(x, y, button, clicks, modifiers, new_closed),
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => self.mouse_up(x, y),
            WindowEvent::MouseUp { .. } => {}
            WindowEvent::MouseLeave => {
                if self.hover != Target::Nothing {
                    self.hover = Target::Nothing;
                    self.stale = true;
                }
            }
            WindowEvent::Wheel { delta, .. } => {
                self.stale |= self.scroll(delta as isize * WHEEL_ROWS);
            }
            WindowEvent::DragOver { x, y, modifiers, .. } => self.carried_over(x, y, Wish::of(modifiers.ctrl, modifiers.shift)),
            WindowEvent::DragLeave => self.forget_carried(),
            WindowEvent::Drop { x, y, modifiers, own } => {
                self.dropped(x, y, Wish::of(modifiers.ctrl, modifiers.shift), own);
            }
            WindowEvent::DragEnd { taken } => self.drag_ended(taken),
            WindowEvent::Menu(chosen) => {
                self.new_closed = core::mem::take(&mut self.new_open);
                let for_search = core::mem::take(&mut self.menu_for_search);
                self.stale = true;
                if let Some(id) = chosen {
                    self.new_closed = false;
                    if for_search {
                        if self.search.menu(id) == Edited::Text {
                            self.searched();
                        }
                    } else {
                        self.command(id);
                    }
                }
            }
            // For programs with one window at most: every start of the
            // File Explorer has a window of its own.
            WindowEvent::Again => {}
            // The window has asked already how things are to look, and says
            // `Resized` in its place.
            WindowEvent::Appearance => {}
            // A disk has answered: what it says is looked for before the next
            // event is.
            WindowEvent::Posted(_) => {}
            // The keys for music are for a program that plays something.
            WindowEvent::Media(_) => {}
        }
        Flow::Go
    }
}

/// What "Open with" shows in the window.
impl Asker for View {
    fn choose(&mut self, mut chooser: Chooser) -> Option<(usize, bool)> {
        self.arrange();
        let window = self.window.clone();
        let choice = chooser.run(&window, &mut |canvas| self.paint(canvas));
        self.window_is_back();
        choice
    }

    fn tell(&mut self, title: &str, text: &str) {
        View::tell(self, title, text);
    }

    fn kinds_changed(&mut self) {
        self.forget_kinds();
    }

    fn note(&mut self, line: &str) {
        test_line!("explorer", "{line}");
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed. `open` is the folder to start with.
fn run(window: Rc<Window>, open: Option<String>) {
    // Started for the top of the disk, the window shows the disks: that
    // is what the icon "Computer" on the desktop asks for, and "Open in a
    // new window" at the place of that name.
    let folder = match open.as_deref() {
        Some(folder) => match path::normalize(path::ROOT, folder) {
            folder if folder == path::ROOT || volumes::is_their_folder(&folder) => COMPUTER,
            _ => folder,
        },
        None => FIRST_FOLDER,
    };
    let mut view = View::new(window, folder);
    if view.model.error().is_some_and(fs::needs_administrator) {
        // The question for one is to stand over a window that shows something.
        view.refresh();
        view.go_to(folder);
    }
    loop {
        view.follow_disk();
        view.follow_disk_hint();
        view.refresh();
        // While the list moves under something that is carried at its
        // edge, the wait is as short as the steps of that.
        let wait = if view.edge == 0 && !view.disks.is_waiting() { WATCH_MS } else { EDGE_MS };
        let Some(mut event) = view.window.next_event_timeout(wait) else {
            view.edge_scroll();
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if view.handle(event) == Flow::End {
                return;
            }
            match view.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}

/// Where the program begins: with its window, and with the folder it was
/// started for, if it was started for one.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("The File Explorer shows itself in a window, and the system has given it none."));
        return 1;
    };
    run(window, env::arguments().next().filter(|folder| !folder.is_empty()).map(String::from));
    0
}
