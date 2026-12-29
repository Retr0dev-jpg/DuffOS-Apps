//! The Installer: a program of the system that installs a program from
//! its package, a file whose name ends with `.duff`.
//!
//! ```text
//! installer.app              asks for a package
//! installer.app <package>    installs this one
//! ```
//!
//! The File Explorer starts it for a package that is opened. It reads the
//! whole package first and says what is in it, or why it cannot be
//! installed; nothing is written before the user has said "Install". It
//! asks in its own window, as the installers of other systems do: the
//! question at the top, what is known of the package below it, a box to
//! tick at the lower left and the buttons at the lower right. Nothing
//! lies over what the user is asked to decide about, but for the question what
//! a maker is to be called. The program then goes to a folder of its own, `/Apps/<its name>`, and into
//! the Menu, and a shortcut to it on the desktop unless the user clears
//! the box that offers it. A version that is installed already is
//! replaced, after a question, and the desktop stays as it is. Programs
//! are taken off again in Settings, under "Apps".
//!
//! There is one window, however many packages are opened. One that is opened while another is being
//! asked about or installed waits, and the window says how many do; it comes when the one before is
//! done. If nothing is worked on any more it is shown at once. "Cancel" is about the one that is
//! shown, and to close the window is about all of them.
//!
//! When an installation has ended, well or badly, and the user is at work in
//! another window by then, a notification says so.
//!
//! Among what is known of a package is who has signed it. That can be somebody
//! this computer has a name for, somebody it knows nothing of, or nobody, and
//! nobody is refused for it: this is an open system. What is refused is a wrong
//! signature, and a package that would take the place of another maker's program.
//! For a maker who is not known there is a box "Trust this maker from now on": with
//! it the user gives the holder of the key a name, which every later package of
//! theirs is shown with.
//!
//! A package can say that its program needs others, or a DuffOS of some version. As
//! long as one of them is missing it is refused, and the window names what is. If an
//! older version is to take the place of one that others need, the window says whose.
//!
//! What the program may do is said before it is there: each permission that it asks for stands in the window with
//! a picture of its own, and whoever says "Install" agrees to them. That holds for everybody who uses the
//! computer, and each of them can take it back for himself in Settings. A version that takes the place of another
//! one says what it asks for beyond that, and nothing that was refused before is allowed with it.
//!
//! Below the network stand the servers that the program names, and to those it may go then. If it names none the window says
//! that the user is asked about each one.
//!
//! What the window says is put together whenever it is drawn, for the user may
//! choose another language meanwhile. What the package says of its program is in
//! the language of the user if the package brings it.
//!
//! What an earlier program with the same id has saved in the home folder is not for one of another maker. It is put
//! aside, and the window says where it is.
//!
//! How a package is read and how an installation is kept whole is not
//! here: it is `duffos_pack`, which is tested on the build machine, and
//! which the system uses too when it starts, to undo an installation that
//! was cut off.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt::Display;

use duffos_desk::shortcut::{self, Shortcut};
use duffos_desk::standard;
use duffos_sdk::appearance::{Language, look};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H, CELL_W};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look, Scrollbar, Touch, pick_file};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Name, Plain, Word, locale, said, shown, t, tf, tr, tr_name};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::packages::{self, Aside, Description, Failure, Head, Here, Key as MakerKey, Maker, Plan, Recovered, fingerprint};
use duffos_sdk::permissions::{self, Agreement, Word as Permission};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::{Error, boot, env, println, rights, test_line, time, users};
use files::Disk;

duffos_sdk::program! {
    main: main,
    id: "installer",
    name: "Installer",
    version: env!("CARGO_PKG_VERSION"),
    window: "540x320",
    window_min: "540x320",
    icon: "package",
    single: "yes",
    opens: "duff",
}

const TITLE: &str = t!("Installer");
/// Where the panel that asks for a package begins.
const FIRST_FOLDER: &str = "/Home";
/// The buttons below what came of a package. The first one is there if others wait.
const NEXT: &str = t!("Next");
const CLOSE: &str = t!("Close");
/// So long nothing is taken for an answer when a package is shown behind another one: the second click of
/// a double click on "Next", or a key that is still held, was for what stood there before.
const UNREAD_MS: u64 = 700;
/// Blank space around what the window shows.
const INSET: i32 = 2 * theme::PADDING;
/// Height of a line of text.
const LINE: i32 = CELL_H as i32 + 6;
/// Blank space between the names of the facts and the facts.
const NAMES_GAP: i32 = 2 * CELL_W as i32;
/// Height of a line of what the window says above its buttons.
const MESSAGE_LINE: i32 = 20;
/// Blank space between two buttons.
const BUTTON_GAP: i32 = 8;
/// What every question begins with below the facts: the sums of the
/// package were right.
const WHOLE: &str = t!("The package was read and is whole.");
/// What the box says that the question about a new program has.
const ON_DESKTOP: &str = t!("Put a shortcut on the desktop");
/// What the box says if nobody here knows the maker.
const TRUST: &str = t!("Trust this maker from now on");
/// What the name of the maker stands behind.
const SIGNED_BY: &str = t!("Signed by");
/// Height of a box above the line of the buttons, with the blank space below it.
const TICK_ROW: i32 = widgets::TICK_LINE + 2;
/// Blank space between the last box and the buttons, if it is above them.
const TICKS_GAP: i32 = 6;
/// Blank space between the facts and what the program will be able to do.
const ASKS_GAP: i32 = 6;
/// Blank space between that and what the window says above its buttons, and between that and the buttons.
const MESSAGE_GAP: i32 = 8;
const BUTTONS_GAP: i32 = 12;

/// Something the window says, in the language that is in use when it is asked.
type Words = Box<dyn Fn() -> String>;

/// A text that is always the same.
fn text(text: &'static str) -> Words {
    Box::new(move || String::from(tr(text)))
}

/// The last name of a path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A line of what the user agrees to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Permission(Permission),
    /// The program may go to this server, as it stands in a rule: `*.chat.example:443`.
    Server(String),
    /// It says of none that it uses it.
    EachServer,
}

impl Asked {
    fn icon(&self) -> Icon {
        match self {
            Asked::Permission(word) => word.icon(),
            Asked::Server(_) => Icon::Link,
            Asked::EachServer => Icon::Shield,
        }
    }

    fn words(&self) -> String {
        match self {
            Asked::Permission(word) => permissions::sentence(*word),
            Asked::Server(server) => server.clone(),
            Asked::EachServer => String::from(tr("You are asked about each server.")),
        }
    }
}

/// One of the things at the bottom of the window that the mouse presses
/// and the keyboard goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// A button, by its number from the left.
    Button(usize),
    /// A box that can be ticked, by its number from the top.
    Tick(usize),
}

/// Something that is known of the package.
struct Fact {
    /// What it is, in English.
    name: &'static str,
    words: Words,
    /// It is something to rely on, and has a shield in front of it.
    sure: bool,
}

impl Fact {
    fn new(name: &'static str, words: Words) -> Self {
        Self { name, words, sure: false }
    }

    /// Who has signed the package.
    fn maker(maker: Maker) -> Self {
        let sure = matches!(maker, Maker::Known { .. });
        Self { sure, ..Self::new(SIGNED_BY, Box::new(move || format!("{}", shown(&maker)))) }
    }
}

/// A package that was read and can be installed.
struct Package {
    /// The path of its file.
    file: String,
    head: Head,
    plan: Plan,
}

struct View {
    window: Rc<Window>,
    /// The path of the package that is shown, from when it is known until there is nothing more to do with it.
    at: Option<String>,
    /// The paths of those that were opened meanwhile, the oldest first.
    waiting: Vec<String>,
    /// It has just taken the place of another one, and nobody has read yet what the window says.
    is_unread: bool,
    /// Nothing is worked on any more: the window says what came of it.
    is_over: bool,
    /// The user has closed the window, and is asked about nothing any more.
    is_closed: bool,
    /// The name of the package, once there is one.
    file: Option<String>,
    package: Option<Rc<Package>>,
    /// What the window is about, in a line: the question, while one is
    /// asked.
    heading: Words,
    /// What the package says about its program, or what packages are.
    about: String,
    /// The language that is in.
    language: Language,
    facts: Vec<Fact>,
    /// What the user agrees to with the installation, below the facts.
    agreement: Option<Agreement>,
    /// The first permission that shows, where there is not room for all of them, and the bar beside them.
    first_asked: usize,
    asks_bar: Scrollbar,
    /// What the window says below the facts: what belongs to the question,
    /// or what came of it.
    message: Option<Words>,
    /// The message is about something that went wrong.
    warning: bool,
    /// What the Installer is doing, while it reads and while it copies.
    status: Option<Words>,
    /// While the files are copied: the bytes copied, and all of them.
    progress: Option<(u64, u64)>,
    /// The buttons at the lower right, in English, as the box is. The first is
    /// the one Enter presses, the last the one that changes nothing: Escape
    /// presses it, and so does closing the window.
    buttons: Vec<&'static str>,
    /// The boxes at the lower left, one above the other: their words, and whether
    /// they are ticked.
    ticks: Vec<(&'static str, bool)>,
    /// Where the keyboard is.
    focus: Stop,
    /// What the pointer is over.
    hovered: Option<Stop>,
    /// The button the mouse went down on and still holds.
    pressed: Option<usize>,
    /// The window is in front, as far as what has happened to it was read.
    in_front: bool,
    /// What the user is to be told if the window is not in front.
    news: Option<News>,
    /// The number of the notification that said so.
    told: Option<u32>,
}

/// What came of an installation, for somebody who does not see the window.
struct News {
    title: String,
    text: String,
    kind: Kind,
}

impl View {
    fn new(window: Rc<Window>) -> Self {
        Self {
            window,
            at: None,
            waiting: Vec::new(),
            is_unread: false,
            is_over: false,
            is_closed: false,
            file: None,
            package: None,
            heading: text(t!("Install a program")),
            about: String::new(),
            language: Language::ENGLISH,
            facts: Vec::new(),
            agreement: None,
            first_asked: 0,
            asks_bar: Scrollbar::new(true),
            message: None,
            warning: false,
            status: None,
            progress: None,
            buttons: Vec::new(),
            ticks: Vec::new(),
            focus: Stop::Button(0),
            hovered: None,
            pressed: None,
            in_front: true,
            news: None,
            told: None,
        }
    }

    /// Nothing is left of the package before, for the next one.
    fn begin_anew(&mut self) {
        let waiting = core::mem::take(&mut self.waiting);
        *self = Self { waiting, is_unread: true, in_front: self.in_front, ..Self::new(self.window.clone()) };
        self.read_about();
    }

    /// Takes the packages that were opened since the last look: one that is there already is not taken twice.
    fn take_opened(&mut self) {
        while let Some(file) = self.window.asked() {
            if self.at.as_ref() == Some(&file) || self.waiting.contains(&file) {
                test_line!("installer", "{file} is there already");
                continue;
            }
            test_line!("installer", "waits: {file} (number {})", self.waiting.len() + 1);
            self.waiting.push(file);
        }
    }

    /// The package that comes after this one, if there is one and the user has not closed the window.
    fn next(&mut self) -> Option<String> {
        self.at = None;
        self.take_opened();
        if self.is_closed {
            for file in self.waiting.drain(..) {
                test_line!("installer", "left {file} alone");
            }
        }
        (!self.waiting.is_empty()).then(|| self.waiting.remove(0))
    }

    /// What the window says of those that wait.
    fn about_waiting(&self) -> Option<String> {
        match self.waiting.len() {
            0 => None,
            1 => Some(String::from(tr("One more package is waiting."))),
            count => Some(tf!("{count} more packages are waiting.", count = count)),
        }
    }

    /// The window, from its upper left corner.
    fn bounds(&self) -> Rect {
        let (width, height) = self.window.size();
        Rect::new(0, 0, width as i32, height as i32)
    }

    /// Where the buttons are: along the bottom, from the right edge to the
    /// left, the last one rightmost.
    fn button_rects(&self, bounds: Rect) -> Vec<Rect> {
        let y = bounds.h - INSET - theme::CONTROL_HEIGHT;
        let mut rects = Vec::with_capacity(self.buttons.len());
        let mut x = bounds.w - INSET;
        for label in self.buttons.iter().rev() {
            let width = widgets::button_width(tr(label));
            x -= width;
            rects.push(Rect::new(x, y, width, theme::CONTROL_HEIGHT));
            x -= BUTTON_GAP;
        }
        rects.reverse();
        rects
    }

    /// How far the boxes reach above the line of the buttons. The last one is on that
    /// line if its words end before the buttons begin, which depends on the language and
    /// on the buttons there are: otherwise it is above them, as the others are.
    fn ticks_height(&self, bounds: Rect) -> i32 {
        let Some((words, _)) = self.ticks.last() else {
            return 0;
        };
        let rows = self.ticks.len() as i32;
        let room = self.button_rects(bounds).first().map_or(bounds.w - INSET, |first| first.x - 2 * BUTTON_GAP);
        if INSET + tick_width(words) <= room { (rows - 1) * TICK_ROW } else { rows * TICK_ROW + TICKS_GAP }
    }

    /// Where the boxes and their words are: at the lower left.
    fn tick_rects(&self, bounds: Rect) -> Vec<Rect> {
        let line = bounds.h - INSET - theme::CONTROL_HEIGHT + (theme::CONTROL_HEIGHT - widgets::TICK_LINE) / 2;
        let first = line - self.ticks_height(bounds);
        let ticks = self.ticks.iter().zip(0..);
        ticks
            .map(|((words, _), row)| {
                let width = tick_width(words).min(bounds.w - 2 * INSET);
                Rect::new(INSET, first + row * TICK_ROW, width, widgets::TICK_LINE)
            })
            .collect()
    }

    /// Where the facts end.
    fn below_facts(&self) -> i32 {
        INSET + icons::HUGE as i32 + INSET + self.facts.len() as i32 * LINE
    }

    /// Where the room for the text above the buttons ends.
    fn above_buttons(&self, bounds: Rect) -> i32 {
        bounds.h - INSET - theme::CONTROL_HEIGHT - BUTTONS_GAP - self.ticks_height(bounds)
    }

    /// What the window names: what is new in this version, or all of it for a program that is new. The servers stand below
    /// the network, or alone if only they are new.
    fn asked(&self) -> Vec<Asked> {
        let Some(agreement) = &self.agreement else {
            return Vec::new();
        };
        let mut servers: Vec<Asked> = agreement.agreed.new_servers.shown().map(Asked::Server).collect();
        let mut asked = Vec::new();
        for word in agreement.agreed.new.words() {
            asked.push(Asked::Permission(word));
            if word == Permission::Network {
                asked.append(&mut servers);
                if !agreement.names_servers {
                    asked.push(Asked::EachServer);
                }
            }
        }
        asked.append(&mut servers);
        asked
    }

    /// The sentence above them.
    fn about_asks(&self) -> Option<&'static str> {
        let agreement = self.agreement.as_ref()?;
        let is_update = self.package.as_ref().is_some_and(|package| package.plan.replaces.is_some());
        Some(match (self.asked().is_empty(), is_update) {
            _ if agreement.asks.is_empty() => t!("It asks for no permissions."),
            (true, _) => t!("It asks for nothing more than the installed version."),
            (false, true) => t!("This version asks for more than the installed one:"),
            (false, false) if agreement.is_old => {
                t!("Made before there were permissions, it will be able to:")
            }
            (false, false) => t!("This program will be able to:"),
        })
    }

    /// The lines of the text above the buttons, in a window of this size. How many packages wait has lines
    /// of its own at the end.
    fn message_lines(&self, bounds: Rect) -> Vec<String> {
        let Some(message) = &self.message else {
            return Vec::new();
        };
        let room = ((bounds.w - 2 * INSET - icons::SMALL as i32 - 8) / CELL_W as i32).max(1) as usize;
        let mut lines = widgets::wrap(&message(), room);
        lines.extend(self.about_waiting().into_iter().flat_map(|waiting| widgets::wrap(&waiting, room)));
        lines
    }

    /// Where the permissions are, a line for each. As many as there is room for show.
    fn asks_rect(&self, bounds: Rect) -> Rect {
        let top = self.below_facts() + ASKS_GAP + LINE;
        let message = self.message_lines(bounds).len().max(1) as i32 * MESSAGE_LINE;
        let room = (self.above_buttons(bounds) - message - MESSAGE_GAP - top) / LINE;
        let rows = (self.asked().len() as i32).min(room.max(1));
        Rect::new(INSET, top, bounds.w - 2 * INSET, rows * LINE)
    }

    /// Where the text begins that stands above the buttons.
    fn message_top(&self, bounds: Rect) -> i32 {
        let asks = if self.agreement.is_some() { self.asks_rect(bounds).bottom() } else { self.below_facts() };
        asks + MESSAGE_GAP
    }

    /// Makes the window as high as what it has to say, as far as the screen has room for that.
    fn fit(&self) {
        let bounds = self.bounds();
        let asks = if self.agreement.is_some() { ASKS_GAP + (1 + self.asked().len() as i32) * LINE } else { 0 };
        let message = self.message_lines(bounds).len().max(1) as i32 * MESSAGE_LINE;
        let needed = self.below_facts() + asks + MESSAGE_GAP + message + bounds.h - self.above_buttons(bounds);
        if needed > bounds.h {
            self.window.ask_size(bounds.w as usize, needed as usize);
        }
    }

    /// Moves the permissions, where not all of them show. Says whether they moved.
    fn scroll_asks(&mut self, lines: isize) -> bool {
        let before = self.first_asked;
        let rows = (self.asks_rect(self.bounds()).h / LINE) as usize;
        self.first_asked = before.saturating_add_signed(lines).min(self.asked().len().saturating_sub(rows));
        self.first_asked != before
    }

    /// Paints what the program will be able to do.
    fn paint_asks(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let (Some(about), asked) = (self.about_asks(), self.asked()) else {
            return;
        };
        let rect = self.asks_rect(bounds);
        let rows = (rect.h / LINE) as usize;
        let mut room = rect.w;
        if self.asks_bar.needed() {
            // Nobody is to agree to what he has not seen without being told that there is more.
            let which = tf!("{place} of {count}", place = self.first_asked + rows, count = asked.len());
            let width = font::text_width(&which);
            painter.text(rect.right() - width, rect.y - LINE, &which, theme::TEXT_MUTED);
            room -= width + CELL_W as i32;
        }
        painter.text_fitted(INSET, rect.y - LINE, tr(about), room, theme::TEXT, font::Weight::Regular);
        let is_update = self.package.as_ref().is_some_and(|package| package.plan.replaces.is_some());
        let side = icons::SMALL as i32;
        for (asked, row) in asked.iter().skip(self.first_asked).take(rows).zip(0..) {
            let y = rect.y + row * LINE;
            // What is about the network stands a little to the right below it.
            let x = INSET + 4 + if matches!(asked, Asked::Permission(_)) { 0 } else { side + 8 };
            let (icon, x) = (asked.icon(), x + side + 8);
            painter.icon(icon, icons::SMALL, x - side - 8, y + (CELL_H as i32 - side) / 2, theme::TEXT);
            let room = rect.right() - theme::SCROLLBAR - x;
            let words = asked.words();
            let words = if is_update && *asked != Asked::EachServer { tf!("New: {what}", what = words) } else { words };
            // Of a long name the end says whose server it is.
            let words = widgets::shortened(&words, (room / CELL_W as i32).max(8) as usize);
            painter.text(x, y, &words, theme::TEXT);
        }
        if self.asks_bar.needed() {
            self.asks_bar.paint(painter, false);
        }
    }

    /// What a point of the window is on, of the things that can be pressed.
    fn stop_at(&self, x: i32, y: i32) -> Option<Stop> {
        let bounds = self.bounds();
        if let Some(index) = self.tick_rects(bounds).iter().position(|rect| rect.contains(x, y)) {
            return Some(Stop::Tick(index));
        }
        self.button_rects(bounds).iter().position(|rect| rect.contains(x, y)).map(Stop::Button)
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let cells = |width: i32| (width / CELL_W as i32).max(1) as usize;
        let fit = |text: &str, width: i32| -> String { text.chars().take(cells(width)).collect() };

        painter.icon(Icon::Package, icons::HUGE, INSET, INSET, theme::TEXT);
        let x = INSET + icons::HUGE as i32 + theme::PADDING + 4;
        let room = bounds.w - x - INSET;
        painter.bold(x, INSET, &fit(&(self.heading)(), room), theme::TEXT);
        painter.text(x, INSET + LINE - 2, &fit(&self.about, room), theme::TEXT_MUTED);

        let mut y = INSET + icons::HUGE as i32 + INSET;
        let names = self.facts.iter().map(|fact| font::text_width(tr(fact.name))).max().unwrap_or(0) + NAMES_GAP;
        for Fact { name, words, sure } in &self.facts {
            painter.text(INSET, y, tr(name), theme::TEXT_MUTED);
            let mut x = INSET + names;
            if *sure {
                let side = icons::SMALL as i32;
                painter.icon(Icon::Shield, icons::SMALL, x, y + (CELL_H as i32 - side) / 2, theme::TEXT);
                x += side + 4;
            }
            painter.text(x, y, &fit(&words(), bounds.w - INSET - x), theme::TEXT);
            y += LINE;
        }

        self.paint_asks(&mut painter, bounds);

        // Below that and above the buttons: how far the copying is,
        // or what the window has to say.
        let top = self.message_top(bounds);
        let bottom = self.above_buttons(bounds);
        let status = self.status.as_ref().map(|status| status()).unwrap_or_default();
        if let Some((done, all)) = self.progress {
            let bar = Rect::new(INSET, top + 4, bounds.w - 2 * INSET, 8);
            painter.round(bar, 4, theme::DIVIDER);
            // A package of empty files is copied as soon as it is begun.
            let filled = (bar.w as u64 * done.min(all)).checked_div(all).map_or(bar.w, |filled| filled as i32);
            painter.round(Rect::new(bar.x, bar.y, filled.clamp(8, bar.w.max(8)), bar.h), 4, theme::ACCENT_MARK);
            painter.text(INSET, bar.bottom() + 10, &fit(&status, bounds.w - 2 * INSET), theme::TEXT_MUTED);
        } else if self.message.is_some() {
            let sign = if self.warning { Icon::Warning } else { Icon::Info };
            let side = icons::SMALL as i32;
            painter.icon(sign, icons::SMALL, INSET, top + (MESSAGE_LINE - side) / 2, theme::ACCENT);
            let left = INSET + side + 8;
            let mut lines = self.message_lines(bounds);
            // What does not fit above the buttons ends in dots.
            let room = ((bottom - top) / MESSAGE_LINE).max(1) as usize;
            if lines.len() > room {
                lines.truncate(room);
                if let Some(last) = lines.last_mut() {
                    let kept: String = last.chars().take(cells(bounds.w - left - INSET).saturating_sub(3)).collect();
                    *last = format!("{}...", kept.trim_end());
                }
            }
            for (row, line) in lines.iter().enumerate() {
                let y = top + row as i32 * MESSAGE_LINE + (MESSAGE_LINE - CELL_H as i32) / 2;
                painter.text(left, y, line, theme::TEXT);
            }
        } else {
            painter.text(INSET, top + 2, &fit(&status, bounds.w - 2 * INSET), theme::TEXT_MUTED);
        }

        // The boxes at the lower left, the buttons at the lower right. They
        // cannot be used while the files are copied.
        let busy = self.progress.is_some();
        for (index, (&(words, ticked), rect)) in self.ticks.iter().zip(self.tick_rects(bounds)).enumerate() {
            let (hovered, focused) = (self.hovered == Some(Stop::Tick(index)), self.focus == Stop::Tick(index));
            widgets::tick_box(&mut painter, rect, rect.right(), tr(words), ticked, !busy && hovered, !busy && focused);
        }
        for (index, rect) in self.button_rects(bounds).into_iter().enumerate() {
            let look = if index == 0 { Look::Primary } else { Look::Plain };
            let touch = Touch::new(self.hovered == Some(Stop::Button(index)), self.pressed == Some(index))
                .focused(self.focus == Stop::Button(index) && self.buttons.len() > 1)
                .disabled(busy);
            widgets::button(&mut painter, rect, tr(self.buttons[index]), look, touch);
        }
    }

    fn draw(&mut self) {
        let bounds = self.bounds();
        self.scroll_asks(0);
        let asks = self.asks_rect(bounds);
        let track = Rect::new(asks.right() - theme::SCROLLBAR, asks.y, theme::SCROLLBAR, asks.h);
        self.asks_bar.set(track, self.asked().len(), (asks.h / LINE) as usize, self.first_asked);
        if let Some(file) = &self.file {
            self.window.set_title(&format!("{file} - {}", tr(TITLE)));
        }
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// Ticks a box, or clears it.
    fn flip_tick(&mut self, index: usize) {
        if let Some((words, ticked)) = self.ticks.get_mut(index) {
            *ticked = !*ticked;
            test_line!("installer", "box ({}) {}", mark(*ticked), tr(words));
        }
    }

    /// Whether the box with these words is there and ticked.
    fn is_ticked(&self, words: &str) -> bool {
        self.ticks.iter().any(|(tick, ticked)| *tick == words && *ticked)
    }

    /// What a key does. Returns the number of the button it presses, if it
    /// presses one.
    fn key(&mut self, key: KeyEvent) -> Option<usize> {
        let last = self.buttons.len().checked_sub(1)?;
        match (key.key, self.focus) {
            (Key::Escape, _) => return Some(last),
            // On a box, Enter is the first button.
            (Key::Enter, Stop::Tick(_)) => return Some(0),
            (Key::Enter | Key::Character(' '), Stop::Button(index)) => return Some(index),
            (Key::Character(' '), Stop::Tick(index)) => self.flip_tick(index),
            // From button to button, and then from box to box.
            (Key::Tab, focus) => {
                let stops: Vec<Stop> =
                    (0..=last).map(Stop::Button).chain((0..self.ticks.len()).map(Stop::Tick)).collect();
                let at = stops.iter().position(|stop| *stop == focus).unwrap_or(0);
                let next = if key.modifiers.shift { at + stops.len() - 1 } else { at + 1 };
                self.focus = stops[next % stops.len()];
            }
            // Where not all permissions show, for whoever has no wheel.
            (Key::PageUp, _) => drop(self.scroll_asks(-1)),
            (Key::PageDown, _) => drop(self.scroll_asks(1)),
            (Key::Left | Key::Up, Stop::Button(index)) => self.focus = Stop::Button(index.saturating_sub(1)),
            (Key::Right | Key::Down, Stop::Button(index)) => self.focus = Stop::Button((index + 1).min(last)),
            _ => {}
        }
        None
    }

    /// Waits until the user has pressed one of the buttons, and returns
    /// its number. A window that is closed is the last button. If nothing is worked on any more and
    /// nothing waits, the next package that is opened is the button for it.
    fn wait(&mut self) -> usize {
        self.focus = Stop::Button(0);
        self.hovered = None;
        self.pressed = None;
        self.draw();
        let mut unread_until = if core::mem::take(&mut self.is_unread) { time::uptime_ms() + UNREAD_MS } else { 0 };
        loop {
            // What has happened to the window up to now is read first: then it
            // is known whether the user sees it.
            let event = match self.window.poll_event() {
                Some(event) => event,
                None => {
                    self.tell_news();
                    self.window.next_event()
                }
            };
            let is_key = matches!(event, WindowEvent::Key(key) if key.pressed);
            if (is_key || matches!(event, WindowEvent::MouseDown { .. })) && time::uptime_ms() < unread_until {
                if is_key {
                    // One that is held comes again until it is let go of.
                    unread_until = time::uptime_ms() + UNREAD_MS;
                }
                continue;
            }
            let changed = match event {
                WindowEvent::Focus(in_front) => {
                    self.in_front = in_front;
                    if in_front {
                        self.take_news_back();
                    }
                    false
                }
                WindowEvent::Close | WindowEvent::CloseRequest => {
                    self.is_closed = true;
                    return self.buttons.len().saturating_sub(1);
                }
                WindowEvent::Again => {
                    let had_none = self.waiting.is_empty();
                    self.take_opened();
                    if self.is_over && had_none && !self.waiting.is_empty() {
                        self.buttons = alloc::vec![NEXT, CLOSE];
                        return 0;
                    }
                    self.fit();
                    true
                }
                // Also when things are to look otherwise, or to say something
                // in another language.
                WindowEvent::Resized => {
                    self.follow_language();
                    true
                }
                WindowEvent::Key(key) if key.pressed => match self.key(key) {
                    Some(chosen) => return chosen,
                    None => true,
                },
                WindowEvent::MouseMove { x, y } if self.asks_bar.dragging() => {
                    self.asks_bar.drag(x, y).is_some_and(|first| self.scroll_asks(first as isize - self.first_asked as isize))
                }
                WindowEvent::MouseMove { x, y } => {
                    let over = self.stop_at(x, y);
                    core::mem::replace(&mut self.hovered, over) != over
                }
                WindowEvent::MouseLeave => self.hovered.take().is_some(),
                WindowEvent::Wheel { delta, .. } => self.scroll_asks(delta as isize),
                WindowEvent::MouseDown { x, y, button: MouseButton::Left, .. }
                    if self.asks_bar.needed() && self.asks_bar.contains(x, y) =>
                {
                    self.asks_bar.press(x, y).is_some_and(|first| self.scroll_asks(first as isize - self.first_asked as isize))
                }
                WindowEvent::MouseUp { button: MouseButton::Left, .. } if self.asks_bar.dragging() => {
                    self.asks_bar.release();
                    false
                }
                WindowEvent::MouseDown {
                    x,
                    y,
                    button: MouseButton::Left,
                    ..
                } => match self.stop_at(x, y) {
                    Some(Stop::Tick(index)) => {
                        self.focus = Stop::Tick(index);
                        self.flip_tick(index);
                        true
                    }
                    Some(Stop::Button(index)) => {
                        self.pressed = Some(index);
                        self.focus = Stop::Button(index);
                        true
                    }
                    None => false,
                },
                WindowEvent::MouseUp {
                    x,
                    y,
                    button: MouseButton::Left,
                } => match self.pressed.take() {
                    Some(index) if self.stop_at(x, y) == Some(Stop::Button(index)) => return index,
                    Some(_) => true,
                    None => false,
                },
                _ => false,
            };
            if changed {
                self.draw();
            }
        }
    }

    /// Tells the user in the corner of the screen what the window says, unless it
    /// is in front.
    fn tell_news(&mut self) {
        let Some(news) = self.news.take().filter(|_| !self.in_front) else {
            return;
        };
        let told = notify::show(&Notification {
            title: &news.title,
            text: &news.text,
            kind: news.kind,
            argument: None,
        });
        if let Err(error) = told {
            test_line!("installer", "no notification: {}", error.message());
        }
        self.told = told.ok();
    }

    /// The user sees the window, or is done with it: the notification has
    /// nothing to say any more. They may have thrown it away before.
    fn take_news_back(&mut self) {
        if let Some(number) = self.told.take() {
            let _ = notify::withdraw(number);
        }
    }

    /// Asks the question that the heading is, with the button `action` to
    /// say yes and "Cancel" to say no, and with the boxes there are. `signed` is
    /// what there is to say about who has signed the package. Returns whether the
    /// answer was yes.
    /// `others` are the names of the programs for which this version is too old.
    fn ask(&mut self, action: &'static str, signed: Option<&'static str>, others: Vec<String>) -> bool {
        let sentence = move || {
            let signed = signed.map(|signed| format!(" {}", tr(signed))).unwrap_or_default();
            if others.is_empty() {
                return signed;
            }
            let others: Vec<&str> = others.iter().map(|name| tr_name(name)).collect();
            format!("{signed} {}", tf!("A later version is needed by {programs}.", programs = others.join(", ")))
        };
        let words = sentence();
        self.take_opened();
        self.message = Some(Box::new(move || format!("{}{}", tr(WHOLE), sentence())));
        self.warning = false;
        self.status = None;
        self.buttons = alloc::vec![action, t!("Cancel")];
        self.fit();
        // The question is told as the user reads it, the answer in English.
        let boxes: String = self.ticks.iter().map(|(words, ticked)| format!(" ({}) {}", mark(*ticked), tr(words))).collect();
        test_line!(
            "installer",
            "asks: {}{} [{} | {}]{boxes}",
            (self.heading)(),
            words,
            tr(action),
            tr("Cancel")
        );
        let chosen = self.wait();
        let ticked: String = self.ticks.iter().map(|(_, ticked)| format!(", box ({})", mark(*ticked))).collect();
        test_line!("installer", "answer: {}{ticked}", self.buttons[chosen]);
        chosen == 0
    }

    /// Asks what the maker with the key of this fingerprint is to be called on this
    /// computer. The package is no help with that, for it can say what it likes.
    /// `action` is the word on the button that goes on. Returns nothing if the user
    /// would rather not.
    fn ask_name(&mut self, key: &str, action: &'static str) -> Option<String> {
        let window = self.window.clone();
        let mut offered = String::new();
        loop {
            let text = tf!("What is this maker to be called on this computer?\nThe key is {key}.", key = key);
            let mut dialog = Dialog::prompt(tr("Trust a maker"), &text, &offered, tr(action));
            if dialog.run(&window, &mut |canvas| self.paint_behind(canvas)) != 0 {
                return None;
            }
            offered = String::from(dialog.value().trim());
            match packages::check_maker_name(&offered) {
                Ok(()) => return Some(offered),
                Err(why) => {
                    let mut dialog = Dialog::message(tr("This name cannot be used"), tr(why)).warning();
                    dialog.run(&window, &mut |canvas| self.paint_behind(canvas));
                }
            }
        }
    }

    /// Draws the window behind a panel, which is the only one to hear of what
    /// happens meanwhile.
    fn paint_behind(&mut self, canvas: &mut Canvas<'_>) {
        self.follow_language();
        self.paint(canvas);
    }

    /// Says what came of it, below the facts, and waits for "Close", or for "Next" if other packages wait.
    /// `told` is the whole of what the window says, in English and for the
    /// test scenarios; `news` is the title and the text of the notification
    /// that says it to a user who does not see the window.
    fn end(&mut self, message: Words, told: &str, warning: bool, news: (String, String)) {
        self.take_opened();
        // Whoever wants this one once more may open it again from now on.
        (self.at, self.is_over) = (None, true);
        self.message = Some(message);
        self.warning = warning;
        self.status = None;
        self.progress = None;
        self.buttons = if self.waiting.is_empty() { alloc::vec![CLOSE] } else { alloc::vec![NEXT, CLOSE] };
        self.ticks.clear();
        self.fit();
        let (title, text) = news;
        let kind = if warning { Kind::Warning } else { Kind::Info };
        self.news = Some(News { title, text, kind });
        test_line!("installer", "says: {told} [{}]", self.buttons.join(" | "));
        let chosen = self.wait();
        self.take_news_back();
        self.is_closed |= self.buttons[chosen] == CLOSE;
        test_line!("installer", "answer: {}", self.buttons[chosen]);
    }

    /// Shows what a package holds and what installing it will do.
    fn show(&mut self, package: &Rc<Package>) {
        self.package = Some(package.clone());
        self.read_about();
        let fact = |fact: fn(&Package) -> String| -> Words {
            let package = package.clone();
            Box::new(move || fact(&package))
        };
        self.facts = alloc::vec![
            Fact::new(t!("Package"), fact(|package| package.file.clone())),
            Fact::maker(package.plan.maker.clone()),
            Fact::new(t!("Goes to"), fact(|package| tf!("{folder}, and into the Menu", folder = package.plan.folder))),
            Fact::new(
                t!("Needs"),
                fact(|package| {
                    let size = locale().size_needed(package.plan.needs_bytes);
                    match package.head.files.len() {
                        1 => tf!("{size} on the volume (1 file)", size = size),
                        files => tf!("{size} on the volume ({files} files)", size = size, files = files),
                    }
                }),
            ),
            Fact::new(
                t!("Installed"),
                fact(|package| match &package.plan.replaces {
                    Some(old) => tf!("version {version}", version = old.version),
                    None => String::from(tr("not yet")),
                }),
            ),
        ];
    }

    /// Finds out what the program will be able to do, for the user to agree to.
    fn read_asks(&mut self, package: &Package) {
        self.agreement = Agreement::to(&package.file, &package.head, &package.plan);
        let Some(agreement) = &self.agreement else {
            test_line!("installer", "nobody can tell what it asks for");
            return;
        };
        let old = if agreement.is_old { " (its file does not say so)" } else { "" };
        test_line!("installer", "the program asks for: {}{old}; new are: {}", agreement.asks, agreement.agreed.new);
        if agreement.names_servers {
            let servers: Vec<String> = agreement.agreed.new_servers.shown().collect();
            test_line!("installer", "the program names servers; new are: {}", servers.join(", "));
        }
    }

    /// Says what the package is for in the language in use, if that is another
    /// one now. The package is read again only then: another size of the window
    /// asks nothing of the disk, and the file may be gone by now.
    fn follow_language(&mut self) {
        if self.language != look().language {
            self.read_about();
        }
    }

    /// Reads what the package says about its program, or else says what a
    /// package is.
    fn read_about(&mut self) {
        self.language = look().language;
        self.about = match (&self.package, &self.file) {
            (Some(package), _) => packages::about_program(&package.file, &package.head),
            // One that cannot be installed: the heading says so of its file.
            (None, Some(file)) => file.clone(),
            (None, None) => String::from(tr("A program comes as a package: a file whose name ends with .duff.")),
        };
    }
}

/// A reason as a sentence of its own: with a capital letter in front and
/// a full stop behind. The heading of the window has said what did not
/// work; the line below it only says why.
fn sentence(reason: &str) -> String {
    let mut letters = reason.chars();
    match letters.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), letters.as_str()),
        None => String::new(),
    }
}

/// The width of a box with its words.
fn tick_width(words: &'static str) -> i32 {
    widgets::TICK_BOX + 8 + font::text_width(tr(words))
}

/// How a box shows in the lines for the test scenarios.
fn mark(ticked: bool) -> char {
    if ticked { 'x' } else { ' ' }
}

/// Writes down what the user has agreed to. Without that he is asked when the program needs something.
fn keep(agreement: &Agreement, name: &str) {
    let words = agreement.told();
    match agreement.keep() {
        Ok(()) if words.is_empty() => {}
        Ok(()) => log(LogLevel::Info, &format!("Allowed {name}: {words} (when it was installed)")),
        Err(error) => {
            log(LogLevel::Warn, &format!("Installer — what {name} may do was not written down: {}", error.message()));
            test_line!("installer", "could not write down what it may do: {}", error.message());
        }
    }
}

/// The question before an installation, which the window has as its
/// heading. Where the program goes and what it takes is among the facts below
/// the heading.
fn question(package: &Package) -> String {
    let description = &package.head.description;
    let (name, version) = (tr_name(&description.name), &description.version);
    let Some(old) = &package.plan.replaces else {
        return tf!("Install {name} {version}?", name = name, version = version);
    };
    let (name, now) = (tr_name(&old.name), &old.version);
    match package.plan.order {
        Ordering::Greater => tf!("Replace {name} {now} with version {version}?", name = name, now = now, version = version),
        Ordering::Equal => tf!("Install {name} {version} again?", name = name, version = now),
        Ordering::Less => {
            tf!("Replace {name} {now} with the older version {version}?", name = name, now = now, version = version)
        }
    }
}

/// What there is to say about who has signed a package, below the question.
fn signed(plan: &Plan) -> Option<&'static str> {
    // An update has the same maker, or it would have been refused.
    let was_signed = plan.replaces.as_ref().is_some_and(|old| old.key.is_some());
    match plan.maker {
        Maker::Known { .. } => None,
        Maker::Unknown { .. } if was_signed => Some(t!("It was signed by the same unknown maker as the installed version.")),
        Maker::Unknown { .. } => Some(t!("This computer does not know who signed it.")),
        Maker::Nobody => Some(t!("It is not signed: nothing says who made it.")),
    }
}

/// The word on the button that says yes to it.
fn action(plan: &Plan) -> &'static str {
    match (&plan.replaces, plan.order) {
        (None, _) => t!("Install"),
        (Some(_), Ordering::Equal) => t!("Install again"),
        (Some(_), _) => t!("Replace"),
    }
}

/// Gives the maker of the package that was installed the name the user has chosen.
fn trust(view: &mut View, name: String, key: MakerKey) -> Result<(), Failure> {
    let trusted = packages::trust(&name, &key);
    let known = Maker::Known { name, key, added: true };
    match trusted {
        Ok(()) => {
            log(LogLevel::Ok, &format!("Installer — the maker {known} is trusted from now on"));
            test_line!("installer", "trusts {known}");
            if let Some(fact) = view.facts.iter_mut().find(|fact| fact.name == SIGNED_BY) {
                *fact = Fact::maker(known);
            }
            Ok(())
        }
        Err(why) => {
            log(LogLevel::Warn, &format!("Installer — the maker {known} could not be remembered: {why}"));
            test_line!("installer", "does not remember {known}: {why}");
            Err(why)
        }
    }
}

/// Writes to the log that a package was not installed, and why. On a computer with accounts
/// everybody can read that, and the names of files, which stand in the reason as well, are the
/// user's own affair.
fn log_refused(file: &str, why: &dyn Display) {
    if users::has_accounts() {
        log(LogLevel::Warn, "Installer — a package of the user was not installed");
    } else {
        log(LogLevel::Warn, &format!("Installer — {file} was not installed: {why}"));
    }
}

/// Adds a line to the log of the system. A copy of the Installer that is
/// not the system's own may not; it is refused everything else as well.
fn log(level: LogLevel, text: &str) {
    let _ = system::write_log(level, text);
}

/// Where the program begins: with its window, and with the package it was
/// started for, or with the question which one. Then come those that were opened meanwhile.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("The Installer shows itself in a window, and the system has given it none."));
        return 1;
    };
    let mut view = View::new(window);
    view.read_about();
    let mut file = env::arguments().next().filter(|file| !file.is_empty()).map(String::from);
    let mut code = 0;
    loop {
        if !install(&mut view, file) {
            code = 1;
        }
        // An administrator has said yes to this package, and not to the next one.
        rights::give_back();
        file = view.next();
        if file.is_none() {
            return code;
        }
        view.begin_anew();
    }
}

/// Installs a package, or the one that the user chooses. `false` if that did not work. (He may have
/// changed his mind: that is not the same.)
fn install(view: &mut View, file: Option<String>) -> bool {
    view.at = file.clone();
    view.draw();

    // An installation that did not end is undone before another begins.
    // The system does that when it starts; this is for one that failed
    // since then and could not be undone at once.
    let recovered = packages::recover().or_else(|failure| {
        // What was begun with the leave of an administrator is not put right without it. (The
        // failure is that of the last call: whether this is why is known until the next one.)
        if rights::needs_administrator(Error::NotAllowed)
            && rights::as_administrator(&Word(t!("Put right what an installation left behind"))).is_ok()
        {
            packages::recover()
        } else {
            Err(failure)
        }
    });
    match recovered {
        Ok(Recovered::Nothing) => {}
        Ok(found) => {
            log(LogLevel::Warn, &format!("Installer — {found}"));
            test_line!("installer", "{found}");
        }
        Err(failure) => {
            log(LogLevel::Warn, &format!("Installer — what an installation left behind could not be put right: {failure}"));
            test_line!("installer", "could not put right: {failure}");
            let told = format!(
                "An installation did not end, and what it left behind could not be put right: {failure}. Nothing can be installed until it is; restarting the system may help."
            );
            let news = (String::from(tr("No program can be installed right now")), sentence(&format!("{}", shown(&failure))));
            let said = Box::new(move || {
                tf!(
                    "An installation did not end, and what it left behind could not be put right: {why}. Nothing can be installed until it is; restarting the system may help.",
                    why = shown(&failure)
                )
            });
            view.end(said, &told, true, news);
            return false;
        }
    }

    let file = match file {
        Some(file) => file,
        None => {
            let window = view.window.clone();
            match pick_file(&window, &mut |canvas| view.paint_behind(canvas), false, FIRST_FOLDER, "") {
                Some(file) => file,
                None => return true,
            }
        }
    };
    view.at = Some(file.clone());
    let name = String::from(name_of(&file));
    view.file = Some(name.clone());
    view.status = Some({
        let name = name.clone();
        Box::new(move || tf!("Reading {name}...", name = name))
    });
    view.draw();

    let (makers, left_out) = packages::known_makers();
    for (path, why) in left_out {
        log(LogLevel::Warn, &format!("Installer — {path} is not believed: {why}"));
        test_line!("installer", "does not believe {path}: {why}");
    }
    let mut here = Here;
    let (head, plan) = match packages::check_file(&mut here, &file, &makers) {
        Ok(found) => found,
        Err(refusal) => {
            log_refused(&file, &refusal);
            test_line!("installer", "refused {file}: {refusal}");
            view.heading = text(t!("This package cannot be installed"));
            view.read_about();
            let told = format!("{name} cannot be installed: {refusal}. Nothing was changed.");
            let why = move || sentence(&format!("{}", shown(&refusal)));
            let news = (String::from(tr("This package cannot be installed")), why());
            view.end(Box::new(move || format!("{} {}", why(), tr("Nothing was changed."))), &told, true, news);
            return false;
        }
    };
    let package = Rc::new(Package { file, head, plan });
    view.show(&package);
    let Package { file, head, plan } = &*package;
    let description = &head.description;
    test_line!(
        "installer",
        "{file} holds {} {} ({}), {} {}, for {}",
        description.name,
        description.version,
        description.id,
        head.files.len(),
        if head.files.len() == 1 { "file" } else { "files" },
        plan.folder
    );
    test_line!("installer", "signed by {}", plan.maker);
    view.read_asks(&package);
    view.heading = {
        let package = package.clone();
        Box::new(move || question(&package))
    };
    // A maker is trusted if the user says so, and not by leaving things as they
    // are.
    if let Maker::Unknown { .. } = plan.maker {
        view.ticks.push((TRUST, false));
    }
    // A program that is new gets a shortcut on the desktop unless the user
    // says no. One that takes the place of a version leaves the desktop as
    // the user has it.
    if plan.replaces.is_none() {
        view.ticks.push((ON_DESKTOP, true));
    }
    let trusted = loop {
        if !view.ask(action(plan), signed(plan), plan.leaves_without.clone()) {
            test_line!("installer", "left {file} alone");
            return true;
        }
        let to_trust = plan.maker.key().filter(|_| view.is_ticked(TRUST));
        let trusted = match to_trust {
            Some(key) => match view.ask_name(&fingerprint(key), action(plan)) {
                Some(name) => Some((name, *key)),
                // Whoever thinks better of it is asked the whole question again.
                None => continue,
            },
            None => None,
        };
        // The folder of the programs, the Menu and the makers are everybody's. One question
        // for all of it, before anything is written.
        let (name, version) = (Name(&description.name), Plain(&description.version));
        let wish = match trusted {
            Some(_) => said!("Install {name} {version}, and trust its maker from now on", name = name, version = version),
            None => said!("Install {name} {version}", name = name, version = version),
        };
        // Without the panel in which the maker got a name, should there be a question now.
        view.draw();
        // If it is not allowed for another reason, such as that this is not the Installer of the
        // system, asking again is no help: installing it says why.
        if rights::as_administrator(&wish) != Err(Error::Cancelled) {
            break trusted;
        }
        // Nobody has allowed it: the question stands there as it was.
        test_line!("installer", "no administrator has allowed it");
    };
    let on_desktop = view.is_ticked(ON_DESKTOP);

    view.heading = {
        let package = package.clone();
        Box::new(move || {
            let Description { name, version, .. } = &package.head.description;
            tf!("Installing {name} {version}", name = tr_name(name), version = version)
        })
    };
    view.message = None;
    view.status = Some(text(t!("Installing...")));
    view.progress = Some((0, head.bytes));
    view.draw();
    let all = head.bytes;
    let result = packages::install_file(&mut here, file, head, plan, |copying, copied| {
        view.progress = Some((copied, all));
        view.status = Some({
            let copying = String::from(copying);
            Box::new(move || tf!("Copying {file}", file = copying))
        });
        test_line!("installer", "copying {copying}: {copied} of {all} bytes");
        view.draw();
    });
    view.progress = None;
    match result {
        Ok(aside) => {
            // Who has done it is everybody's business where there are users, and what his files are
            // called is not.
            let whence = users::signed_in().map_or_else(|| format!("from {file}"), |user| format!("by {}", user.name));
            let done = match &plan.replaces {
                Some(old) => format!(
                    "Replaced {} {} with {} {} in {} ({whence})",
                    old.name, old.version, description.name, description.version, plan.folder
                ),
                None => format!(
                    "Installed {} {} in {} ({whence})",
                    description.name, description.version, plan.folder
                ),
            };
            let signed_by = match plan.maker {
                Maker::Nobody => String::new(),
                _ => format!(", signed by {}", plan.maker),
            };
            log(LogLevel::Ok, &format!("{done}{signed_by}"));
            if let Some(agreement) = &view.agreement {
                keep(agreement, &description.name);
            }
            test_line!("installer", "installed {} {} in {}", description.id, description.version, plan.folder);
            if let Some(installed) = view.facts.last_mut() {
                let version = description.version.clone();
                installed.words = Box::new(move || tf!("version {version}", version = version));
            }
            let not_trusted = trusted.and_then(|(name, key)| trust(view, name, key).err());
            let placed = on_desktop.then(|| {
                shortcut::place(&mut Disk, standard::FOLDER, &description.name, &Shortcut::to_program(&description.id))
            });
            // The Menu of safe mode has the programs of the system alone.
            let is_safe = boot::info().is_ok_and(|info| info.safe);
            let in_menu = if is_safe { t!("Safe mode does not show it in the Menu.") } else { t!("It is in the Menu now.") };
            let (found, told): (Words, String) = match placed {
                Some(Ok(link)) => {
                    test_line!("installer", "put {} on the desktop as {link}", description.id);
                    let both = if is_safe {
                        t!("It is on the desktop now. Safe mode does not show it in the Menu.")
                    } else {
                        t!("It is in the Menu and on the desktop now.")
                    };
                    (text(both), String::from(both))
                }
                Some(Err(error)) => {
                    let logged = widgets::explain_in_english(error);
                    log(
                        LogLevel::Warn,
                        &format!("Installer — no shortcut to {} could be put on the desktop: {logged}", description.name),
                    );
                    test_line!("installer", "no shortcut on the desktop: {logged}");
                    (
                        Box::new(move || {
                            tf!(
                                "{menu} A shortcut could not be put on the desktop. {why}",
                                menu = tr(in_menu),
                                why = widgets::explain(error)
                            )
                        }),
                        format!("{in_menu} A shortcut could not be put on the desktop. {logged}"),
                    )
                }
                None => (text(in_menu), String::from(in_menu)),
            };
            let (found, told): (Words, String) = match not_trusted {
                Some(why) => {
                    let told = format!("{told} Its maker could not be remembered: {why}.");
                    let both =
                        move || tf!("{done} Its maker could not be remembered: {why}.", done = found(), why = shown(&why));
                    (Box::new(both), told)
                }
                None => (found, told),
            };
            let (found, told): (Words, String) = match aside {
                Some(Aside { to, .. }) => {
                    let told = format!("{told} What an earlier program had saved under the same name is in {to} now.");
                    let both = move || {
                        tf!("{done} What an earlier program had saved under the same name is in {folder} now.", done = found(), folder = to)
                    };
                    (Box::new(both), told)
                }
                None => (found, told),
            };
            let heading = {
                let package = package.clone();
                move || {
                    let Description { name, version, .. } = &package.head.description;
                    tf!("{name} {version} is installed", name = tr_name(name), version = version)
                }
            };
            let title = heading();
            view.heading = Box::new(heading);
            let told = format!("{} {} is installed. {told}", description.name, description.version);
            view.end(found, &told, false, (title, String::from(tr(in_menu))));
            true
        }
        Err(error) => {
            log_refused(file, &error);
            test_line!("installer", "failed {file}: {error}");
            let heading = {
                let package = package.clone();
                move || {
                    let Description { name, version, .. } = &package.head.description;
                    tf!("{name} {version} was not installed", name = tr_name(name), version = version)
                }
            };
            let told = format!("{} could not be installed: {error}.", description.name);
            let why = move || sentence(&format!("{}", shown(&error)));
            let news = (heading(), why());
            view.heading = Box::new(heading);
            view.end(Box::new(why), &told, true, news);
            false
        }
    }
}
