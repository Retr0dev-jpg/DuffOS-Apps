//! The File Explorer: the program behind the "File Explorer" windows.
//!
//! What a window shows of a folder, and what copying, moving and deleting
//! mean, is in the `duffos-explorer` crate, which is tested on the machine
//! it is built on. This file is what the user sees and touches: the places
//! at the left, the bar with the way back and up and the search box, the
//! list with its columns, the menus of the right mouse button, and the
//! questions that are asked before something happens to a file.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_explorer::ops::{self, Halt, Measure};
use duffos_explorer::words;
use duffos_explorer::{Column, Explorer, Files, Place, names};
use duffos_sdk::files::{self as fs, FsError, Metadata, Timestamp, WriteMode, path};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Choice, Chooser, Dialog, Edited, Look, Scrollbar, TextField, Touch};
use duffos_sdk::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use duffos_sdk::packages;
use duffos_sdk::programs::{self, Content, Kind, types};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::{clipboard, env, println, process, test_line, time};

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
const TITLE: &str = "File Explorer";

/// The folder a window shows if it is not told which.
const FIRST_FOLDER: &str = "/Home";

const CELL: i32 = CELL_W as i32;
const SMALL: i32 = icons::SMALL as i32;
/// Height of the bar along the top.
const TOOLBAR: i32 = theme::TOOLBAR_HEIGHT;
/// Height of the headings of the columns.
const HEADER: i32 = 28;
/// Height of an entry of the list.
const ROW: i32 = theme::ROW_HEIGHT;
/// Height of a place at the left.
const PLACE_ROW: i32 = 32;
/// Width of the columns for the kind, for the size and for the date.
const KIND_COLUMN: i32 = 100;
const SIZE_COLUMN: i32 = 84;
const DATE_COLUMN: i32 = 150;
/// The date is left out of a list that is narrower than this, and the kind
/// out of one that is narrower than that.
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
/// How much of a file is looked at to tell whether it holds text.
const SAMPLE_BYTES: usize = 4096;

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
/// The items for the places follow from these numbers on.
const PLACE_OPEN: u16 = 20;
const PLACE_WINDOW: u16 = 30;

/// The disk, the way every program reaches it: through the file system
/// service.
struct Disk;

impl Files for Disk {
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

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        fs::rename(from, to)
    }
}

/// The kind of the files with one ending, as the list shows it.
struct Shown {
    kind: Kind,
    icon: Icon,
}

/// The picture of a program's file that was looked at, and what the file
/// was like then: a file that has changed since is looked at again.
struct Picture {
    size: u64,
    modified: Option<Timestamp>,
    icon: Icon,
}

/// The most pictures of programs that are kept.
const MAX_PICTURES: usize = 64;

/// What the system says about the kinds of files, and what the files of
/// programs say about themselves: asked once and kept, the kinds until the
/// registry changes.
#[derive(Default)]
struct Kinds {
    by_ending: BTreeMap<String, Rc<Shown>>,
    /// By the path of the file, in small letters.
    pictures: BTreeMap<String, Picture>,
}

impl Kinds {
    /// The kind of the file with this name.
    fn of(&mut self, name: &str) -> Rc<Shown> {
        let ending = types::ending(name);
        if let Some(shown) = self.by_ending.get(&ending) {
            return shown.clone();
        }
        let kind = programs::kind_of(&ending);
        let icon = Icon::from_description(&kind.icon).unwrap_or(Icon::File);
        let shown = Rc::new(Shown { kind, icon });
        self.by_ending.insert(ending, shown.clone());
        shown
    }

    /// What the kind of an entry is called.
    fn name_of(&mut self, entry: &Metadata) -> String {
        if entry.is_dir { String::from(types::FOLDER) } else { self.of(&entry.name).kind.name.clone() }
    }

    /// The picture for an entry of `folder`. A program has its own, which
    /// its file names or draws.
    fn icon_of(&mut self, folder: &str, entry: &Metadata) -> Icon {
        if entry.is_dir {
            return Icon::Folder;
        }
        let shown = self.of(&entry.name);
        if shown.kind.content != Content::Program {
            return shown.icon;
        }
        let file = path::join(folder, &entry.name);
        let key = file.to_ascii_lowercase();
        if let Some(picture) = self.pictures.get(&key)
            && picture.size == entry.size
            && picture.modified == entry.modified
        {
            return picture.icon;
        }
        let asked = programs::about(&file).ok().and_then(|about| Icon::from_description(&about.icon).ok());
        let picture = Picture {
            size: entry.size,
            modified: entry.modified,
            icon: asked.unwrap_or(shown.icon),
        };
        if self.pictures.len() >= MAX_PICTURES {
            self.pictures.clear();
        }
        let icon = picture.icon;
        self.pictures.insert(key, picture);
        icon
    }

    /// The registry says something else now.
    fn forget(&mut self) {
        self.by_ending.clear();
    }
}

/// What a file holds, as far as its beginning and its notes tell.
fn holds(target: &str, sample: &[u8]) -> Content {
    if programs::begins_like_one(sample) && programs::about(target).is_ok() {
        Content::Program
    } else if packages::has_signature(sample) {
        Content::Package
    } else if words::looks_like_text(sample) {
        Content::Text
    } else {
        Content::Any
    }
}

/// The name of an icon for the test scenarios.
fn icon_name(icon: Icon) -> &'static str {
    icon.name().unwrap_or("a drawing of its own")
}

/// The parts of the window that do something when they are clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Nothing,
    Back,
    Up,
    New,
    Search,
    /// A place at the left, by its number.
    Place(usize),
    /// The heading of a column.
    Header(Column),
    /// An entry of the list, by its number in the list.
    Row(usize),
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
    /// What the kinds of files are called and look like.
    kinds: Rc<RefCell<Kinds>>,
    /// Says when the registry names a kind differently.
    kinds_watch: Option<registry::Watch>,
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
    /// The menu of the "New" button is open.
    new_open: bool,
    /// It was put away by the event before this one.
    new_closed: bool,
    /// The menu that is open is the one of the search box.
    menu_for_search: bool,
    /// What [`fs::generation`] said when the folder was last read, and when
    /// that was.
    generation: u64,
    read_at: u64,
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

/// What became of an event.
#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

/// The folders on the way to a folder, from the top: the names the user
/// reads, not the path.
fn way_to(folder: &str) -> Vec<&str> {
    let mut way = alloc::vec![Place::Computer.label()];
    way.extend(path::components(folder));
    way
}

/// What a folder holds, in words: "3 files, 1 folder".
fn contents(measure: Measure) -> String {
    let count = |number: u32, one: &str, many: &str| match number {
        1 => format!("1 {one}"),
        number => format!("{number} {many}"),
    };
    match (measure.files, measure.folders) {
        (0, 0) => String::from("Nothing"),
        (files, 0) => count(files, "file", "files"),
        (0, folders) => count(folders, "folder", "folders"),
        (files, folders) => format!("{}, {}", count(files, "file", "files"), count(folders, "folder", "folders")),
    }
}

/// A size in round numbers and to the byte.
fn both_sizes(bytes: u64) -> String {
    format!("{} ({})", words::size(bytes), words::exact_size(bytes))
}

fn icon_of_place(place: Place) -> Icon {
    match place {
        Place::Home => Icon::Home,
        Place::Documents => Icon::Documents,
        Place::Pictures => Icon::Pictures,
        Place::Computer => Icon::Computer,
    }
}

fn column_name(column: Column) -> &'static str {
    match column {
        Column::Name => "Name",
        Column::Kind => "Kind",
        Column::Size => "Size",
        Column::Modified => "Date modified",
    }
}

impl View {
    fn new(window: Rc<Window>, folder: &str) -> Self {
        let (width, height) = window.size();
        let generation = fs::generation();
        // Asked for before the first kind is: a change in between is told.
        let kinds_watch = registry::Watch::new(types::BRANCH).ok();
        let kinds = Rc::new(RefCell::new(Kinds::default()));
        let mut model = Explorer::new(folder, 1, &mut Disk);
        let namer = kinds.clone();
        model.set_kinds(Box::new(move |entry| namer.borrow_mut().name_of(entry)));
        Self {
            window,
            model,
            kinds,
            kinds_watch,
            size: (width as i32, height as i32),
            search: TextField::new("Search this folder").with_icon(Icon::Search),
            scrollbar: Scrollbar::new(true),
            message: String::new(),
            focused: true,
            hover: Target::Nothing,
            drag: Drag::Nothing,
            new_open: false,
            new_closed: false,
            menu_for_search: false,
            generation,
            read_at: time::uptime_ms(),
            now: fs::clock(),
            clock_at: time::uptime_ms(),
            stale: true,
            title: String::new(),
            told: String::new(),
            told_list: String::new(),
            told_selected: String::new(),
        }
    }

    // --- Where things are --------------------------------------------------

    fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let control_y = (TOOLBAR - theme::CONTROL_HEIGHT) / 2;
        let back = Rect::new(8, control_y, theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let up = Rect::new(back.right() + 4, control_y, theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let search_width = (width / 3).clamp(120, 220);
        let search = Rect::new(width - 10 - search_width, control_y, search_width, theme::CONTROL_HEIGHT);
        let new_width = SMALL + 6 + font::text_width("New") + 24;
        let new = Rect::new(search.x - 8 - new_width, control_y, new_width, theme::CONTROL_HEIGHT);
        let way_x = up.right() + 12;
        let way = Rect::new(way_x, 0, (new.x - 12 - way_x).max(0), TOOLBAR);

        let status = Rect::new(0, height - theme::STATUS_HEIGHT, width, theme::STATUS_HEIGHT);
        let sidebar_width = if width < 580 { 132 } else { 156 };
        let sidebar = Rect::new(0, TOOLBAR, sidebar_width, (status.y - TOOLBAR).max(0));
        let header = Rect::new(sidebar.right(), TOOLBAR, (width - sidebar.right()).max(0), HEADER);
        let list = Rect::new(header.x, header.bottom(), header.w, (status.y - header.bottom()).max(0));
        // The room of the scroll bar stays free whether there is one or
        // not, so that the columns stay where they are.
        let right = width - theme::SCROLLBAR;
        let date_x = if header.w < DATE_FROM_WIDTH { right } else { right - DATE_COLUMN };
        let size_x = date_x - SIZE_COLUMN;
        Layout {
            back,
            up,
            new,
            search,
            way,
            sidebar,
            header,
            list,
            scrollbar: Rect::new(right, list.y, theme::SCROLLBAR, list.h),
            status,
            kind_x: if header.w < KIND_FROM_WIDTH { size_x } else { size_x - KIND_COLUMN },
            size_x,
            date_x,
            right,
            rows: (list.h / ROW).max(1) as usize,
        }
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
        if let Some(index) = (0..Place::ALL.len()).find(|&index| self.place_rect(&layout, index).contains(x, y)) {
            return Target::Place(index);
        }
        if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
            return Target::Scrollbar;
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
        self.scrollbar
            .set(layout.scrollbar, self.model.entries().len(), layout.rows, self.model.top());
    }

    // --- Drawing -----------------------------------------------------------

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let layout = self.layout();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        self.paint_list(&mut painter, &layout);
        self.paint_sidebar(&mut painter, &layout);
        self.paint_toolbar(&mut painter, &layout, bounds);

        // The status bar.
        painter.fill(layout.status, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, layout.status.y, bounds.w, 1), theme::DIVIDER);
        let y = text_y(layout.status) + 1;
        let after = painter.text(theme::PADDING, y, &self.model.status(), theme::TEXT_MUTED);
        let about;
        let words = if !self.message.is_empty() {
            &self.message
        } else if let Some(entry) = self.model.selected_entry() {
            let kind = self.kinds.borrow_mut().name_of(entry);
            about = if entry.is_dir {
                format!("{} - {kind}", entry.name)
            } else {
                format!("{} - {kind}, {}", entry.name, words::size(entry.size))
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
            touch(Target::Up).disabled(!self.model.can_go_up()),
        );

        // The way to the folder; of a long one, the end.
        let way = way_to(self.model.folder());
        let width = |way: &[&str]| {
            way.iter().map(|name| font::text_width(name)).sum::<i32>() + (way.len() as i32 - 1) * ARROW
        };
        let mut first = 0;
        while first + 1 < way.len() && width(&way[first..]) > layout.way.w {
            first += 1;
        }
        let mut x = layout.way.x;
        let y = text_y(layout.way);
        for (index, name) in way.iter().enumerate().skip(first) {
            if index > first {
                painter.icon(
                    Icon::ChevronRight,
                    icons::SMALL,
                    x + 4,
                    layout.way.y + (layout.way.h - SMALL) / 2,
                    theme::TEXT_FAINT,
                );
                x += ARROW;
            }
            if index + 1 == way.len() {
                painter.text_fitted(x, y, name, layout.way.right() - x, theme::TEXT, Weight::Bold);
            } else {
                x = painter.text(x, y, name, theme::TEXT_MUTED);
            }
        }

        let new = Touch {
            hovered: self.hover == Target::New || self.new_open,
            pressed: self.new_open,
            ..Touch::default()
        };
        widgets::icon_text_button(painter, layout.new, Icon::Plus, "New", Look::Plain, new);
        self.search.paint(painter);
    }

    fn paint_sidebar(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.sidebar, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(layout.sidebar.right() - 1, layout.sidebar.y, 1, layout.sidebar.h), theme::DIVIDER);
        let here = Place::of(self.model.folder());
        for (index, place) in Place::ALL.into_iter().enumerate() {
            let area = self.place_rect(layout, index);
            if area.bottom() > layout.sidebar.bottom() {
                break;
            }
            let target = Target::Place(index);
            if self.drag == Drag::Button(target) && self.hover == target {
                painter.round(area, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if here == Some(place) {
                painter.round(area, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == target {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            painter.icon(icon_of_place(place), icons::SMALL, area.x + 10, area.y + (area.h - SMALL) / 2, theme::TEXT);
            let x = area.x + 10 + SMALL + 10;
            painter.text_fitted(x, text_y(area), place.label(), area.right() - 6 - x, theme::TEXT, Weight::Regular);
        }
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let entries = self.model.entries();
        let folder = self.model.folder();
        let name_x = layout.list.x + 14 + SMALL + 8;
        let size_right = layout.date_x - 18;
        let with_kind = layout.kind_x < layout.size_x;
        let with_date = layout.date_x < layout.right;
        let mut kinds = self.kinds.borrow_mut();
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
            if self.model.selected() == Some(index) {
                let color = if self.focused && !self.search.is_focused() {
                    theme::SELECTION
                } else {
                    theme::HOVER_CHROME
                };
                painter.round(band, theme::RADIUS_CONTROL, color);
            } else if self.hover == Target::Row(index) {
                painter.round(band, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let leaving = !cut.is_empty() && {
                let full = path::join(folder, &entry.name);
                cut.iter().any(|other| other.eq_ignore_ascii_case(&full))
            };
            let icon = kinds.icon_of(folder, entry);
            painter.icon(icon, icons::SMALL, area.x + 14, area.y + (area.h - SMALL) / 2, theme::TEXT);
            let y = text_y(area);
            painter.text_fitted(
                name_x,
                y,
                &entry.name,
                layout.kind_x - 6 - name_x,
                if leaving { theme::TEXT_FAINT } else { theme::TEXT },
                Weight::Regular,
            );
            if with_kind {
                let kind = kinds.name_of(entry);
                painter.text_fitted(layout.kind_x, y, &kind, KIND_COLUMN - 6, theme::TEXT_MUTED, Weight::Regular);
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
            let words = match self.model.error() {
                Some(error) => format!("This folder cannot be shown. {}", widgets::explain(error)),
                None if !self.model.search().is_empty() => {
                    format!("Nothing in this folder has \"{}\" in its name.", self.model.search())
                }
                None => String::from("This folder is empty."),
            };
            let columns = ((layout.right - layout.list.x - 28) / CELL).max(1) as usize;
            for (index, line) in widgets::wrap(&words, columns).iter().enumerate() {
                painter.text(layout.list.x + 14, layout.list.y + 12 + index as i32 * 20, line, theme::TEXT_MUTED);
            }
        }
        self.scrollbar.paint(painter, self.hover == Target::Scrollbar);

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
            let label = column_name(column);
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
                        painter.icon(arrow, icons::SMALL, x - SMALL - 2, arrow_y, theme::TEXT_MUTED);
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

    /// Brings the window up to date with the list.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.arrange();
        let title = format!("{} - {TITLE}", self.model.title());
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
                None => self.model.status(),
            };
            let told = format!(
                "{}: {holds}, selected {}, search {:?}, by {} {}, top {}, status {:?}",
                self.model.folder(),
                self.model.selected_entry().map_or("nothing", |entry| entry.name.as_str()),
                self.model.search(),
                column_name(sorting.column),
                if sorting.ascending { "up" } else { "down" },
                self.model.top(),
                self.message
            );
            if told != self.told {
                test_line!("explorer", "{told}");
                self.told = told;
            }
            let names: Vec<&str> = self.model.entries().iter().take(12).map(|entry| entry.name.as_str()).collect();
            let list = names.join(", ");
            if list != self.told_list {
                test_line!("explorer", "shows: {list}");
                self.told_list = list;
            }
            // What the selected entry is taken for.
            let selected = match self.model.selected_entry() {
                Some(entry) => {
                    let mut kinds = self.kinds.borrow_mut();
                    let icon = kinds.icon_of(self.model.folder(), entry);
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
    fn with_disk(&mut self, read: impl FnOnce(&mut Explorer, &mut Disk)) {
        // Asked first: a change that comes in the middle must not be missed.
        self.generation = fs::generation();
        read(&mut self.model, &mut Disk);
        self.read_at = time::uptime_ms();
        self.read_clock();
        self.stale = true;
    }

    fn read_clock(&mut self) {
        self.now = fs::clock();
        self.clock_at = time::uptime_ms();
    }

    /// Reads the folder again.
    fn sync(&mut self) {
        self.with_disk(|model, disk| model.refresh(disk));
    }

    /// Looks whether something else changed the disk, or the day, and shows
    /// what is there now.
    fn follow_disk(&mut self) {
        // The kinds of files are in the registry, and somebody may just
        // have called one of them something else.
        if self.kinds_watch.as_mut().is_some_and(|watch| watch.wait(0).unwrap_or(false)) {
            self.forget_kinds();
        }
        let now = time::uptime_ms();
        if fs::generation() != self.generation && now.saturating_sub(self.read_at) >= SETTLE_MS {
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

    /// Does something that can take a while: the status bar says what, and
    /// what the user types and clicks in the meantime is not kept for
    /// later. The work is told to stop when the window has to close.
    fn busy<R>(&mut self, what: &str, work: impl FnOnce(&mut dyn Files, &mut dyn FnMut() -> bool) -> R) -> R {
        self.message = String::from(what);
        self.stale = true;
        self.refresh();
        let window = self.window.clone();
        // What the window has to know about afterwards all the same.
        let mut kept: Vec<WindowEvent> = Vec::new();
        let mut stopped = false;
        let mut go_on = || {
            while let Some(event) = window.poll_event() {
                match event {
                    WindowEvent::Close | WindowEvent::CloseRequest => {
                        kept.push(event);
                        stopped = true;
                    }
                    WindowEvent::Resized | WindowEvent::Focus(_) => {
                        kept.retain(|other| core::mem::discriminant(other) != core::mem::discriminant(&event));
                        kept.push(event);
                    }
                    _ => {}
                }
            }
            !stopped
        };
        let result = work(&mut Disk, &mut go_on);
        for event in kept.into_iter().rev() {
            window.unread(event);
        }
        self.message.clear();
        self.stale = true;
        result
    }

    // --- Questions ---------------------------------------------------------

    /// Shows a dialog over the window. Returns the number of the button the
    /// user chose, and what the text field of the dialog held.
    fn ask(&mut self, mut dialog: Dialog) -> (usize, String) {
        self.arrange();
        let window = self.window.clone();
        let choice = dialog.run(&window, &mut |canvas| self.paint(canvas));
        // The window is the program's own again.
        self.drag = Drag::Nothing;
        self.hover = Target::Nothing;
        self.scrollbar.release();
        self.search.release();
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.stale = true;
        (choice, dialog.value())
    }

    fn tell(&mut self, title: &str, text: &str) {
        self.ask(Dialog::message(title, text).warning());
    }

    /// Shows a list of things to choose one from, over the window. Returns
    /// the number of what was chosen and whether its box was ticked.
    fn choose(&mut self, mut chooser: Chooser) -> Option<(usize, bool)> {
        self.arrange();
        let window = self.window.clone();
        let choice = chooser.run(&window, &mut |canvas| self.paint(canvas));
        // The window is the program's own again.
        self.drag = Drag::Nothing;
        self.hover = Target::Nothing;
        self.scrollbar.release();
        self.search.release();
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.stale = true;
        choice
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
                    self.tell("This name cannot be used", why);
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

    fn go_to(&mut self, folder: &str) {
        self.with_disk(|model, disk| model.go_to(folder, disk));
        self.moved();
    }

    fn go_back(&mut self) {
        if self.model.can_go_back() {
            self.with_disk(|model, disk| {
                model.go_back(disk);
            });
            self.moved();
        }
    }

    fn go_up(&mut self) {
        if self.model.can_go_up() {
            self.with_disk(|model, disk| {
                model.go_up(disk);
            });
            self.moved();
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
            self.tell("Another window could not be opened", &format!("The folder was not opened: {error}."));
        }
    }

    // --- Doing things with files ---------------------------------------------

    /// The selected entry and its full path.
    fn chosen(&self) -> Option<(Metadata, String)> {
        Some((self.model.selected_entry()?.clone(), self.model.selected_path()?))
    }

    /// Like [`Self::chosen`], and says so if nothing is selected.
    fn chosen_or_say(&mut self) -> Option<(Metadata, String)> {
        let chosen = self.chosen();
        if chosen.is_none() {
            self.message = String::from("Select a file or a folder first.");
            self.stale = true;
        }
        chosen
    }

    /// Opens the selected entry: goes into a folder, starts a program,
    /// and hands any other file to the program that opens files of its
    /// kind. With `choosing`, the user is asked which program that is to
    /// be.
    fn open_selected(&mut self, choosing: bool) {
        let Some((entry, target)) = self.chosen() else {
            return;
        };
        if entry.is_dir {
            self.go_to(&target);
            return;
        }
        let name = &entry.name;
        let mut sample = alloc::vec![0u8; SAMPLE_BYTES];
        let count = match fs::read_at(&target, 0, &mut sample) {
            Ok(count) => count,
            Err(error) => {
                self.tell("The file could not be opened", &format!("{name} could not be read. {}", widgets::explain(error)));
                self.sync();
                return;
            }
        };
        // What a file is, its name says and what it holds says. Where the
        // two do not agree, nobody can tell what opening it would do.
        let shown = self.kinds.borrow_mut().of(name);
        let kind = &shown.kind;
        let holds = holds(&target, &sample[..count]);
        let disagree = match (kind.content, holds) {
            (Content::Program, Content::Program) => None,
            (Content::Program, _) => Some(format!(
                "{name} is called a program: its name ends with .{}. What it holds is {}, not a program. It was not started.",
                types::PROGRAM,
                holds.words()
            )),
            (_, Content::Program) => Some(format!(
                "{name} holds a program, but its name calls it something else ({}): the name of a program ends with .{}. \
                 It was not opened.",
                kind.name,
                types::PROGRAM
            )),
            (Content::Package, Content::Package) => None,
            (Content::Package, _) => Some(format!(
                "{name} is called a package: its name ends with .{}. What it holds is {}, not a package. It was not \
                 opened.",
                types::PACKAGE,
                holds.words()
            )),
            (_, Content::Package) => Some(format!(
                "{name} holds a package, but its name calls it something else ({}): the name of a package ends with \
                 .{}. It was not opened.",
                kind.name,
                types::PACKAGE
            )),
            (Content::Text, Content::Text) => None,
            (Content::Text, _) => Some(format!(
                "{name} is called text ({}), but what it holds is {}, not text. It was not opened.",
                kind.name,
                holds.words()
            )),
            _ => None,
        };
        if let Some(text) = disagree {
            test_line!("explorer", "refused {target}: its name says {}, it holds {}", kind.name, holds.words());
            self.tell("This file is not what its name says", &text);
            return;
        }
        if kind.content == Content::Program {
            self.start(name, &target, None);
            return;
        }
        // The program the system has for files of this kind, unless the
        // user is to say which.
        let set = kind.program.as_deref().and_then(programs::file_of);
        let program = match set {
            Some(file) if !choosing => file,
            _ => match self.ask_program(name, kind) {
                Some(file) => file,
                None => return,
            },
        };
        self.start(name, &program, Some(&target));
    }

    /// Starts a program: for itself, or with a `file` to open, which `name`
    /// is the name of then.
    fn start(&mut self, name: &str, program: &str, file: Option<&str>) {
        // What the program is called, for the words about it.
        let title = programs::about(program).map_or_else(|_| String::from(path::file_name(program).unwrap_or(program)), |about| about.name);
        let arguments: &[&str] = match &file {
            Some(file) => core::slice::from_ref(file),
            None => &[],
        };
        match process::spawn_detached(program, arguments) {
            Ok(_) => {
                self.message = match file {
                    Some(file) => {
                        test_line!("explorer", "opened {file} with {program}");
                        format!("Opened {name} in {title}.")
                    }
                    None => {
                        test_line!("explorer", "started {program}");
                        format!("Started {title}.")
                    }
                };
                self.stale = true;
            }
            Err(error) => {
                let error = process::describe(error);
                let what = if file.is_some() { "opened" } else { "started" };
                self.tell(&format!("{title} could not be started"), &format!("{name} was not {what}: {error}."));
            }
        }
    }

    /// Asks which program a file is to be opened with: those the system
    /// knows that say they open such files, and those the registry names
    /// for the kind. Returns the file of the program that was chosen. If
    /// the user asks for it, files of the kind are opened with that
    /// program from now on.
    fn ask_program(&mut self, name: &str, kind: &Kind) -> Option<String> {
        let ending = types::ending(name);
        let mut offered: Vec<(programs::Known, Choice)> = Vec::new();
        for program in programs::known() {
            // A program whose file says nothing cannot be started either.
            let Ok(about) = programs::about(&program.file) else {
                continue;
            };
            let named = kind.program.as_deref() == Some(program.id.as_str()) || kind.others.contains(&program.id);
            if named || types::claims(&about.opens, &ending) {
                let choice = Choice {
                    icon: Icon::from_description(&about.icon).unwrap_or(Icon::Program),
                    label: about.name,
                };
                offered.push((program, choice));
            }
        }
        if offered.is_empty() {
            test_line!("explorer", "no program opens {name}");
            self.tell(
                "No program opens this file",
                &format!("{name} is a {}, and none of the programs DuffOS knows says that it opens such files.", kind.name),
            );
            return None;
        }
        let usual = offered.iter().position(|(program, _)| kind.program.as_deref() == Some(program.id.as_str()));
        let text = match usual {
            Some(_) => format!("Choose the program to open {name} with."),
            None => format!("No program is set for files like {name} ({}). Choose the program to open it with.", kind.name),
        };
        // Only a kind that has a name of its own can be given a program.
        let key = types::key_of(&ending, "program");
        let choices = offered.iter().map(|(_, choice)| choice.clone()).collect();
        let mut chooser = Chooser::new("Open with", &text, choices).selected(usual.unwrap_or(0)).accept("Open");
        if key.is_some() {
            chooser = chooser.tick(&format!("Always open .{ending} files with this program"));
        }
        let (index, always) = self.choose(chooser)?;
        let (program, choice) = offered.swap_remove(index);
        if let Some(key) = key.filter(|_| always) {
            match registry::write(&key, &Value::Text(program.id.clone())) {
                Ok(_) => {
                    test_line!("explorer", "{key} = {}", program.id);
                    self.forget_kinds();
                }
                Err(error) => self.tell(
                    "The choice could not be kept",
                    &format!(
                        "{name} is opened in {} this once. That .{ending} files are always opened with it could not be written down: {}.",
                        choice.label,
                        error.message()
                    ),
                ),
            }
        }
        Some(program.file)
    }

    /// Makes a folder or an empty text file in the folder that is shown,
    /// with a name the user is asked for.
    fn create(&mut self, folder: bool) {
        let here = String::from(self.model.folder());
        let (title, question, wanted) = if folder {
            ("New folder", "Name of the new folder:", "New folder")
        } else {
            ("New text file", "Name of the new text file:", "New text file.txt")
        };
        let mut offered = names::free(wanted, &mut |name| ops::exists(&mut Disk, &path::join(&here, name)));
        loop {
            let Some(typed) = self.ask_name(title, question, &offered, "Create", !folder) else {
                return;
            };
            let name = if folder { typed } else { names::with_text_ending(&typed) };
            let target = path::join(&here, &name);
            if ops::exists(&mut Disk, &target) {
                self.tell(
                    "This name is taken",
                    &format!("There is already something called {name} in this folder. Choose another name."),
                );
                offered = name;
                continue;
            }
            let made = if folder { fs::create_dir(&target) } else { fs::write(&target, &[], WriteMode::Replace) };
            match made {
                Ok(()) => {
                    test_line!("explorer", "made {target}");
                    // The new thing is shown whatever was searched for.
                    self.search.set_text("");
                    self.model.set_search("");
                    self.sync();
                    self.model.select_name(&name);
                    self.message = format!("Made {name}.");
                }
                Err(error) => {
                    self.sync();
                    self.tell("That did not work", &format!("{name} could not be made. {}", widgets::explain(error)));
                }
            }
            return;
        }
    }

    fn rename(&mut self) {
        let Some((entry, source)) = self.chosen_or_say() else {
            return;
        };
        let here = String::from(self.model.folder());
        let question = format!("New name for {}:", entry.name);
        let mut offered = entry.name.clone();
        loop {
            let Some(name) = self.ask_name("Rename", &question, &offered, "Rename", !entry.is_dir) else {
                return;
            };
            if name == entry.name {
                return;
            }
            let target = path::join(&here, &name);
            // The same name in other letters is no other thing.
            if !name.eq_ignore_ascii_case(&entry.name) && ops::exists(&mut Disk, &target) {
                self.tell(
                    "This name is taken",
                    &format!("There is already something called {name} in this folder. Choose another name."),
                );
                offered = name;
                continue;
            }
            let renamed = fs::rename(&source, &target);
            self.sync();
            match renamed {
                Ok(()) => {
                    test_line!("explorer", "renamed {source} to {target}");
                    self.model.select_name(&name);
                    self.message = format!("{} is called {name} now.", entry.name);
                }
                Err(error) => self.tell(
                    "The name was not changed",
                    &format!("{} could not be renamed. {}", entry.name, widgets::explain(error)),
                ),
            }
            return;
        }
    }

    fn delete(&mut self) {
        let Some((entry, target)) = self.chosen_or_say() else {
            return;
        };
        let name = &entry.name;
        let (title, text) = if entry.is_dir {
            let inside = match ops::measure(&mut Disk, &target) {
                Ok(measure) if measure.files + measure.folders > 0 => {
                    format!(" and everything in it ({})", contents(measure).to_lowercase())
                }
                _ => String::new(),
            };
            (
                "Delete this folder?",
                format!("Do you want to delete the folder {name}{inside}? It cannot be brought back."),
            )
        } else {
            (
                "Delete this file?",
                format!("Do you want to delete {name}? It cannot be brought back."),
            )
        };
        if self.ask(Dialog::confirm(title, &text, &["Delete", "Cancel"]).warning()).0 != 0 {
            return;
        }
        let result = self.busy(&format!("Deleting {name}..."), |files, go_on| ops::remove(files, &target, go_on));
        self.sync();
        match result {
            Ok(()) => {
                test_line!("explorer", "deleted {target}");
                self.message = format!("Deleted {name}.");
            }
            Err(Halt::Stopped) => {}
            Err(Halt::Error(error)) => self.tell(
                "Not everything was deleted",
                &format!("{name} could not be deleted. {}", widgets::explain(error)),
            ),
        }
    }

    /// Remembers the selected entry for pasting: as a copy, or to be moved.
    fn copy(&mut self, cut: bool) {
        let Some((entry, target)) = self.chosen_or_say() else {
            return;
        };
        clipboard::set_files(alloc::vec![target], cut);
        self.message = if cut {
            format!("{} moves to where you paste it.", entry.name)
        } else {
            format!("Copied {}. Paste it where you want the copy.", entry.name)
        };
        self.stale = true;
    }

    fn paste(&mut self) {
        let Some((sources, cut)) = clipboard::files() else {
            self.message = String::from("There is nothing to paste. Copy or cut a file or a folder first.");
            self.stale = true;
            return;
        };
        let here = String::from(self.model.folder());
        let what = if cut { "Moving..." } else { "Copying..." };
        let result = self.busy(what, |files, go_on| ops::paste(files, &sources, cut, &here, go_on));
        self.search.set_text("");
        self.model.set_search("");
        self.sync();
        match result {
            Ok(pasted) => {
                test_line!("explorer", "pasted {} into {here}", pasted.join(", "));
                // What was cut has arrived, and is not pasted a second time.
                if cut && clipboard::files().is_some_and(|(now, _)| now == sources) {
                    clipboard::take();
                }
                if let Some(first) = pasted.first() {
                    self.model.select_name(first);
                }
                self.message = match (pasted.as_slice(), cut) {
                    ([one], true) => format!("Moved {one} here."),
                    ([one], false) => format!("Pasted {one}."),
                    (many, _) => format!("Pasted {} things.", many.len()),
                };
            }
            Err((_, Halt::Stopped)) => {}
            Err((source, Halt::Error(error))) => {
                let name = path::file_name(&source).unwrap_or(&source);
                let text = match error {
                    FsError::AlreadyExists => format!(
                        "There is already something called {name} in this folder. Give one of the two another name first."
                    ),
                    FsError::NotFound => format!("{name} is not where it was any more."),
                    other => format!(
                        "{name} could not be {} here. {}",
                        if cut { "moved" } else { "copied" },
                        widgets::explain(other)
                    ),
                };
                self.tell(if cut { "Nothing was moved" } else { "Nothing was copied" }, &text);
            }
        }
    }

    /// Shows what there is to know about the selected entry, or about the
    /// folder that is shown if nothing is selected.
    fn properties(&mut self) {
        let (entry, target) = match self.chosen() {
            Some((entry, target)) => (Some(entry), target),
            None => (None, String::from(self.model.folder())),
        };
        let mut facts: Vec<(&str, String)> = Vec::new();
        if target == path::ROOT {
            // The disk as a whole.
            facts.push(("Name", String::from(Place::Computer.label())));
            facts.push(("Kind", String::from("Disk")));
            match self.busy("Counting...", |files, _| ops::measure(files, &target)) {
                Ok(measure) => facts.push(("Contains", contents(measure))),
                Err(error) => facts.push(("Contains", String::from(widgets::explain(error)))),
            }
            if let Ok(info) = fs::info() {
                facts.push(("Disk size", words::size(info.total_bytes)));
                facts.push(("Free space", words::size(info.free_bytes)));
            }
        } else {
            let found = match entry {
                Some(entry) => Ok(entry),
                None => fs::metadata(&target),
            };
            let found = match found {
                Ok(found) => found,
                Err(error) => {
                    self.sync();
                    self.tell("Nothing to show", widgets::explain(error));
                    return;
                }
            };
            facts.push(("Name", found.name.clone()));
            facts.push(("Kind", self.kinds.borrow_mut().name_of(&found)));
            if !found.is_dir {
                let shown = self.kinds.borrow_mut().of(&found.name);
                if shown.kind.content == Content::Program {
                    // What the program says about itself.
                    if let Ok(about) = programs::about(&target) {
                        let version = if about.version.is_empty() { String::new() } else { format!(" {}", about.version) };
                        facts.push(("Program", format!("{}{version}", about.name)));
                    }
                } else if let Some(file) = shown.kind.program.as_deref().and_then(programs::file_of) {
                    let title = programs::about(&file).map_or(file, |about| about.name);
                    facts.push(("Opens with", title));
                }
            }
            facts.push(("Location", way_to(path::parent(&target)).join(" > ")));
            if found.is_dir {
                match self.busy("Counting...", |files, _| ops::measure(files, &target)) {
                    Ok(measure) => {
                        facts.push(("Contains", contents(measure)));
                        facts.push(("Size", both_sizes(measure.bytes)));
                    }
                    Err(error) => facts.push(("Contains", String::from(widgets::explain(error)))),
                }
            } else {
                facts.push(("Size", both_sizes(found.size)));
            }
            facts.push(("Modified", words::long_date(found.modified)));
        }
        self.ask(Dialog::facts("Properties", &facts));
    }

    // --- Menus -------------------------------------------------------------

    fn popup(&mut self, x: i32, y: i32, items: Vec<MenuItem>) {
        self.menu_for_search = false;
        self.window.popup_menu(x, y, items);
        self.stale = true;
    }

    /// The menu for an entry of the list.
    fn entry_menu(&self, entry: &Metadata) -> Vec<MenuItem> {
        let mut items = alloc::vec![MenuItem::new(OPEN, "Open").shortcut("Enter")];
        if entry.is_dir {
            items.push(MenuItem::new(OPEN_WINDOW, "Open in a new window"));
        } else if self.kinds.borrow_mut().of(&entry.name).kind.content != Content::Program {
            // A program is started; no other program opens it.
            items.push(MenuItem::new(OPEN_WITH, "Open with..."));
        }
        items.extend([
            MenuItem::separator(),
            MenuItem::new(CUT, "Cut").shortcut("Ctrl+X"),
            MenuItem::new(COPY, "Copy").shortcut("Ctrl+C"),
            MenuItem::separator(),
            MenuItem::new(RENAME, "Rename...").shortcut("F2"),
            MenuItem::new(DELETE, "Delete...").shortcut("Del"),
            MenuItem::separator(),
            MenuItem::new(PROPERTIES, "Properties").shortcut("Alt+Enter"),
        ]);
        items
    }

    /// The menu for the folder that is shown.
    fn folder_menu(&self) -> Vec<MenuItem> {
        let usable = self.model.error().is_none();
        alloc::vec![
            MenuItem::new(NEW_FOLDER, "New folder...")
                .shortcut("Ctrl+Shift+N")
                .icon(Icon::Folder)
                .enabled(usable),
            MenuItem::new(NEW_TEXT_FILE, "New text file...")
                .icon(Icon::TextFile)
                .enabled(usable),
            MenuItem::separator(),
            MenuItem::new(PASTE, "Paste")
                .shortcut("Ctrl+V")
                .enabled(usable && clipboard::has_files()),
            MenuItem::separator(),
            MenuItem::new(REFRESH, "Refresh").shortcut("F5"),
            MenuItem::new(PROPERTIES, "Properties").shortcut("Alt+Enter"),
        ]
    }

    fn sort_menu(&self) -> Vec<MenuItem> {
        alloc::vec![
            MenuItem::new(SORT_NAME, "Sort by name"),
            MenuItem::new(SORT_KIND, "Sort by kind"),
            MenuItem::new(SORT_SIZE, "Sort by size"),
            MenuItem::new(SORT_MODIFIED, "Sort by date modified"),
        ]
    }

    fn place_menu(&self, index: usize) -> Vec<MenuItem> {
        alloc::vec![
            MenuItem::new(PLACE_OPEN + index as u16, "Open"),
            MenuItem::new(PLACE_WINDOW + index as u16, "Open in a new window"),
        ]
    }

    fn open_new_menu(&mut self) {
        let layout = self.layout();
        let items = alloc::vec![
            MenuItem::new(NEW_FOLDER, "Folder...").shortcut("Ctrl+Shift+N").icon(Icon::Folder),
            MenuItem::new(NEW_TEXT_FILE, "Text file...").icon(Icon::TextFile),
        ];
        self.popup(layout.new.x, layout.new.bottom() + 2, items);
        self.new_open = true;
    }

    fn command(&mut self, id: u16) {
        let place = |base: u16| Place::ALL.get(id.wrapping_sub(base) as usize).map(|place| place.path());
        match id {
            OPEN => self.open_selected(false),
            OPEN_WITH => self.open_selected(true),
            OPEN_WINDOW => {
                if let Some((_, target)) = self.chosen() {
                    self.open_window(&target);
                }
            }
            CUT => self.copy(true),
            COPY => self.copy(false),
            PASTE => self.paste(),
            RENAME => self.rename(),
            DELETE => self.delete(),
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
                if let Some(folder) = place(PLACE_OPEN) {
                    self.go_to(folder);
                } else if let Some(folder) = place(PLACE_WINDOW) {
                    self.open_window(folder);
                }
            }
        }
        self.stale = true;
    }

    // --- Keyboard and mouse --------------------------------------------------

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
        match key.key {
            Key::Up if alt => self.go_up(),
            Key::Left if alt => self.go_back(),
            Key::Enter if alt => self.properties(),
            _ if alt => {}
            Key::Up => self.model.move_selection(-1),
            Key::Down => self.model.move_selection(1),
            Key::PageUp => self.model.move_selection(-page),
            Key::PageDown => self.model.move_selection(page),
            Key::Home => self.model.select(Some(0)),
            Key::End => self.model.select(self.model.entries().len().checked_sub(1)),
            Key::Enter => self.open_selected(false),
            Key::Backspace => self.go_up(),
            Key::Delete => self.delete(),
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
            Key::Character('v') if ctrl => self.paste(),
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

    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8, extend: bool, new_closed: bool) {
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
            (MouseButton::Left, Target::Back | Target::Up | Target::Place(_) | Target::Header(_)) => {
                self.drag = Drag::Button(target);
                self.hover = target;
                self.stale = true;
            }
            (MouseButton::Left, Target::Scrollbar) => {
                self.drag = Drag::Scroll;
                if let Some(top) = self.scrollbar.press(x, y) {
                    self.model.scroll_to(top);
                }
                self.stale = true;
            }
            (MouseButton::Left, Target::Row(index)) => {
                self.model.select(Some(index));
                self.message.clear();
                self.stale = true;
                if clicks == 2 {
                    self.open_selected(false);
                }
            }
            (MouseButton::Left, Target::List) => {
                self.model.select(None);
                self.message.clear();
                self.stale = true;
            }
            (MouseButton::Right, Target::Row(index)) => {
                self.model.select(Some(index));
                if let Some(entry) = self.model.selected_entry().cloned() {
                    let items = self.entry_menu(&entry);
                    self.popup(x, y, items);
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
                    self.model.scroll_to(top);
                    self.stale = true;
                }
            }
            Drag::Search => {
                self.search.drag(x);
                self.stale = true;
            }
            Drag::Button(_) | Drag::Nothing => {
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
        let drag = core::mem::replace(&mut self.drag, Drag::Nothing);
        self.scrollbar.release();
        self.search.release();
        match drag {
            Drag::Nothing => return,
            Drag::Button(target) if self.target_at(x, y) == target => match target {
                Target::Back => self.go_back(),
                Target::Up => self.go_up(),
                Target::Place(index) => self.go_to(Place::ALL[index].path()),
                Target::Header(column) => self.model.sort_by(column),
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
            } => self.mouse_down(x, y, button, clicks, modifiers.shift, new_closed),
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
                let top = self.model.top();
                self.model.scroll(delta as isize * WHEEL_ROWS);
                self.stale |= self.model.top() != top;
            }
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
        }
        Flow::Go
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed. `open` is the folder to start with.
fn run(window: Rc<Window>, open: Option<String>) {
    let mut view = View::new(window, open.as_deref().unwrap_or(FIRST_FOLDER));
    loop {
        view.follow_disk();
        view.refresh();
        let Some(mut event) = view.window.next_event_timeout(WATCH_MS) else {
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
        println!("The File Explorer shows itself in a window, and the system has given it none.");
        return 1;
    };
    run(window, env::arguments().next().filter(|folder| !folder.is_empty()).map(String::from));
    0
}
