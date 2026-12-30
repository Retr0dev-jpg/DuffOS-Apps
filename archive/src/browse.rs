//! The window that shows what is in an archive, folder by folder, as the File
//! Explorer shows the disk.
//!
//! Nothing long is done here: unpacking and adding are the work of another start
//! of the program, with a window of its own ([`crate::job`]), so that one can go
//! on looking. Only the archive is read here, and a file that is opened is
//! unpacked: a double click shows a copy of it, which is there as long as this
//! window is ([`crate::opened`]).

use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use duffos_archive::names::Names;
use duffos_archive::{printable, safe_name};
use duffos_archive::volume::{Answer, Contents, Failure, Inside, Kind, Progress, Taken, Unpacking, Watch, unpack};
use duffos_explorer::{Column, Explorer, Files, words};
use duffos_sdk::drag::{self, Carried, Effect};
use duffos_sdk::files::{self as fs, FsError, Metadata, Timestamp, path};
use duffos_sdk::follow::Follower;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent, Modifiers};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look, Scrollbar, Touch, pick_file};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Plain, Said, said, shown, t, tf, tr, tr_name};
use duffos_sdk::programs::Content;
use duffos_sdk::{clipboard, env, test_line, time};
use files::{Disk, Kinds, Opening, act};

use crate::opened::Opened;
use crate::{console, work};

// --- Measures ----------------------------------------------------------------

const SMALL: i32 = icons::SMALL as i32;
const TOOLBAR: i32 = theme::TOOLBAR_HEIGHT;
/// Height of the headings of the columns, and of a line of the list.
const HEADER: i32 = 28;
const ROW: i32 = theme::ROW_HEIGHT;
/// Height of the bar with the buttons.
const BUTTONS: i32 = 48;
/// Blank space at the edges.
const EDGE: i32 = 12;
/// The least widths of the columns, and the blank space between two of them.
const SIZE_COLUMN: i32 = 84;
const DATE_COLUMN: i32 = 134;
const COLUMN_GAP: i32 = 18;
/// Narrower than this, the list has no column for the bytes in the archive, and
/// none for the date.
const PACKED_FROM: i32 = 560;
const DATE_FROM: i32 = 440;
/// Rows the wheel of the mouse goes by at a notch.
const WHEEL_ROWS: isize = 3;

/// How often it is looked whether somebody has changed the archive.
const WATCH_MS: u64 = 500;
/// So long nothing is said about how far the reading is: most archives are read
/// by then.
const SOON_MS: u64 = 200;
/// How often it is said after that.
const DRAW_MS: u64 = 60;

// --- What can be done --------------------------------------------------------

/// The items of the menus, and the buttons.
const OPEN: u16 = 1;
const EXTRACT_ALL: u16 = 2;
const EXTRACT: u16 = 3;
const ADD: u16 = 4;
const PASTE: u16 = 5;
const OPEN_ANOTHER: u16 = 6;
const NEW: u16 = 7;

/// Something in the window that the pointer can be over.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Nothing,
    Up,
    Header(Column),
    Row(usize),
    List,
    Scrollbar,
    Button(usize),
}

/// Where everything is.
struct Layout {
    up: Rect,
    way: Rect,
    header: Rect,
    list: Rect,
    /// Where the list ends at the right, and the scroll bar begins.
    right: i32,
    /// The right ends of the columns with numbers, and where that with the date
    /// begins. Without room for a column it is where the next one is.
    size_right: i32,
    packed_right: i32,
    date_x: i32,
    buttons: Rect,
    rows: usize,
}

/// What is shown while an archive is read, or a file of it is unpacked.
struct Waiting {
    heading: String,
    done: u64,
    total: u64,
}

struct View {
    window: Rc<Window>,
    size: (i32, i32),
    focused: bool,
    /// The archive that is shown, or is to be made.
    archive: Option<String>,
    contents: Option<Contents>,
    inside: Inside,
    model: Explorer,
    kinds: RefCell<Kinds>,
    /// Why the archive is not shown.
    why: Option<Failure>,
    /// The length and the time of the archive when it was read, and what says
    /// that they may be others by now.
    seen: Option<(u64, Option<Timestamp>)>,
    follower: Follower,
    now: Timestamp,
    waiting: Option<Waiting>,
    /// The button the keyboard is on, if it is not on the list.
    on_button: Option<usize>,
    hover: Target,
    pressed: Option<Target>,
    scrollbar: Scrollbar,
    /// Files are carried over the window, and would be added.
    takes: bool,
    message: Option<Said>,
    /// The copies that were opened, and what says that somebody may have changed one of them, or
    /// may have saved something beside them.
    opened: Opened,
    copies: Follower,
    stale: bool,
    title: String,
    /// What the tests were told last.
    told: String,
    told_list: String,
}

impl View {
    fn new(window: Rc<Window>) -> Self {
        let (width, height) = window.size();
        let mut inside = Inside::default();
        let model = Explorer::new(path::ROOT, 1, &mut inside);
        Self {
            window,
            size: (width as i32, height as i32),
            focused: true,
            archive: None,
            contents: None,
            inside,
            model,
            kinds: RefCell::default(),
            why: None,
            seen: None,
            follower: Follower::new(),
            now: fs::clock(),
            waiting: None,
            on_button: None,
            hover: Target::Nothing,
            pressed: None,
            scrollbar: Scrollbar::new(true),
            takes: false,
            message: None,
            opened: Opened::new(),
            copies: Follower::new(),
            stale: true,
            title: String::new(),
            told: String::new(),
            told_list: String::new(),
        }
    }

    /// The name of the archive.
    fn name(&self) -> &str {
        self.archive.as_deref().and_then(path::file_name).unwrap_or_default()
    }

    /// The folder of the archive that is shown, as it is called in there.
    fn folder(&self) -> &str {
        self.model.folder().trim_start_matches('/')
    }

    /// The buttons: what each does, its words, and whether it can be done.
    fn buttons(&self) -> Vec<(u16, &'static str, bool)> {
        if self.archive.is_none() {
            return Vec::from([(OPEN_ANOTHER, tr("Open..."), true), (NEW, tr("New..."), true)]);
        }
        Vec::from([
            (EXTRACT_ALL, tr("Extract all..."), self.can(EXTRACT_ALL)),
            (EXTRACT, tr("Extract..."), self.can(EXTRACT)),
            (ADD, tr("Add..."), self.can(ADD)),
        ])
    }

    fn can(&self, command: u16) -> bool {
        match command {
            EXTRACT_ALL => self.contents.as_ref().is_some_and(|contents| !contents.entries.is_empty()),
            EXTRACT => !self.model.chosen().is_empty(),
            // A gzip has its one file. An archive that is not there yet is made
            // when something is added to it.
            ADD => {
                let is_one_file = Kind::of(self.name()) == Some(Kind::Gz);
                self.archive.is_some() && self.why.is_none() && !(is_one_file && self.contents.is_some())
            }
            PASTE => self.can(ADD) && clipboard::files().is_some(),
            _ => true,
        }
    }

    // --- Where everything is ----------------------------------------------------

    fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let up = Rect::new(8, (TOOLBAR - theme::CONTROL_HEIGHT) / 2, theme::CONTROL_HEIGHT, theme::CONTROL_HEIGHT);
        let way = Rect::new(up.right() + EDGE, 0, (width - up.right() - 2 * EDGE).max(0), TOOLBAR);
        let buttons = Rect::new(0, height - BUTTONS, width, BUTTONS);
        let header = Rect::new(0, TOOLBAR, width, HEADER);
        let list = Rect::new(0, header.bottom(), width, (buttons.y - header.bottom()).max(0));
        let right = width - theme::SCROLLBAR;
        // As wide as the headings are in this language.
        let column = |least: i32, heading: &'static str| least.max(font::text_width(tr(heading)) + SMALL) + COLUMN_GAP;
        let date_x = if width < DATE_FROM { right } else { right - column(DATE_COLUMN, CHANGED) };
        let packed_right = date_x - COLUMN_GAP;
        let size_right = if width < PACKED_FROM { packed_right } else { packed_right - column(SIZE_COLUMN, PACKED) };
        Layout {
            up,
            way,
            header,
            list,
            right,
            size_right,
            packed_right,
            date_x,
            buttons,
            rows: (list.h / ROW).max(1) as usize,
        }
    }

    fn button_rects(&self, layout: &Layout) -> Vec<Rect> {
        let labels: Vec<&str> = self.buttons().into_iter().map(|(_, label, _)| label).collect();
        let y = layout.buttons.y + (BUTTONS - theme::CONTROL_HEIGHT) / 2;
        widgets::button_rects(&labels, layout.buttons.right() - EDGE, y)
    }

    fn row_rect(&self, layout: &Layout, row: usize) -> Rect {
        Rect::new(layout.list.x, layout.list.y + row as i32 * ROW, layout.right - layout.list.x, ROW)
    }

    /// Where the heading of a column is that the list can be ordered by.
    fn header_rect(&self, layout: &Layout, column: Column) -> Rect {
        let size_x = layout.size_right - SIZE_COLUMN;
        let (from, to) = match column {
            Column::Name => (0, size_x),
            Column::Size => (size_x, layout.size_right + COLUMN_GAP / 2),
            Column::Modified => (layout.date_x, layout.right),
            Column::Kind => (0, 0),
        };
        Rect::new(from, layout.header.y, (to - from).max(0), HEADER - 1)
    }

    fn target_at(&self, x: i32, y: i32) -> Target {
        let layout = self.layout();
        if layout.up.contains(x, y) {
            return Target::Up;
        }
        if let Some(index) = self.button_rects(&layout).iter().position(|rect| rect.contains(x, y)) {
            return Target::Button(index);
        }
        if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
            return Target::Scrollbar;
        }
        if let Some((column, _)) = COLUMNS.iter().find(|(column, _)| self.header_rect(&layout, *column).contains(x, y)) {
            return Target::Header(*column);
        }
        if !layout.list.contains(x, y) {
            return Target::Nothing;
        }
        let row = ((y - layout.list.y) / ROW) as usize;
        let index = self.model.top() + row;
        if row < layout.rows && index < self.model.entries().len() && x < layout.right { Target::Row(index) } else { Target::List }
    }

    // --- Drawing --------------------------------------------------------------

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let layout = self.layout();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        self.paint_toolbar(&mut painter, &layout);
        match &self.waiting {
            Some(waiting) => paint_waiting(&mut painter, &layout, waiting),
            None => self.paint_list(&mut painter, &layout),
        }
        self.paint_buttons(&mut painter, &layout);
    }

    fn paint_toolbar(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(Rect::new(0, TOOLBAR - 1, self.size.0, 1), theme::DIVIDER);
        let touch = Touch::new(self.hover == Target::Up, self.pressed == Some(Target::Up));
        widgets::icon_button(painter, layout.up, Icon::Up, touch.disabled(self.folder().is_empty()));
        painter.icon(Icon::Archive, icons::SMALL, layout.way.x, (TOOLBAR - SMALL) / 2, theme::TEXT);
        // The archive, and the way to the folder in it.
        let mut x = layout.way.x + SMALL + 8;
        let y = text_y(layout.way);
        let name = if self.archive.is_some() { self.name() } else { tr("No archive") };
        let inner = self.folder();
        let steps: Vec<&str> = core::iter::once(name).chain(inner.split('/').filter(|step| !step.is_empty())).collect();
        for (index, step) in steps.iter().enumerate() {
            if index > 0 {
                painter.icon(Icon::ChevronRight, icons::SMALL, x + 4, (TOOLBAR - SMALL) / 2, theme::TEXT_FAINT);
                x += SMALL + 8;
            }
            let room = layout.way.right() - x;
            if room < 3 * CELL_W as i32 {
                break;
            }
            let (color, weight) = if index + 1 == steps.len() { (theme::TEXT, Weight::Bold) } else { (theme::TEXT_MUTED, Weight::Regular) };
            painter.text_fitted(x, y, step, room, color, weight);
            x += font::text_width(step);
        }
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let entries = self.model.entries();
        let name_x = layout.list.x + EDGE + SMALL + 8;
        for row in 0..layout.rows {
            let index = self.model.top() + row;
            let Some(entry) = entries.get(index) else { break };
            let area = self.row_rect(layout, row);
            if area.bottom() > layout.list.bottom() {
                break;
            }
            let band = Rect::new(area.x + 4, area.y + 1, area.w - 8, area.h - 2);
            let active = self.focused && self.on_button.is_none();
            let fill = if self.model.is_chosen(index) {
                Some(if active { theme::SELECTION } else { theme::HOVER_CHROME })
            } else if self.hover == Target::Row(index) {
                Some(theme::HOVER)
            } else {
                None
            };
            let marked = active && self.model.mark() == Some(index) && self.model.selected() != Some(index);
            match (fill, marked) {
                (color, true) => painter.panel(band, theme::RADIUS_CONTROL, color.unwrap_or(theme::SURFACE), theme::ACCENT_MARK),
                (Some(color), false) => painter.round(band, theme::RADIUS_CONTROL, color),
                (None, false) => {}
            }
            let icon = self.icon_of(entry);
            painter.icon(icon, icons::SMALL, area.x + EDGE, area.y + (area.h - SMALL) / 2, theme::TEXT);
            let y = text_y(area);
            let room = layout.size_right - SIZE_COLUMN - name_x;
            painter.text_fitted(name_x, y, &printable(&entry.name), room, theme::TEXT, Weight::Regular);
            let mut number = |right: i32, bytes: u64| {
                let size = words::size(bytes);
                painter.text(right - font::text_width(&size), y, &size, theme::TEXT_MUTED);
            };
            if !entry.is_dir {
                number(layout.size_right, entry.size);
                if layout.packed_right > layout.size_right
                    && let Some(packed) = self.inside.packed(&path::join(self.model.folder(), &entry.name))
                {
                    number(layout.packed_right, packed);
                }
            }
            if layout.date_x < layout.right {
                let date = words::date(entry.modified, self.now);
                let room = layout.right - layout.date_x;
                painter.text_fitted(layout.date_x, y, &date, room, theme::TEXT_MUTED, Weight::Regular);
            }
        }
        if entries.is_empty() {
            let columns = ((layout.right - 2 * EDGE) / CELL_W as i32).max(1) as usize;
            for (index, line) in widgets::wrap(&self.why_empty(), columns).iter().enumerate() {
                painter.text(EDGE, layout.list.y + 12 + index as i32 * 20, line, theme::TEXT_MUTED);
            }
        }
        if self.takes {
            let around = Rect::new(2, layout.list.y + 1, layout.right - 4, layout.list.h - 2);
            painter.stroke(around, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        self.scrollbar.paint(painter, self.hover == Target::Scrollbar);
        self.paint_header(painter, layout);
    }

    fn paint_header(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.header, theme::SURFACE);
        painter.fill(Rect::new(0, layout.header.bottom() - 1, layout.header.w, 1), theme::DIVIDER);
        let sorting = self.model.sorting();
        for (column, heading) in COLUMNS {
            let area = self.header_rect(layout, column);
            if area.w == 0 {
                continue;
            }
            let target = Target::Header(column);
            if self.hover == target {
                painter.fill(area, if self.pressed == Some(target) { theme::PRESSED } else { theme::HOVER });
            }
            let label = tr(heading);
            let sorted = sorting.column == column;
            let color = if sorted { theme::TEXT } else { theme::TEXT_MUTED };
            let width = font::text_width(label);
            // The sizes are in a line at their right ends, and so is their
            // heading.
            let x = match column {
                Column::Size => layout.size_right - width,
                Column::Name => EDGE,
                Column::Kind | Column::Modified => area.x,
            };
            painter.text(x, text_y(area), label, color);
            if sorted {
                let arrow = if sorting.ascending { Icon::ChevronUp } else { Icon::ChevronDown };
                let arrow_x = if column == Column::Size { x - SMALL - 2 } else { x + width + 4 };
                painter.icon(arrow, icons::SMALL, arrow_x, area.y + (area.h - SMALL) / 2, theme::TEXT_MUTED);
            }
        }
        if layout.packed_right > layout.size_right {
            let label = tr(PACKED);
            let area = Rect::new(0, layout.header.y, layout.header.w, HEADER - 1);
            painter.text(layout.packed_right - font::text_width(label), text_y(area), label, theme::TEXT_MUTED);
        }
    }

    fn paint_buttons(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.buttons, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, layout.buttons.y, layout.buttons.w, 1), theme::DIVIDER);
        let rects = self.button_rects(layout);
        for (index, (_, label, can)) in self.buttons().into_iter().enumerate() {
            let target = Target::Button(index);
            let touch = Touch::new(self.hover == target, self.pressed == Some(target))
                .focused(self.focused && self.on_button == Some(index))
                .disabled(!can);
            widgets::button(painter, rects[index], label, if index == 0 { Look::Primary } else { Look::Plain }, touch);
        }
        let status = shown(&self.status()).to_string();
        let room = rects.first().map_or(layout.buttons.w, |first| first.x) - 2 * EDGE;
        painter.text_fitted(EDGE, text_y(layout.buttons), &status, room, theme::TEXT_MUTED, Weight::Regular);
    }

    /// The picture of a thing in the archive. A program could only say which it
    /// has if it were unpacked, so all of them have the same.
    fn icon_of(&self, entry: &Metadata) -> Icon {
        if entry.is_dir { Icon::Folder } else { self.kinds.borrow_mut().of(&entry.name).icon }
    }

    fn status(&self) -> Said {
        match &self.message {
            Some(message) => message.clone(),
            None => self.model.status(),
        }
    }

    /// Why the list has nothing in it.
    fn why_empty(&self) -> String {
        match (&self.archive, &self.why) {
            (None, _) => String::from(tr("Open an archive to see what is in it, or make a new one.")),
            (Some(archive), Some(why)) => console::cannot_be_opened(&act::said_path(archive), why),
            (Some(_), None) if self.contents.is_none() => {
                String::from(tr("This archive is made when something is added to it. Drop files here, or press Add."))
            }
            (Some(_), None) if self.folder().is_empty() => String::from(tr("This archive is empty.")),
            (Some(_), None) => String::from(tr("This folder is empty.")),
        }
    }

    /// Brings the window up to date.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        let layout = self.layout();
        self.model.set_rows(layout.rows);
        self.scrollbar.set(
            Rect::new(layout.right, layout.list.y, theme::SCROLLBAR, layout.list.h),
            self.model.entries().len(),
            layout.rows,
            self.model.top(),
        );
        let title = match &self.archive {
            Some(_) => alloc::format!("{} - {}", self.name(), tr("Archive")),
            None => String::from(tr("Archive")),
        };
        if title != self.title {
            self.window.set_title(&title);
            self.title = title;
        }
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() && self.waiting.is_none() {
            self.tell_tests();
        }
    }

    /// Says what the window shows, for the tests.
    fn tell_tests(&mut self) {
        let archive = self.archive.as_deref().unwrap_or("nothing");
        let what = match (&self.why, &self.contents) {
            (Some(why), _) => alloc::format!("cannot be opened ({why})"),
            (None, None) => String::from("not there yet"),
            (None, Some(_)) => self.status().to_string(),
        };
        let told = alloc::format!("{archive}, {}: {what}, selected {}", self.model.folder(), self.model.told_selection());
        if told != self.told {
            test_line!("archive", "{told}");
            self.told = told;
        }
        let names: Vec<&str> = self.model.entries().iter().take(12).map(|entry| entry.name.as_str()).collect();
        let list = names.join(", ");
        if list != self.told_list {
            test_line!("archive", "shows: {list}");
            self.told_list = list;
        }
    }

    // --- The archive ---------------------------------------------------------------

    /// Has something done that takes a while, and shows how far it is.
    fn wait_for<R>(&mut self, heading: String, work: impl FnOnce(&mut dyn Watch) -> R) -> R {
        self.waiting = Some(Waiting { heading, done: 0, total: 0 });
        let begun = time::uptime_ms();
        let mut waiter = Waiter { view: self, begun, drawn: 0, kept: Vec::new(), stopped: false };
        let result = work(&mut waiter);
        let kept = core::mem::take(&mut waiter.kept);
        for event in kept.into_iter().rev() {
            self.window.unread(event);
        }
        self.waiting = None;
        self.stale = true;
        result
    }

    /// What the volume says about the archive.
    fn look(&mut self) -> Option<(u64, Option<Timestamp>)> {
        let archive = self.archive.as_deref()?;
        self.follower.look_at([archive]);
        let found = fs::metadata(archive).inspect_err(|error| self.follower.was_refused(*error)).ok()?;
        Some((found.size, found.modified))
    }

    /// Shows an archive.
    fn open(&mut self, archive: String) {
        self.archive = Some(archive);
        self.contents = None;
        self.message = None;
        self.model = Explorer::new(path::ROOT, 1, &mut Inside::default());
        self.read();
    }

    /// Reads the archive, and shows the folder of it that was shown, if there
    /// still is one.
    fn read(&mut self) {
        let Some(archive) = self.archive.clone() else { return };
        self.seen = self.look();
        let heading = tf!("Opening {name}...", name = self.name());
        let read = self.wait_for(heading, |watch| Contents::read(&mut Disk, &archive, time::zone(), watch));
        // One that is not there yet is made when something is added to it.
        let new = matches!(read, Err(Failure::Disk(FsError::NotFound))) && self.contents.is_none() && Kind::of(&archive).is_some();
        (self.contents, self.why) = match read {
            Ok(contents) => (Some(contents), None),
            Err(_) if new => (None, None),
            Err(why) => (None, Some(why)),
        };
        self.inside = self.contents.as_ref().map(Inside::new).unwrap_or_default();
        let sorting = self.model.sorting();
        let mut folder = String::from(self.model.folder());
        if self.inside.list(&folder).is_err() {
            folder = String::from(path::ROOT);
        }
        self.model = Explorer::new(&folder, 1, &mut self.inside);
        self.model.set_sorting(sorting);
        if let Some(contents) = &self.contents {
            // There is not much room beside the buttons.
            self.message = match (contents.refused(), contents.left_out) {
                (0, 0) => None,
                (0, links) => Some(said!("Links not listed: {count}", count = Plain(links))),
                (names, _) => Some(said!("Unusable names: {count}", count = Plain(names))),
            };
        }
        self.stale = true;
    }

    /// Says that there is something to be lost if a copy was changed: it goes with the window.
    fn follow_copies(&mut self) {
        if self.copies.has_news() {
            self.copies.look_at([]);
            let copies = &mut self.copies;
            let own = self.opened.own_and_follow(&mut Disk, &mut |folder| copies.and_at(folder));
            self.window.set_unsaved(!own.is_empty());
        }
    }

    /// Whether the window may close, and the copies with it. Asks if one of them was changed, or
    /// something was saved beside them.
    fn may_close(&mut self) -> bool {
        let own = self.opened.own(&mut Disk);
        let text = match (&own.changed[..], &own.added[..]) {
            ([], []) => return true,
            ([name], []) => tf!("You have changed the copy of {name}. It is deleted with this window, and the archive has {name} as it was.", name = name),
            ([], [name]) => tf!("You have saved {name} beside what you have opened here. It is deleted with this window, and is not in the archive.", name = name),
            (changed, added) => tf!("You have changed or saved {count} files where the copies are. They are deleted with this window, and the archive has nothing of that.", count = changed.len() + added.len()),
        };
        self.window.close_prompting();
        let dialog = Dialog::confirm(tr("Delete what you have changed?"), &text, &[tr("Delete"), tr("Cancel")]);
        self.ask(dialog.careful().for_closing()).is_some()
    }

    /// Reads the archive again if somebody has changed it.
    fn follow(&mut self) {
        if self.archive.is_none() || !self.follower.has_news() {
            return;
        }
        // Its disk may be gone. What is in the archive is known all the same, and it is read
        // again as soon as the disk is back.
        if self.contents.is_some()
            && let Some(words) = self.archive.as_deref().and_then(act::what_became_of_disk)
        {
            self.follower.look_at(self.archive.as_deref());
            self.seen = None;
            self.message = Some(words);
            self.stale = true;
            return;
        }
        let before = self.seen;
        if self.look() != before {
            self.read();
        }
    }

    // --- Questions ----------------------------------------------------------------

    /// The window is the program's own again after something was asked in it.
    fn asked(&mut self) {
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        (self.hover, self.pressed) = (Target::Nothing, None);
        self.scrollbar.release();
        self.stale = true;
    }

    fn ask(&mut self, mut dialog: Dialog) -> Option<String> {
        let window = self.window.clone();
        let chosen = dialog.run(&window, &mut |canvas| self.paint(canvas));
        self.asked();
        (chosen == 0).then(|| dialog.value())
    }

    fn tell(&mut self, title: &str, text: &str) {
        self.ask(Dialog::message(title, text).warning());
    }

    fn pick(&mut self, save: bool, name: &str) -> Option<String> {
        let folder = self.archive.as_deref().map_or("/Home", path::parent).to_string();
        let window = self.window.clone();
        let picked = pick_file(&window, &mut |canvas| self.paint(canvas), save, &folder, name);
        self.asked();
        picked
    }

    // --- What the user does ---------------------------------------------------------

    fn command(&mut self, command: u16) {
        if !self.can(command) {
            return;
        }
        match command {
            OPEN => self.open_chosen(),
            EXTRACT_ALL => self.extract(true),
            EXTRACT => self.extract(false),
            ADD => {
                if let Some(file) = self.pick(false, "") {
                    self.add(&[file]);
                }
            }
            PASTE => {
                if let Some((files, _)) = clipboard::files() {
                    self.add(&files);
                }
            }
            OPEN_ANOTHER => {
                if let Some(archive) = self.pick(false, "") {
                    self.open(archive);
                }
            }
            NEW => {
                if let Some(archive) = self.pick(true, &alloc::format!("{}.zip", tr("Archive"))) {
                    self.open(duffos_archive::words::with_ending(archive));
                }
            }
            _ => {}
        }
    }

    /// Starts the program once more, for work with this archive. `names` are
    /// what it is about.
    fn start(&mut self, option: &str, into: Option<&str>, names: &[String]) {
        let Some(archive) = self.archive.clone() else { return };
        // Seen from the top if it is about all of it, whatever is shown.
        let folder = if names.is_empty() { "" } else { self.folder() };
        let front: &[&str] = if folder.is_empty() { &[option] } else { &[option, "-f", folder] };
        if let Err(why) = files::archive::start(front, &archive, into, names) {
            self.tell(tr("Archive"), &tf!("{name} was not started: {why}.", name = tr("Archive"), why = why));
        }
    }

    /// Asks where to, and has all of it unpacked or what is chosen.
    fn extract(&mut self, all: bool) {
        let Some(archive) = self.archive.clone() else { return };
        let here = path::parent(&archive);
        let offered = if all { path::join(here, Kind::stem(self.name())) } else { String::from(here) };
        let title = if all { tr("Extract all") } else { tr("Extract") };
        let dialog = Dialog::prompt(title, tr("Into which folder? It is made if it is not there."), &offered, tr("Extract"));
        let Some(typed) = self.ask(dialog) else { return };
        let into = path::normalize(here, typed.trim());
        let chosen = if all { Vec::new() } else { self.model.chosen_entries() };
        let names: Vec<String> = chosen.into_iter().map(|entry| entry.name.clone()).collect();
        self.start("-x", Some(&into), &names);
    }

    /// Has files and folders of the volume added to the folder that is shown.
    fn add(&mut self, things: &[String]) {
        self.message = None;
        self.start("-c", None, things);
    }

    fn go_up(&mut self) {
        self.model.go_up(&mut self.inside);
        self.message = None;
        self.stale = true;
    }

    /// Goes into the folder that is chosen, or opens the file.
    fn open_chosen(&mut self) {
        let Some(entry) = self.model.selected_entry().cloned() else { return };
        if entry.is_dir {
            let folder = path::join(self.model.folder(), &entry.name);
            self.model.go_to(&folder, &mut self.inside);
            self.message = None;
            self.stale = true;
            return;
        }
        // What would be started is looked at first, and so is what is put into
        // the system. A shortcut leads somewhere on the disk it came from.
        let content = self.kinds.borrow_mut().of(&entry.name).kind.content;
        if !matches!(content, Content::Any | Content::Text) {
            self.tell(tr("Extract it first"), &tf!("{name} is not opened out of an archive. Extract it, and open it then.", name = entry.name));
            return;
        }
        match self.copy_of(&entry) {
            Ok(copy) => self.open_copy(&entry, &copy),
            Err(Failure::Cancelled) => {}
            Err(why) => {
                let text = tf!("{name} could not be extracted: {why}.", name = entry.name, why = shown(&why));
                self.tell(tr("The file could not be opened"), &text);
            }
        }
    }

    /// Unpacks a file to where it is only for a while. Returns the path.
    fn copy_of(&mut self, entry: &Metadata) -> Result<String, Failure> {
        // It is called as a file here can be called.
        let name = Names::new().add(&entry.name, false)?;
        let into = self.opened.folder_for(&mut Disk, Kind::stem(self.name()), &safe_name(&entry.name)?)?;
        let heading = tf!("Opening {name}...", name = entry.name);
        let folder = String::from(self.folder());
        let Some(contents) = self.contents.take() else { return Err(Failure::Disk(FsError::NotFound)) };
        let chosen: Vec<usize> = contents.file_in(&folder, &entry.name).into_iter().collect();
        let result = fs::info().map_err(Failure::Disk).and_then(|volume| {
            self.wait_for(heading, |watch| {
                let unpacking = Unpacking {
                    contents: &contents,
                    chosen: Some(&chosen),
                    from: &folder,
                    into: &into,
                    volume: &volume,
                    zone: time::zone(),
                };
                let (mut done, end) = unpack(&mut Disk, &unpacking, watch);
                end.and_then(|()| done.failed.pop().map_or(Ok(()), |(_, why)| Err(why)))
            })
        });
        self.contents = Some(contents);
        let copy = path::join(&into, &name);
        // Also if it did not come to its end: its folder is to go as well.
        self.opened.note(&mut Disk, &copy);
        self.copies = Follower::new();
        result.map(|()| copy)
    }

    fn open_copy(&mut self, entry: &Metadata, copy: &str) {
        let opening = fs::metadata(copy).map(|found| files::opening_of(&mut self.kinds.borrow_mut(), copy, &found));
        let refused = tr("The file could not be opened");
        match opening {
            Ok(Ok(Opening::File { path: file, program: Some(program), .. })) => match files::launch(&program, Some(&file)) {
                Ok(title) => {
                    test_line!("archive", "opened {file} with {program}");
                    let program = duffos_sdk::lang::Name(title);
                    self.message = Some(said!("A copy of {name} is open in {program}.", name = Plain(&entry.name), program = program));
                    self.stale = true;
                }
                Err((title, why)) => {
                    self.tell(refused, &tf!("{name} could not be started: {why}.", name = tr_name(&title), why = why));
                }
            },
            Ok(Ok(_)) => {
                self.tell(refused, &tf!("No program is set for files like {name}. Extract it, and choose one in the File Explorer.", name = entry.name));
            }
            Ok(Err(refusal)) => self.tell(&refusal.title, &refusal.text),
            Err(error) => self.tell(refused, widgets::explain(error)),
        }
    }

    // --- Menus -----------------------------------------------------------------

    fn menu(&self) -> Vec<MenuItem> {
        let mut items = Vec::new();
        if self.model.selected().is_some() {
            items.push(MenuItem::new(OPEN, tr("Open")).shortcut("Enter"));
        }
        if self.can(EXTRACT) {
            items.push(MenuItem::new(EXTRACT, tr("Extract...")).shortcut("Ctrl+E"));
            items.push(MenuItem::separator());
        }
        if self.archive.is_some() {
            items.push(MenuItem::new(EXTRACT_ALL, tr("Extract all...")).enabled(self.can(EXTRACT_ALL)));
            items.push(MenuItem::new(ADD, tr("Add...")).shortcut("Ins").enabled(self.can(ADD)));
            items.push(MenuItem::new(PASTE, tr("Paste")).shortcut("Ctrl+V").enabled(self.can(PASTE)));
            items.push(MenuItem::separator());
        }
        items.push(MenuItem::new(OPEN_ANOTHER, tr("Open...")).shortcut("Ctrl+O"));
        items.push(MenuItem::new(NEW, tr("New...")).shortcut("Ctrl+N"));
        items
    }

    /// Opens the menu at the chosen entry, or where the list begins.
    fn menu_by_key(&mut self) {
        let layout = self.layout();
        let row = self.model.mark().and_then(|mark| mark.checked_sub(self.model.top())).filter(|&row| row < layout.rows);
        let y = row.map_or(layout.list.y + 8, |row| self.row_rect(&layout, row).bottom());
        self.window.popup_menu(EDGE + SMALL + 8, y, self.menu());
    }

    // --- Keys and the mouse ----------------------------------------------------------

    fn step(&mut self, delta: isize, held: Modifiers) {
        if held.shift {
            self.model.extend_selection(delta);
        } else if held.ctrl {
            self.model.move_mark(delta);
        } else {
            self.model.move_selection(delta);
        }
    }

    fn step_to(&mut self, index: Option<usize>, held: Modifiers) {
        match index {
            Some(index) if held.shift => self.model.extend_to(index),
            Some(index) if held.ctrl => self.model.mark_at(index),
            index => self.model.select(index),
        }
    }

    /// From the list to the buttons that can be pressed, and round again.
    fn tab(&mut self, back: bool) {
        let can: Vec<Option<usize>> =
            self.buttons().iter().enumerate().filter(|(_, (_, _, can))| *can).map(|(index, _)| Some(index)).collect();
        let stops: Vec<Option<usize>> = core::iter::once(None).chain(can).collect();
        let at = stops.iter().position(|stop| *stop == self.on_button).unwrap_or(0);
        self.on_button = stops[(at + if back { stops.len() - 1 } else { 1 }) % stops.len()];
    }

    fn key(&mut self, key: KeyEvent) {
        let held = key.modifiers;
        let ctrl = held.ctrl && !held.alt;
        self.stale = true;
        if let Some(index) = self.on_button {
            match key.key {
                Key::Tab => return self.tab(held.shift),
                Key::Left => return self.on_button = Some(index.saturating_sub(1)),
                Key::Right => return self.on_button = Some((index + 1).min(self.buttons().len() - 1)),
                Key::Enter | Key::Character(' ') => return self.command(self.buttons()[index].0),
                // Everything else is for the list.
                _ => self.on_button = None,
            }
        }
        let page = self.model.rows().saturating_sub(1).max(1) as isize;
        let last = self.model.entries().len().checked_sub(1);
        match key.key {
            Key::Up if held.alt => self.go_up(),
            _ if held.alt => {}
            Key::Up => self.step(-1, held),
            Key::Down => self.step(1, held),
            Key::PageUp => self.step(-page, held),
            Key::PageDown => self.step(page, held),
            Key::Home => self.step_to(last.map(|_| 0), held),
            Key::End => self.step_to(last, held),
            Key::Tab => self.tab(held.shift),
            Key::Enter => self.command(OPEN),
            Key::Backspace => self.go_up(),
            Key::Escape => self.model.select(None),
            Key::Insert => self.command(ADD),
            Key::Function(10) => self.menu_by_key(),
            Key::Character(' ') => self.model.toggle_mark(),
            Key::Character('a') if ctrl => self.model.select_all(),
            Key::Character('e') if ctrl => self.command(if self.can(EXTRACT) { EXTRACT } else { EXTRACT_ALL }),
            Key::Character('v') if ctrl => self.command(PASTE),
            Key::Character('o') if ctrl => self.command(OPEN_ANOTHER),
            Key::Character('n') if ctrl => self.command(NEW),
            _ => {}
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8, held: Modifiers) {
        let target = self.target_at(x, y);
        self.stale = true;
        match (button, target) {
            (MouseButton::Left, Target::Up | Target::Header(_) | Target::Button(_)) => {
                (self.hover, self.pressed) = (target, Some(target));
            }
            (MouseButton::Left, Target::Scrollbar) => {
                if let Some(top) = self.scrollbar.press(x, y) {
                    self.model.scroll_to(top);
                }
            }
            (MouseButton::Left, Target::Row(index)) => {
                self.on_button = None;
                self.message = None;
                if held.ctrl {
                    self.model.toggle(index);
                } else if held.shift {
                    self.model.extend_to(index);
                } else {
                    self.model.select(Some(index));
                    if clicks == 2 {
                        self.open_chosen();
                    }
                }
            }
            (MouseButton::Right, Target::Row(index)) => {
                if !self.model.is_chosen(index) {
                    self.model.select(Some(index));
                }
                self.window.popup_menu(x, y, self.menu());
            }
            (_, Target::List) => {
                self.on_button = None;
                self.model.select(None);
                if button == MouseButton::Right {
                    self.window.popup_menu(x, y, self.menu());
                }
            }
            _ => {}
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        self.scrollbar.release();
        let Some(pressed) = self.pressed.take() else { return };
        self.stale = true;
        if self.target_at(x, y) != pressed {
            return;
        }
        match pressed {
            Target::Up => self.go_up(),
            Target::Header(column) => self.model.sort_by(column),
            Target::Button(index) => self.command(self.buttons()[index].0),
            _ => {}
        }
    }

    /// The files that are carried over the window, if it takes them.
    fn carried(&self) -> Option<Vec<String>> {
        match drag::carried() {
            Some(Carried::Files(paths)) if self.can(ADD) => Some(paths),
            _ => None,
        }
    }

    /// Takes an event. `false` ends the program.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close => return false,
            WindowEvent::CloseRequest => {
                if self.may_close() {
                    return false;
                }
                self.window.close_declined();
            }
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.now = fs::clock();
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseDown { x, y, button, clicks, modifiers } => self.mouse_down(x, y, button, clicks, modifiers),
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => self.mouse_up(x, y),
            WindowEvent::MouseMove { x, y } => {
                if let Some(top) = self.scrollbar.drag(x, y) {
                    self.model.scroll_to(top);
                    self.stale = true;
                }
                let hover = self.target_at(x, y);
                self.stale |= hover != self.hover;
                self.hover = hover;
            }
            WindowEvent::MouseLeave => {
                self.hover = Target::Nothing;
                self.stale = true;
            }
            WindowEvent::Wheel { delta, .. } => {
                self.model.scroll(delta as isize * WHEEL_ROWS);
                self.stale = true;
            }
            WindowEvent::DragOver { .. } => {
                let takes = self.carried().is_some();
                self.window.answer_drop(if takes { Effect::Copy } else { Effect::Nothing });
                self.stale |= takes != self.takes;
                self.takes = takes;
            }
            WindowEvent::DragLeave => {
                self.takes = false;
                self.stale = true;
            }
            WindowEvent::Drop { .. } => {
                let carried = self.carried();
                self.takes = false;
                self.stale = true;
                if let Some(files) = carried {
                    self.add(&files);
                }
            }
            WindowEvent::Menu(Some(command)) => self.command(command),
            _ => {}
        }
        true
    }
}

/// What the column with the bytes in the archive is called.
const PACKED: &str = t!("Packed");

/// The columns the list can be ordered by, and what they are called.
const COLUMNS: [(Column, &str); 3] = [(Column::Name, t!("Name")), (Column::Size, t!("Size")), (Column::Modified, CHANGED)];
const CHANGED: &str = t!("Changed");

fn paint_waiting(painter: &mut Painter<'_, '_>, layout: &Layout, waiting: &Waiting) {
    let room = layout.list.w - 2 * EDGE;
    let y = layout.header.y + 16;
    painter.text_fitted(EDGE, y, &waiting.heading, room, theme::TEXT, Weight::Regular);
    let bar = Rect::new(EDGE, y + 26, room, 8);
    painter.round(bar, 4, theme::DIVIDER);
    let filled = (bar.w as u128 * u128::from(waiting.done.min(waiting.total))).checked_div(waiting.total.into()).unwrap_or(0) as i32;
    if filled > 0 {
        painter.round(Rect::new(bar.x, bar.y, filled.max(8), 8), 4, theme::ACCENT_MARK);
    }
    painter.text_fitted(EDGE, bar.bottom() + 10, tr("Escape stops it."), room, theme::TEXT_MUTED, Weight::Regular);
}

/// Shows how far something is that the window waits for.
struct Waiter<'a> {
    view: &'a mut View,
    begun: u64,
    drawn: u64,
    /// What the window has to know about afterwards.
    kept: Vec<WindowEvent>,
    stopped: bool,
}

impl Watch for Waiter<'_> {
    fn go_on(&mut self, progress: Progress<'_>) -> bool {
        while let Some(event) = self.view.window.poll_event() {
            match event {
                WindowEvent::Close | WindowEvent::CloseRequest => {
                    self.kept.push(event);
                    self.stopped = true;
                }
                WindowEvent::Key(KeyEvent { key: Key::Escape, pressed: true, .. }) => self.stopped = true,
                WindowEvent::Resized | WindowEvent::Focus(_) => {
                    let (width, height) = self.view.window.size();
                    self.view.size = (width as i32, height as i32);
                    self.kept.push(event);
                    self.drawn = 0;
                }
                _ => {}
            }
        }
        let now = time::uptime_ms();
        if now - self.begun >= SOON_MS && now - self.drawn >= DRAW_MS {
            self.drawn = now;
            if let Some(waiting) = &mut self.view.waiting {
                (waiting.done, waiting.total) = (progress.done, progress.total);
            }
            self.view.stale = true;
            self.view.refresh();
        }
        !self.stopped
    }

    /// Only a copy that is needed for a while is written here: over the one that
    /// was there before.
    fn taken(&mut self, _: Taken<'_>) -> Answer {
        Answer::Replace
    }

    /// The name of such a copy has its accents on the letters, whatever the archive has.
    fn looks_the_same(&mut self, _: Taken<'_>) -> Answer {
        Answer::Replace
    }
}

/// Shows the window until it is closed.
pub fn run(window: Rc<Window>, archive: Option<String>) {
    let mut view = View::new(window);
    match archive {
        Some(archive) => view.open(work::found(&archive)),
        None => view.stale = true,
    }
    loop {
        view.follow();
        view.follow_copies();
        view.refresh();
        let Some(mut event) = view.window.next_event_timeout(WATCH_MS) else { continue };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if !view.handle(event) {
                return;
            }
            match view.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}
