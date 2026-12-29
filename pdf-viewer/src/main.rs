//! PDF Viewer: shows PDF documents, finds words in them, and prints them.
//!
//! ```text
//! PageUp, PageDown  a window further         Ctrl+F, F3, Shift+F3   find, the next, the one before
//! Home, End         the first, the last page Ctrl+C, Ctrl+A         copy what is marked, mark the page
//! arrows            a little further         Ctrl+G                 go to a page
//! +, -, 0           larger, smaller, 100 %   Alt+Left               back to where a link was
//! F, W              fit width, whole page    Ctrl+O, Ctrl+P         open, print
//! O                 the outline              F10                    the menu
//! ```
//!
//! A page can take seconds to be drawn, and one of a damaged document for ever; or it grows
//! without end when it is unpacked. So all that has to do with what is in a document happens
//! in a thread, `desk.rs`, which can end without the window. The window says what it wants to
//! see, shows what there is of it, and never waits, not even to be closed.
//!
//! All that can be tested without a window is in the crate `pdf`: the pages themselves, their
//! text, the outline and the links, and where each page is in a zoom. `paint.rs` draws the
//! window, `printing.rs` prints, and `licences.rs` shows the licences of what others have
//! written.

#![no_std]
#![no_main]

extern crate alloc;

mod desk;
mod document;
mod find;
mod licences;
mod mouse;
mod paint;
mod printing;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_explorer::words;
use duffos_sdk::drag::Effect;
use duffos_sdk::files::{self as fs, FsError, path};
use duffos_sdk::gui::canvas::Canvas;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::widgets::{self, Dialog, Edited, PrintPanel, Scrollbar, TextField};
use duffos_sdk::gui::window::{self, MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{t, tf, tr};
use duffos_sdk::print::Unfinished;
use duffos_sdk::{clipboard, env, mem as memory, println, process, test_line, time};
use pdf::{GAP, Sheet, Strip, Target, Way, next_zoom};

use desk::{Desk, Fault, Job, Password, Search, Source, Told, Wanted, Why};
use document::{Document, Fit, Kept};
use find::Find;
use licences::Licences;
use paint::Areas;

duffos_sdk::program! {
    main: main,
    id: "pdf",
    name: "PDF Viewer",
    version: env!("CARGO_PKG_VERSION"),
    window: "1000x760",
    window_min: "460x320",
    icon: "pdf-file",
    opens: "pdf",
    // It asks for the password of a document, so nothing of it is in memory together with a copy
    // that somebody else has started.
    share: "no",
    about: "Shows PDF documents, finds words in them and prints them.",
}

/// Where the first document is looked for.
const FOLDER: &str = "/Home/Documents";

/// So long nothing is said about something that takes time: most of it is there by then.
const SOON_MS: u64 = 300;
/// So long after the last key what was typed is looked for.
const TYPED_MS: u64 = 300;
/// While the mouse is held above or below the pages they move on so often.
const DRAG_MS: u64 = 50;
/// How far an arrow key and a step of the wheel move the pages.
const STEP: i32 = 60;
/// Moving on by a window leaves so much of what was there.
const OVERLAP: i32 = 40;
/// A document may end so many threads. Then there is nothing in it worth another one.
const MOST_ENDS: u32 = 20;

// --- What can be done ----------------------------------------------------------------

/// The items of the menu, and the buttons.
const OPEN: u16 = 1;
const PREVIOUS: u16 = 2;
const NEXT: u16 = 3;
const SMALLER: u16 = 4;
const FIT_WIDTH: u16 = 5;
const LARGER: u16 = 6;
const OUTLINE: u16 = 7;
const FIND: u16 = 8;
const PRINT: u16 = 9;
const WHOLE_PAGE: u16 = 10;
const OWN_SIZE: u16 = 11;
const COPY: u16 = 12;
const MARK_PAGE: u16 = 13;
const BACK: u16 = 14;
const LICENCES: u16 = 15;
const ZOOMS: u16 = 16;
const FIND_PREVIOUS: u16 = 17;
const FIND_NEXT: u16 = 18;
const FIND_CLOSE: u16 = 19;
/// This and a number of percent is that zoom.
const ZOOM: u16 = 1000;

/// What the bar at the bottom has, in groups: what each button does, its picture, and what is
/// said about it while the pointer is over it.
const BUTTONS: [&[(u16, Icon, &str)]; 2] = [
    &[(PREVIOUS, Icon::ChevronUp, t!("Previous page (Ctrl+PageUp)")), (NEXT, Icon::ChevronDown, t!("Next page (Ctrl+PageDown)"))],
    &[
        (SMALLER, Icon::ZoomOut, t!("Smaller (-)")),
        (FIT_WIDTH, Icon::Fit, t!("Fit width (F)")),
        (LARGER, Icon::ZoomIn, t!("Larger (+)")),
    ],
];
/// The buttons at the right of the line at the top.
const TOOLS: [(u16, Icon, &str); 3] = [
    (OPEN, Icon::FolderOutline, t!("Open (Ctrl+O)")),
    (FIND, Icon::Search, t!("Find (Ctrl+F)")),
    (PRINT, Icon::Printer, t!("Print (Ctrl+P)")),
];
/// Those of the bar for finding words.
const FINDING: [(u16, Icon, &str); 3] = [
    (FIND_PREVIOUS, Icon::ChevronUp, t!("Previous (Shift+F3)")),
    (FIND_NEXT, Icon::ChevronDown, t!("Next (F3)")),
    (FIND_CLOSE, Icon::Close, t!("Close (Esc)")),
];
/// The zooms to choose from, in percent.
const PERCENTS: [u16; 7] = [50, 75, 100, 125, 150, 200, 400];

/// What the field for finding words says while it is empty.
const FIND_HINT: &str = t!("Find");

/// Something in the window that the pointer can be over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Spotted {
    Nothing,
    /// Where the pages are, or could be.
    Pages,
    Button(u16),
    PageField,
    FindField,
    /// A line of the outline.
    Heading(usize),
    Down,
    Across,
    Side,
}

/// What the mouse does while its button is held.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Nothing,
    Button(u16),
    Down,
    Across,
    Side,
    /// Marks text.
    Marking,
    /// Moves a page without text. The pointer was there last.
    Moving(i32, i32),
    Field,
}

/// Where the keyboard is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Pages,
    PageField,
    Find,
    Side,
}

struct Viewer {
    window: Rc<Window>,
    size: (i32, i32),
    areas: Areas,
    /// The document that is in the window, or is being opened, or could not be.
    source: Option<Source>,
    desk: Option<Arc<Desk>>,
    /// The number of that desk, which the events have.
    number: u64,
    document: Option<Document>,
    /// Why there is none, in words for the user.
    wrong: Option<String>,
    /// How many threads this document has ended.
    ends: u32,
    /// Since when somebody waits for what is not there, and whether it was said.
    waits: Option<(u64, bool)>,
    find: Option<Find>,
    searches: u32,
    page_field: TextField,
    has_side: bool,
    /// The first line of the outline that is seen, and the one the keyboard is on.
    first: usize,
    line: usize,
    focus: Focus,
    down: Scrollbar,
    across: Scrollbar,
    side: Scrollbar,
    hover: Spotted,
    held: Held,
    /// Where the pointer is, and the link that is there.
    pointer: (i32, i32),
    link: Option<Way>,
    /// The link that the mouse went down on.
    pressed: Option<Way>,
    /// Whether what is carried over the window would be opened.
    takes: Option<bool>,
    message: Option<String>,
    licences: Option<Licences>,
    stale: bool,
    ended: bool,
    /// What the tests were told last.
    told: String,
}

impl Viewer {
    fn new(window: Rc<Window>) -> Self {
        let mut viewer = Self {
            window,
            size: (0, 0),
            areas: Areas::default(),
            source: None,
            desk: None,
            number: 0,
            document: None,
            wrong: None,
            ends: 0,
            waits: None,
            find: None,
            searches: 0,
            page_field: TextField::new(""),
            has_side: false,
            first: 0,
            line: 0,
            focus: Focus::Pages,
            down: Scrollbar::new(true),
            across: Scrollbar::new(false),
            side: Scrollbar::new(true),
            hover: Spotted::Nothing,
            held: Held::Nothing,
            pointer: (0, 0),
            link: None,
            pressed: None,
            takes: None,
            message: None,
            licences: None,
            stale: true,
            ended: false,
            told: String::new(),
        };
        viewer.resized();
        viewer
    }

    /// The name of the file.
    fn name(&self) -> &str {
        self.source.as_ref().and_then(|source| path::file_name(&source.path)).unwrap_or_default()
    }

    fn can(&self, command: u16) -> bool {
        let Some(document) = &self.document else { return matches!(command, OPEN | LICENCES) };
        let room = self.areas.room;
        match command {
            PREVIOUS => document.top > 0,
            NEXT => document.top < document.layout.height - i64::from(room.h),
            SMALLER => next_zoom(document.zoom, false) < document.zoom,
            LARGER => next_zoom(document.zoom, true) > document.zoom,
            COPY => !document.marked_pages().all(|page| document.marked_on(page).is_empty()),
            BACK => !document.trail.is_empty(),
            OUTLINE => document.outline.as_ref().is_some_and(|outline| !outline.is_empty()),
            FIND_NEXT | FIND_PREVIOUS => self.find.as_ref().is_some_and(|find| !find.hits.is_empty()),
            _ => true,
        }
    }

    // --- Documents ----------------------------------------------------------------------

    /// Shows another document.
    fn open(&mut self, file: String) {
        let info = memory::info();
        if (self.wrong.is_some() || self.ends > 0) && info.used > info.limit / 2 {
            // What the threads of the document before had when they ended is lost to this
            // program. Another one begins with all there is.
            if let Ok(Some(_)) = process::spawn_detached(env::path(), &[&file]) {
                test_line!("pdf", "{file} goes to a program of its own");
                self.ended = true;
                return;
            }
        }
        self.close();
        // As the folder calls it, whatever letters it was asked for in.
        let found = fs::metadata(&file).ok();
        let file = found.map_or(file.clone(), |found| path::join(path::parent(&file), &found.name));
        self.window.set_title(&format!("{} - {}", path::file_name(&file).unwrap_or(&file), tr("PDF Viewer")));
        self.source = Some(Source { path: file, file: None, password: None });
        self.start();
    }

    /// Lets go of the document.
    fn close(&mut self) {
        if let Some(desk) = self.desk.take() {
            desk.close();
        }
        (self.document, self.wrong, self.find, self.message) = (None, None, None, None);
        (self.link, self.pressed, self.held) = (None, None, Held::Nothing);
        (self.has_side, self.first, self.line, self.ends) = (false, 0, 0, 0);
        self.focus = Focus::Pages;
        self.told.clear();
        self.arrange();
    }

    /// Begins with a thread for the document, or with another one.
    fn start(&mut self) {
        let Some(source) = &self.source else { return };
        self.number += 2;
        self.stale = true;
        self.waits = Some((time::uptime_ms(), false));
        match Desk::open(source.clone(), &self.window, self.number) {
            Ok(desk) => self.desk = Some(desk),
            Err(_) => self.fail(Why::NoMemory),
        }
        self.order();
    }

    /// The document cannot be shown.
    fn fail(&mut self, why: Why) {
        let name = self.name();
        let limit = words::size(memory::info().limit);
        let words = match why {
            Why::Disk(error) => tf!("{name} could not be read. {why}", name = name, why = widgets::explain(error)),
            Why::TooLarge { needs } => tf!(
                "{name} needs {needed}. A program may use {limit} of the memory of this computer.",
                name = name,
                needed = words::size(needs),
                limit = limit
            ),
            Why::NoMemory => tf!(
                "{name} is damaged, or needs too much memory. A program may use {limit} of the memory of this computer.",
                name = name,
                limit = limit
            ),
            Why::Damaged => tf!("{name} is damaged, or is not a PDF document.", name = name),
            Why::UnknownLock => tf!("{name} is locked in a way that the PDF Viewer does not know.", name = name),
            Why::Locked => tf!("{name} is locked with a password.", name = name),
        };
        self.close();
        // Nobody opens it again, and so nobody needs its password.
        if let Some(source) = &mut self.source {
            source.password = None;
        }
        test_line!("pdf", "cannot show {}: {words}", self.source.as_ref().map_or("", |source| &source.path));
        self.wrong = Some(words);
        self.stale = true;
    }

    /// The thread has ended before it was done: something in the document needs more memory
    /// than there is, or makes no sense in a way that nobody has thought of.
    fn gone(&mut self) {
        self.listen();
        let Some(desk) = self.desk.take() else { return };
        let doing = desk.doing();
        self.ends += 1;
        let info = memory::info();
        // What it had is lost.
        let is_full = info.used > info.limit / 4 * 3;
        let count = self.document.as_ref().map_or(1, |document| document.strip.count());
        let told = match &doing {
            Some(Job::Page((page, _))) => format!("while page {} was drawn", page + 1),
            Some(Job::Text(page)) => format!("while page {} was read", page + 1),
            Some(Job::Search(search)) => format!("while page {} was searched", search.page(count) + 1),
            Some(Job::Outline) => String::from("while the outline was read"),
            Some(Job::Open) | None => String::from("while the document was opened"),
        };
        test_line!("pdf", "a thread has ended {told}; {} KiB of {} in use", info.used / 1024, info.limit / 1024);
        let Some(document) = self.document.as_mut().filter(|_| !is_full && self.ends <= MOST_ENDS) else {
            return self.fail(Why::NoMemory);
        };
        match doing {
            Some(Job::Page((page, _))) => {
                document.faults.insert(page, Fault::Fatal);
                // Reading its text would come to the same end.
                Arc::make_mut(&mut document.silent).insert(page);
            }
            Some(Job::Text(page)) => _ = Arc::make_mut(&mut document.silent).insert(page),
            Some(Job::Search(search)) => {
                Arc::make_mut(&mut document.silent).insert(search.page(count));
                // It goes on behind that page.
                if let Some(find) = self.find.as_mut().filter(|find| find.number == search.number) {
                    find.done = search.done + 1;
                }
            }
            Some(Job::Outline) => document.outline = Some(Vec::new()),
            Some(Job::Open) | None => {}
        }
        self.start();
    }

    /// Hears what the thread has to say.
    fn listen(&mut self) {
        let Some(desk) = self.desk.clone() else { return };
        for told in desk.news() {
            match told {
                Told::Read(file) => {
                    if let Some(source) = &mut self.source {
                        source.file = Some(file);
                    }
                }
                Told::Opened(strip) => self.opened(strip),
                Told::Wrong(Why::Locked) => return self.ask_password(),
                Told::Wrong(why) => return self.fail(why),
                Told::Page { wanted, sheet } => self.drawn(wanted, sheet),
                Told::Text(page, text, links) => {
                    test_line!("pdf", "page {} has {} characters and {} links", page + 1, text.count(), links.len());
                    if let Some(document) = &mut self.document {
                        document.texts.insert(page, (text, links));
                    }
                    self.look_at_link();
                }
                Told::Outline(outline) => {
                    test_line!("pdf", "the outline has {} headings", outline.len());
                    if let Some(document) = &mut self.document {
                        document.outline = Some(outline);
                    }
                }
                Told::Found { number, page, hits } => {
                    let Some(find) = self.find.as_mut().filter(|find| find.number == number) else { continue };
                    for (range, spots) in hits {
                        find.hits.insert((page, range.start), (range.end, spots));
                    }
                    if find.current.is_none() {
                        find.current = find.hits.keys().next().copied();
                        self.show_hit();
                    }
                }
                Told::Searched(number) => {
                    let Some(find) = self.find.as_mut().filter(|find| find.number == number) else { continue };
                    find.is_over = true;
                    test_line!("pdf", "found {} times", find.hits.len());
                }
            }
        }
        self.stale = true;
        self.order();
    }

    fn opened(&mut self, strip: Strip) {
        // A thread that comes after another one says it once more.
        if self.document.is_some() {
            return;
        }
        test_line!("pdf", "opened {} pages of {}", strip.count(), self.source.as_ref().map_or("", |source| &source.path));
        self.document = Some(Document::new(strip));
        self.waits = None;
        self.arrange();
    }

    fn drawn(&mut self, wanted: Wanted, sheet: Result<Sheet, Fault>) {
        let Some(document) = &mut self.document else { return };
        let page = wanted.0;
        match sheet {
            Ok(sheet) => {
                // With a little fewer dots a page looks the same.
                let coarse = 4 * i64::from(sheet.width) < 3 * i64::from(document.layout.size(page).0);
                test_line!(
                    "pdf",
                    "drew page {} with {}x{} pixels{}; {} things not shown",
                    page + 1,
                    sheet.width,
                    sheet.height,
                    if coarse { ", fewer than there is room for" } else { "" },
                    sheet.not_shown
                );
                document.kept.retain(|kept| kept.wanted.0 != page);
                document.kept.push(Kept { wanted, sheet, coarse });
            }
            Err(fault) => {
                let why = if fault == Fault::TooSlow { "it takes too long" } else { "there is not enough memory" };
                test_line!("pdf", "page {} was not drawn: {why}", page + 1);
                document.faults.insert(page, fault);
            }
        }
    }

    /// Says what is to be drawn and read now.
    fn order(&mut self) {
        let (Some(desk), Some(document)) = (&self.desk, &mut self.document) else { return };
        // A quarter for the pages, so that they fit in twice: another size is made while
        // the one before is still there.
        let budget = memory::info().limit as usize / 4;
        let mut wishes = document.wishes(self.areas.room, budget);
        if let Some(find) = &self.find
            && let Some(needle) = &find.needle
            && !find.is_over
        {
            wishes.search = Some(Search {
                number: find.number,
                needle: needle.clone(),
                from: find.from,
                done: find.done,
                silent: document.silent.clone(),
            });
        }
        desk.wish(wishes);
        if document.is_drawn(self.areas.room) {
            self.waits = None;
        } else if self.waits.is_none() {
            self.waits = Some((time::uptime_ms(), false));
        }
    }

    fn ask_password(&mut self) {
        // The one that was wrong is not kept while the next one is typed.
        let is_first = self.source.as_mut().is_some_and(|source| source.password.take().is_none());
        let text = if is_first {
            tf!("{name} is locked with a password.", name = self.name())
        } else {
            String::from(tr("That is not the password. Try it once more."))
        };
        let mut dialog = Dialog::prompt(tr("Password"), &text, "", tr("Open")).masked();
        let chosen = self.ask(&mut dialog);
        if chosen != 0 {
            return self.fail(Why::Locked);
        }
        let password = dialog.secret().map(|words| Arc::new(Password::new(words)));
        if let Some(source) = &mut self.source {
            source.password = password;
        }
        self.start();
    }

    // --- Questions -------------------------------------------------------------------------

    /// The window is the program's own again after something was asked in it.
    fn asked(&mut self) {
        self.resized();
        (self.hover, self.held, self.takes) = (Spotted::Nothing, Held::Nothing, None);
    }

    /// Draws what is behind a question. The window can get another size while it is asked, and
    /// only the question hears of that.
    fn paint_behind(&mut self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        if (bounds.w, bounds.h) != self.size {
            self.size = (bounds.w, bounds.h);
            self.arrange();
        }
        self.paint(canvas);
    }

    fn ask(&mut self, dialog: &mut Dialog) -> usize {
        let window = self.window.clone();
        let chosen = dialog.run(&window, &mut |canvas| self.paint_behind(canvas));
        self.asked();
        chosen
    }

    fn pick(&mut self) {
        let folder = String::from(match &self.source {
            Some(source) => path::parent(&source.path),
            None if fs::metadata(FOLDER).is_ok() => FOLDER,
            None => path::ROOT,
        });
        let window = self.window.clone();
        let picked = widgets::pick_file(&window, &mut |canvas| self.paint_behind(canvas), false, &folder, "");
        self.asked();
        if let Some(file) = picked {
            self.open(file);
        }
    }

    fn print(&mut self) {
        let (Some(source), Some(document)) = (self.source.clone(), &self.document) else { return };
        let Some(file) = source.file.clone() else { return };
        let (count, current) = (document.strip.count() as u32, document.current(self.areas.room) as u32 + 1);
        let window = self.window.clone();
        let folder = String::from(path::parent(&source.path));
        // They are the same ones on any paper.
        let pages_on = |_| count;
        let mut panel = PrintPanel::new(self.name(), &pages_on, &folder).at_page(current);
        let order = panel.run(&window, &mut |canvas| self.paint_behind(canvas));
        self.asked();
        let Some(order) = order else { return };
        let progress = match printing::start(&window, source, file, count, order) {
            Ok(progress) => progress,
            Err(_) => {
                let why = widgets::explain(FsError::NoMemory);
                let mut dialog = Dialog::message(tr("The document was not printed"), why).warning();
                self.ask(&mut dialog);
                return;
            }
        };
        let is_done = widgets::show_progress(&window, &mut |canvas| self.paint_behind(canvas), &progress);
        self.asked();
        if is_done {
            self.message = Some(progress.done());
        } else if progress.result() == Some(Err(Unfinished::Cancelled)) {
            self.message = Some(String::from(tr("Nothing was printed.")));
        }
    }

    // --- What the user does --------------------------------------------------------------------

    fn set_focus(&mut self, focus: Focus) {
        self.focus = focus;
        self.page_field.set_focused(focus == Focus::PageField);
        if focus == Focus::PageField {
            self.page_field.select_all();
        }
        if let Some(find) = &mut self.find {
            find.field.set_focused(focus == Focus::Find);
        }
        self.stale = true;
    }

    /// Finds the place of everything in the window.
    fn arrange(&mut self) {
        self.areas = Areas::of(self.size, self.find.is_some(), self.has_side, false);
        let room = self.areas.room;
        if let Some(document) = &mut self.document
            && let Some(zoom) = document.fitted(room)
        {
            // The page at hand stays where it is.
            document.set_zoom(zoom, (room.x, room.y), room);
        }
        self.scrolled();
    }

    /// The pages were moved, or something else is in view.
    fn scrolled(&mut self) {
        let of = |has_across| Areas::of(self.size, self.find.is_some(), self.has_side, has_across);
        let whole = of(false);
        if let Some(document) = &mut self.document {
            document.settle(whole.room);
            // There is a bar across the bottom as long as a page in view is wider than the
            // window. Whether it is in view has nothing to do with the bar, or that would
            // come and go for ever.
            self.areas = of(document.width > whole.room.w);
        } else {
            self.areas = whole;
        }
        self.stale = true;
        self.order();
        self.look_at_link();
    }

    fn move_by(&mut self, right: i32, down: i32) {
        if let Some(document) = &mut self.document {
            document.left = document.left.saturating_add(right);
            document.top += i64::from(down);
            self.scrolled();
        }
    }

    fn zoom(&mut self, zoom: f64, fit: Fit) {
        let room = self.areas.room;
        if let Some(document) = &mut self.document {
            document.fit = fit;
            // What is at the top stays there.
            document.set_zoom(zoom, (room.x + room.w / 2, room.y + GAP), room);
            self.arrange();
        }
    }

    fn go(&mut self, target: Target) {
        if let Some(document) = &mut self.document {
            document.go(target, self.areas.room);
            self.scrolled();
        }
    }

    /// Goes to the page whose number was typed.
    fn go_to_page(&mut self) {
        let count = self.document.as_ref().map_or(0, |document| document.strip.count());
        if let Ok(number) = self.page_field.text().trim().parse::<usize>()
            && count > 0
        {
            self.go(Target { page: number.clamp(1, count) - 1, top: None });
        }
        self.set_focus(Focus::Pages);
    }

    fn follow(&mut self, way: Way) {
        match way {
            Way::To(target) => {
                test_line!("pdf", "a link leads to page {}", target.page + 1);
                self.go(target);
            }
            Way::Out(address) => {
                let buttons = [tr("Copy address"), tr("Cancel")];
                let mut dialog = Dialog::confirm(tr("The link leads out of the document"), &address, &buttons);
                if self.ask(&mut dialog) == 0 {
                    self.put_away(&address);
                }
            }
        }
    }

    /// Puts something in the clipboard.
    fn put_away(&mut self, text: &str) {
        let count = text.chars().count();
        self.message = Some(if clipboard::set_text(text) {
            test_line!("pdf", "copied {count} characters");
            tf!("Copied {count} characters.", count = count)
        } else {
            String::from(tr("That is too much for the clipboard."))
        });
        self.stale = true;
    }

    /// Does what a button, a key or an item of the menu says.
    fn command(&mut self, command: u16) {
        if !self.can(command) {
            return;
        }
        self.message = None;
        self.stale = true;
        let room = self.areas.room;
        let zoom = self.document.as_ref().map_or(100.0, |document| document.zoom);
        match command {
            OPEN => self.pick(),
            PRINT => self.print(),
            LICENCES => match &self.licences {
                Some(licences) => licences.window.raise(),
                None => match Licences::open() {
                    Ok(licences) => self.licences = Some(licences),
                    Err(error) => self.message = Some(String::from(widgets::explain(error))),
                },
            },
            PREVIOUS | NEXT => {
                if let Some(document) = &mut self.document {
                    let page = document.current(room);
                    // The beginning of this page comes before the page before it.
                    let is_within = document.top > document.layout.top(page);
                    let page = match command {
                        NEXT => page + 1,
                        _ if is_within => page,
                        _ => page.saturating_sub(1),
                    };
                    document.top = document.layout.top(page.min(document.strip.count() - 1)) - i64::from(GAP);
                    self.scrolled();
                }
            }
            SMALLER | LARGER => self.zoom(next_zoom(zoom, command == LARGER), Fit::No),
            OWN_SIZE => self.zoom(100.0, Fit::No),
            FIT_WIDTH => self.zoom(zoom, Fit::Width),
            WHOLE_PAGE => {
                self.zoom(zoom, Fit::Page);
                if let Some(document) = &mut self.document {
                    document.top = document.layout.top(document.current(room)) - i64::from(GAP);
                }
                self.scrolled();
            }
            OUTLINE => {
                self.has_side = !self.has_side;
                self.line = self.document.as_ref().and_then(|document| document.heading(room)).unwrap_or(0);
                self.set_focus(if self.has_side { Focus::Side } else { Focus::Pages });
                self.arrange();
                self.follow_line();
            }
            FIND => self.show_find(),
            FIND_NEXT | FIND_PREVIOUS => self.find_step(command == FIND_NEXT),
            FIND_CLOSE => self.hide_find(),
            COPY => {
                if let Some(document) = &self.document {
                    if document.is_reading_marked() {
                        // A part of it would look like all of it.
                        self.message = Some(String::from(tr("The marked pages are still being read. Try it once more.")));
                        return;
                    }
                    let text = document.marked_text(clipboard::MAX_TEXT_BYTES);
                    self.put_away(&text);
                }
            }
            MARK_PAGE => {
                if let Some(document) = &mut self.document {
                    let page = document.current(room);
                    document.marked = Some(((page, 0), (page, usize::MAX)));
                    self.order();
                }
            }
            BACK => {
                if let Some(document) = &mut self.document
                    && let Some(place) = document.trail.pop()
                {
                    document.go_back(place);
                    self.scrolled();
                }
            }
            ZOOMS => {
                let mut items = Vec::from([
                    MenuItem::new(FIT_WIDTH, tr("Fit width")).shortcut("F"),
                    MenuItem::new(WHOLE_PAGE, tr("Whole page")).shortcut("W"),
                    MenuItem::separator(),
                ]);
                items.extend(PERCENTS.map(|percent| MenuItem::new(ZOOM + percent, &tf!("{percent} %", percent = percent))));
                let button = self.areas.zoom;
                self.window.popup_menu(button.x, button.bottom(), items);
            }
            percent if percent >= ZOOM => self.zoom(f64::from(percent - ZOOM), Fit::No),
            _ => {}
        }
    }

    fn menu(&self) -> Vec<MenuItem> {
        let item = |command: u16, label: &str, key: &str| MenuItem::new(command, label).shortcut(key).enabled(self.can(command));
        Vec::from([
            item(OPEN, tr("Open..."), "Ctrl+O"),
            item(PRINT, tr("Print..."), "Ctrl+P"),
            MenuItem::separator(),
            item(COPY, tr("Copy"), "Ctrl+C"),
            item(MARK_PAGE, tr("Mark the page"), "Ctrl+A"),
            item(FIND, tr("Find..."), "Ctrl+F"),
            item(BACK, tr("Back"), "Alt+Left"),
            MenuItem::separator(),
            item(OWN_SIZE, tr("Actual size"), "0"),
            item(WHOLE_PAGE, tr("Whole page"), "W"),
            item(OUTLINE, tr("Outline"), "O"),
            MenuItem::separator(),
            item(LICENCES, tr("Licences..."), ""),
        ])
    }

    fn key(&mut self, key: KeyEvent) {
        let held = key.modifiers;
        if held.ctrl && !held.alt {
            let command = match key.key {
                Key::Character('o') => OPEN,
                Key::Character('p') => PRINT,
                Key::Character('f') => FIND,
                Key::Character('g') if self.document.is_some() => return self.set_focus(Focus::PageField),
                Key::Character('c') if self.focus == Focus::Pages => COPY,
                Key::Character('a') if self.focus == Focus::Pages => MARK_PAGE,
                _ => 0,
            };
            if command != 0 {
                return self.command(command);
            }
        }
        match key.key {
            Key::Function(3) => {
                return if self.find.is_none() || self.can(FIND_NEXT) { self.find_step(!held.shift) } else { self.search() };
            }
            Key::Function(10) => {
                let room = self.areas.room;
                return self.window.popup_menu(room.x + room.w / 2, room.y + room.h / 3, self.menu());
            }
            Key::Left if held.alt => return self.command(BACK),
            _ if held.alt && !held.ctrl => return,
            _ => {}
        }
        match self.focus {
            Focus::PageField => match key.key {
                Key::Enter => self.go_to_page(),
                Key::Escape | Key::Tab => self.set_focus(Focus::Pages),
                _ => self.stale |= self.page_field.key(&key) != Edited::No,
            },
            Focus::Find => match key.key {
                Key::Enter => self.find_step(!held.shift),
                Key::Escape => self.hide_find(),
                Key::Tab => self.set_focus(Focus::Pages),
                _ => self.edit_find(|field| field.key(&key)),
            },
            Focus::Side => self.side_key(key),
            Focus::Pages => self.page_key(key),
        }
    }

    /// Changes what is in the field for finding words.
    fn edit_find(&mut self, edit: impl FnOnce(&mut TextField) -> Edited) {
        let Some(find) = &mut self.find else { return };
        let edited = edit(&mut find.field);
        if edited == Edited::Text {
            find.typed = Some(time::uptime_ms());
        }
        self.stale |= edited != Edited::No;
    }

    fn side_key(&mut self, key: KeyEvent) {
        let count = self.document.as_ref().and_then(|document| document.outline.as_ref()).map_or(0, Vec::len);
        let page = self.lines().max(1);
        match key.key {
            Key::Up => self.line = self.line.saturating_sub(1),
            Key::Down => self.line += 1,
            Key::PageUp => self.line = self.line.saturating_sub(page),
            Key::PageDown => self.line += page,
            Key::Home => self.line = 0,
            Key::End => self.line = count,
            Key::Enter => return self.go_to_heading(self.line),
            Key::Escape => return self.command(OUTLINE),
            Key::Tab => return self.set_focus(Focus::Pages),
            _ => return self.page_key(key),
        }
        self.line = self.line.min(count.saturating_sub(1));
        self.follow_line();
    }

    fn go_to_heading(&mut self, line: usize) {
        self.line = line;
        let heading = self.document.as_ref().and_then(|document| document.outline.as_ref()?.get(line));
        if let Some(target) = heading.and_then(|heading| heading.target) {
            self.go(target);
        }
        self.follow_line();
    }

    /// Scrolls the outline to the line the keyboard is on.
    fn follow_line(&mut self) {
        let lines = self.lines().max(1);
        self.first = self.first.clamp((self.line + 1).saturating_sub(lines), self.line);
        self.stale = true;
    }

    fn page_key(&mut self, key: KeyEvent) {
        let held = key.modifiers;
        let room = self.areas.room;
        let on = (room.h - OVERLAP).max(STEP);
        let is_wide = self.document.as_ref().is_some_and(|document| document.width > room.w);
        match key.key {
            Key::Enter if self.source.is_none() => self.command(OPEN),
            Key::Up => self.move_by(0, -STEP),
            Key::Down => self.move_by(0, STEP),
            Key::Left if is_wide => self.move_by(-STEP, 0),
            Key::Right if is_wide => self.move_by(STEP, 0),
            Key::Left => self.command(PREVIOUS),
            Key::Right => self.command(NEXT),
            Key::PageUp if held.ctrl => self.command(PREVIOUS),
            Key::PageDown if held.ctrl => self.command(NEXT),
            Key::PageUp => self.move_by(0, -on),
            Key::PageDown => self.move_by(0, on),
            Key::Home | Key::End => {
                if let Some(document) = &mut self.document {
                    document.top = if key.key == Key::Home { 0 } else { document.layout.height };
                    self.scrolled();
                }
            }
            Key::Tab if self.has_side => self.set_focus(Focus::Side),
            Key::Escape if self.find.is_some() => self.hide_find(),
            Key::Escape => {
                if let Some(document) = &mut self.document {
                    document.marked = None;
                    self.stale = true;
                }
            }
            Key::Character(' ') => self.move_by(0, if held.shift { -on } else { on }),
            Key::Character(plain) if !held.ctrl => match key.character.unwrap_or(plain).to_ascii_lowercase() {
                // Plus is the key with the equals sign on many keyboards.
                '+' | '=' => self.command(LARGER),
                '-' | '_' => self.command(SMALLER),
                '0' => self.command(OWN_SIZE),
                'f' => self.command(FIT_WIDTH),
                'w' => self.command(WHOLE_PAGE),
                'o' => self.command(OUTLINE),
                _ => {}
            },
            _ => {}
        }
    }

    fn resized(&mut self) {
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        if let Some(find) = &mut self.find {
            // The language may be another one as well.
            find.field.set_hint(tr(FIND_HINT));
        }
        self.arrange();
    }

    fn handle(&mut self, event: WindowEvent) {
        match event {
            // There is nothing here that could be lost, and nobody is waited for: the threads
            // end with the program.
            WindowEvent::Close | WindowEvent::CloseRequest => self.ended = true,
            WindowEvent::Resized => self.resized(),
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseDown { x, y, button, clicks, modifiers } => {
                self.mouse_down(x, y, button, clicks, modifiers.shift);
            }
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => self.mouse_up(x, y),
            WindowEvent::MouseLeave => {
                self.hover = Spotted::Nothing;
                self.stale = true;
                self.look_at_link();
            }
            WindowEvent::Wheel { x, y, delta } => self.wheel(x, y, delta),
            WindowEvent::DragOver { .. } => {
                self.stale |= self.takes.is_none();
                let takes = *self.takes.get_or_insert_with(|| Self::carried().is_some());
                self.window.answer_drop(if takes { Effect::Use } else { Effect::Nothing });
            }
            WindowEvent::DragLeave => (self.takes, self.stale) = (None, true),
            WindowEvent::Drop { .. } => {
                (self.takes, self.stale) = (None, true);
                if let Some(file) = Self::carried() {
                    self.open(file);
                }
            }
            WindowEvent::Menu(Some(command)) => match self.focus {
                Focus::Find if command >= widgets::MENU_UNDO => self.edit_find(|field| field.menu(command)),
                Focus::PageField if command >= widgets::MENU_UNDO => {
                    self.page_field.menu(command);
                    self.stale = true;
                }
                _ => self.command(command),
            },
            WindowEvent::Posted(value) if value == self.number => self.listen(),
            WindowEvent::Posted(value) if value == self.number + 1 => self.gone(),
            _ => {}
        }
    }

    /// The next event of any window of the program.
    fn next_event(&self, milliseconds: Option<u64>) -> Option<(u32, WindowEvent)> {
        match &self.licences {
            Some(licences) => window::next_event(&[&self.window, &licences.window], milliseconds),
            None => window::next_event(&[&self.window], milliseconds),
        }
    }

    /// Hands an event to the window it is for.
    fn dispatch(&mut self, number: u32, event: WindowEvent) {
        if number == self.window.id() {
            return self.handle(event);
        }
        if let Some(licences) = self.licences.as_mut().filter(|licences| licences.window.id() == number)
            && !licences.handle(event)
        {
            self.licences = None;
        }
    }

    // --- What takes time --------------------------------------------------------------------------

    /// How long the program can wait for the next event. For ever, if nothing is to be done by
    /// itself.
    fn patience(&self) -> Option<u64> {
        let now = time::uptime_ms();
        let is_beside = self.held == Held::Marking && !self.areas.room.contains(self.pointer.0, self.pointer.1);
        let is_searching = self.find.as_ref().is_some_and(|find| !find.is_over);
        let typed = self.find.as_ref().and_then(|find| find.typed).map(|typed| (typed + TYPED_MS).saturating_sub(now));
        let waits = self.waits.filter(|(_, said)| !said).map(|(begun, _)| (begun + SOON_MS).saturating_sub(now));
        [is_beside.then_some(DRAG_MS), is_searching.then_some(SOON_MS), typed, waits].into_iter().flatten().min()
    }

    /// Does what is due by itself.
    fn tick(&mut self) {
        let now = time::uptime_ms();
        if let Some((begun, said @ false)) = &mut self.waits
            && now >= *begun + SOON_MS
        {
            (*said, self.stale) = (true, true);
        }
        if let Some(find) = &self.find {
            // It says how far it is.
            self.stale |= !find.is_over;
            if find.typed.is_some_and(|typed| now >= typed + TYPED_MS) {
                self.search();
            }
        }
        let room = self.areas.room;
        let (_, y) = self.pointer;
        if self.held == Held::Marking && !(room.y..room.bottom()).contains(&y) {
            self.move_by(0, if y < room.y { (y - room.y).max(-STEP) } else { (y - room.bottom() + 1).min(STEP) });
            self.mark_to_pointer();
        }
    }

    /// Draws the window again if something has changed.
    fn refresh(&mut self) {
        if !core::mem::take(&mut self.stale) {
            return;
        }
        self.place_fields();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            let told = self.told_now();
            if told != self.told {
                test_line!("pdf", "{told}");
                self.told = told;
            }
        }
    }

    /// Tells the scroll bars and the fields where they are, and what they show.
    fn place_fields(&mut self) {
        let areas = self.areas;
        self.page_field.place(areas.page_field);
        if let Some(find) = &mut self.find {
            find.field.place(areas.find_field);
        }
        let lines = self.lines();
        let Some(document) = &self.document else {
            self.down.set(areas.down, 0, 0, 0);
            self.across.set(areas.across, 0, 0, 0);
            self.page_field.set_text("");
            return;
        };
        let room = areas.room;
        self.down.set(areas.down, document.layout.height as usize, room.h.max(0) as usize, document.top as usize);
        self.across.set(areas.across, document.width as usize, room.w.max(0) as usize, document.left as usize);
        self.side.set(areas.side_bar, document.outline.as_ref().map_or(0, Vec::len), lines, self.first);
        if self.focus != Focus::PageField {
            self.page_field.set_text(&format!("{}", document.current(room) + 1));
        }
    }

    /// What the window shows, for the tests: in English, whatever the language is.
    fn told_now(&self) -> String {
        let Some(document) = &self.document else {
            // It is said already why there is none.
            let is_opening = self.source.is_some() && self.wrong.is_none();
            return if is_opening || self.wrong.is_some() { self.told.clone() } else { String::from("no document") };
        };
        let room = self.areas.room;
        let mut told = format!(
            "page {} of {}, {} %, from {},{}",
            document.current(room) + 1,
            document.strip.count(),
            paint::percent(document.zoom),
            document.left,
            document.top
        );
        if self.has_side {
            told.push_str(&format!(", outline from line {}", self.first + 1));
        }
        if let Some(find) = self.find.as_ref().filter(|find| find.needle.is_some()) {
            told.push_str(&format!(", place {} of {}", find.place(), find.hits.len()));
            told.push_str(if find.is_over { "" } else { " so far" });
        }
        told
    }
}

fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("PDF Viewer shows itself in a window, and the system has given it none."));
        return 1;
    };
    window.set_title(tr("PDF Viewer"));
    let mut viewer = Viewer::new(window.clone());
    if let Some(file) = env::arguments().next().filter(|file| !file.is_empty()) {
        viewer.open(String::from(file));
    }
    while !viewer.ended {
        viewer.refresh();
        let mut event = viewer.next_event(viewer.patience());
        // All that has piled up, before the window is drawn once.
        while let Some((number, next)) = event
            && !viewer.ended
        {
            viewer.dispatch(number, next);
            event = viewer.next_event(Some(0));
        }
        viewer.tick();
    }
    0
}
