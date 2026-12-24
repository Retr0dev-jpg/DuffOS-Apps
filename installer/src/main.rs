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
//! lies over what the user is asked to decide about. The
//! program then goes to a folder of its own, `/Apps/<its name>`, and into
//! the Menu, and a shortcut to it on the desktop unless the user clears
//! the box that offers it. A version that is installed already is
//! replaced, after a question, and the desktop stays as it is. Programs
//! are taken off again in Settings, under "Apps".
//!
//! When an installation has ended, well or badly, and the user is at work in
//! another window by then, a notification says so.
//!
//! A package is not signed. Its sums show that it arrived as it was made,
//! not who made it, and every question the Installer asks says so.
//!
//! What the window says is put together whenever it is drawn, for the user may
//! choose another language meanwhile. What the package says of its program is in
//! the language of the user if the package brings it.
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

use duffos_desk::shortcut::{self, Shortcut};
use duffos_desk::standard;
use duffos_sdk::appearance::{Language, look};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H, CELL_W};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch, pick_file};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{locale, shown, t, tf, tr, tr_name};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::packages::{self, Description, Head, Here, Plan, Recovered};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::{boot, env, println, test_line};
use files::Disk;

duffos_sdk::program! {
    main: main,
    id: "installer",
    name: "Installer",
    version: env!("CARGO_PKG_VERSION"),
    window: "540x320",
    window_min: "540x300",
    icon: "package",
    single: "yes",
    opens: "duff",
}

const TITLE: &str = t!("Installer");
/// Where the panel that asks for a package begins.
const FIRST_FOLDER: &str = "/Home";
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
/// What every question ends with: the sums of a package guard against
/// damage, not against a package that somebody made to do harm.
const NOT_SIGNED: &str = t!("Packages are not signed: nothing says who made this one.");
/// What the box says that the question about a new program has.
const ON_DESKTOP: &str = t!("Put a shortcut on the desktop");

/// Something the window says, in the language that is in use when it is asked.
type Words = Box<dyn Fn() -> String>;

/// A text that is always the same.
fn text(text: &'static str) -> Words {
    Box::new(move || String::from(tr(text)))
}

/// A size in words: "120 KB".
fn size_words(bytes: u64) -> String {
    match bytes {
        0..1024 => tf!("{count} bytes", count = bytes),
        1024..0x10_0000 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{} MB", locale().decimal(bytes / 0x10_0000 * 10 + bytes % 0x10_0000 * 10 / 0x10_0000)),
    }
}

/// The last name of a path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// One of the things at the bottom of the window that the mouse presses
/// and the keyboard goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// A button, by its number from the left.
    Button(usize),
    /// The box that can be ticked.
    Tick,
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
    /// What is known of the package, each with its name in front.
    facts: Vec<(&'static str, Words)>,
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
    /// The box at the lower left: its words, and whether it is ticked.
    tick: Option<(&'static str, bool)>,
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

    /// Where the box and its words are: at the lower left, on the line of
    /// the buttons and no further than where they begin.
    fn tick_rect(&self, bounds: Rect) -> Option<Rect> {
        let (words, _) = self.tick?;
        let buttons = self.button_rects(bounds);
        let most = buttons.first().map_or(bounds.w - INSET, |first| first.x - 2 * BUTTON_GAP) - INSET;
        let width = (widgets::TICK_BOX + 8 + font::text_width(tr(words))).min(most);
        let y = bounds.h - INSET - theme::CONTROL_HEIGHT + (theme::CONTROL_HEIGHT - widgets::TICK_LINE) / 2;
        Some(Rect::new(INSET, y, width, widgets::TICK_LINE))
    }

    /// What a point of the window is on, of the things that can be pressed.
    fn stop_at(&self, x: i32, y: i32) -> Option<Stop> {
        let bounds = self.bounds();
        if self.tick_rect(bounds).is_some_and(|rect| rect.contains(x, y)) {
            return Some(Stop::Tick);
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
        let names = self.facts.iter().map(|(name, _)| font::text_width(tr(name))).max().unwrap_or(0) + NAMES_GAP;
        for (name, fact) in &self.facts {
            painter.text(INSET, y, tr(name), theme::TEXT_MUTED);
            painter.text(INSET + names, y, &fit(&fact(), bounds.w - 2 * INSET - names), theme::TEXT);
            y += LINE;
        }

        // Below the facts and above the buttons: how far the copying is,
        // or what the window has to say.
        let top = y + 8;
        let bottom = bounds.h - INSET - theme::CONTROL_HEIGHT - 12;
        let status = self.status.as_ref().map(|status| status()).unwrap_or_default();
        if let Some((done, all)) = self.progress {
            let bar = Rect::new(INSET, top + 4, bounds.w - 2 * INSET, 8);
            painter.round(bar, 4, theme::DIVIDER);
            // A package of empty files is copied as soon as it is begun.
            let filled = (bar.w as u64 * done.min(all)).checked_div(all).map_or(bar.w, |filled| filled as i32);
            painter.round(Rect::new(bar.x, bar.y, filled.clamp(8, bar.w.max(8)), bar.h), 4, theme::ACCENT_MARK);
            painter.text(INSET, bar.bottom() + 10, &fit(&status, bounds.w - 2 * INSET), theme::TEXT_MUTED);
        } else if let Some(message) = &self.message {
            let sign = if self.warning { Icon::Warning } else { Icon::Info };
            let side = icons::SMALL as i32;
            painter.icon(sign, icons::SMALL, INSET, top + (MESSAGE_LINE - side) / 2, theme::ACCENT);
            let left = INSET + side + 8;
            let mut lines = widgets::wrap(&message(), cells(bounds.w - left - INSET));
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

        // The box at the lower left, the buttons at the lower right. They
        // cannot be used while the files are copied.
        let busy = self.progress.is_some();
        if let (Some((words, ticked)), Some(rect)) = (self.tick, self.tick_rect(bounds)) {
            let hovered = !busy && self.hovered == Some(Stop::Tick);
            widgets::tick_box(&mut painter, rect, rect.right(), tr(words), ticked, hovered, !busy && self.focus == Stop::Tick);
        }
        for (index, rect) in self.button_rects(bounds).into_iter().enumerate() {
            let look = if index == 0 { Look::Primary } else { Look::Plain };
            let touch = Touch::new(self.hovered == Some(Stop::Button(index)), self.pressed == Some(index))
                .focused(self.focus == Stop::Button(index) && self.buttons.len() > 1)
                .disabled(busy);
            widgets::button(&mut painter, rect, tr(self.buttons[index]), look, touch);
        }
    }

    fn draw(&self) {
        if let Some(file) = &self.file {
            self.window.set_title(&format!("{file} - {}", tr(TITLE)));
        }
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// Ticks the box, or clears it.
    fn flip_tick(&mut self) {
        if let Some((_, ticked)) = &mut self.tick {
            *ticked = !*ticked;
            test_line!("installer", "box ({})", mark(*ticked));
        }
    }

    /// What a key does. Returns the number of the button it presses, if it
    /// presses one.
    fn key(&mut self, key: KeyEvent) -> Option<usize> {
        let last = self.buttons.len().checked_sub(1)?;
        match (key.key, self.focus) {
            (Key::Escape, _) => return Some(last),
            // On the box, Enter is the first button.
            (Key::Enter, Stop::Tick) => return Some(0),
            (Key::Enter | Key::Character(' '), Stop::Button(index)) => return Some(index),
            (Key::Character(' '), Stop::Tick) => self.flip_tick(),
            // From button to button, and then to the box.
            (Key::Tab, focus) => {
                let mut stops: Vec<Stop> = (0..=last).map(Stop::Button).collect();
                if self.tick.is_some() {
                    stops.push(Stop::Tick);
                }
                let at = stops.iter().position(|stop| *stop == focus).unwrap_or(0);
                let next = if key.modifiers.shift { at + stops.len() - 1 } else { at + 1 };
                self.focus = stops[next % stops.len()];
            }
            (Key::Left | Key::Up, Stop::Button(index)) => self.focus = Stop::Button(index.saturating_sub(1)),
            (Key::Right | Key::Down, Stop::Button(index)) => self.focus = Stop::Button((index + 1).min(last)),
            _ => {}
        }
        None
    }

    /// Waits until the user has pressed one of the buttons, and returns
    /// its number. A window that is closed is the last button.
    fn wait(&mut self) -> usize {
        let last = self.buttons.len().saturating_sub(1);
        self.focus = Stop::Button(0);
        self.hovered = None;
        self.pressed = None;
        self.draw();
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
            let changed = match event {
                WindowEvent::Focus(in_front) => {
                    self.in_front = in_front;
                    if in_front {
                        self.take_news_back();
                    }
                    false
                }
                WindowEvent::Close | WindowEvent::CloseRequest => return last,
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
                WindowEvent::MouseMove { x, y } => {
                    let over = self.stop_at(x, y);
                    core::mem::replace(&mut self.hovered, over) != over
                }
                WindowEvent::MouseLeave => self.hovered.take().is_some(),
                WindowEvent::MouseDown {
                    x,
                    y,
                    button: MouseButton::Left,
                    ..
                } => match self.stop_at(x, y) {
                    Some(Stop::Tick) => {
                        self.focus = Stop::Tick;
                        self.flip_tick();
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
    /// say yes and "Cancel" to say no, and with a box at the lower left if
    /// `tick` names one. Returns whether the answer was yes, and whether
    /// the box was ticked then.
    fn ask(&mut self, action: &'static str, tick: Option<&'static str>) -> (bool, bool) {
        self.message = Some(Box::new(|| format!("{} {}", tr(WHOLE), tr(NOT_SIGNED))));
        self.warning = false;
        self.status = None;
        self.buttons = alloc::vec![action, t!("Cancel")];
        self.tick = tick.map(|words| (words, true));
        // The question is told as the user reads it, the answer in English.
        test_line!(
            "installer",
            "asks: {} {} [{} | {}]{}",
            (self.heading)(),
            tr(NOT_SIGNED),
            tr(action),
            tr("Cancel"),
            self.tick.map(|(words, ticked)| format!(" ({}) {}", mark(ticked), tr(words))).unwrap_or_default()
        );
        let chosen = self.wait();
        let ticked = self.tick.is_some_and(|(_, ticked)| ticked);
        match self.tick {
            Some(_) => test_line!("installer", "answer: {}, box ({})", self.buttons[chosen], mark(ticked)),
            None => test_line!("installer", "answer: {}", self.buttons[chosen]),
        }
        (chosen == 0, ticked)
    }

    /// Says what came of it, below the facts, and waits for "Close".
    /// `told` is the whole of what the window says, in English and for the
    /// test scenarios; `news` is the title and the text of the notification
    /// that says it to a user who does not see the window.
    fn end(&mut self, message: Words, told: &str, warning: bool, news: (String, String)) {
        self.message = Some(message);
        self.warning = warning;
        self.status = None;
        self.progress = None;
        self.buttons = alloc::vec![t!("Close")];
        self.tick = None;
        let (title, text) = news;
        let kind = if warning { Kind::Warning } else { Kind::Info };
        self.news = Some(News { title, text, kind });
        test_line!("installer", "says: {told} [Close]");
        self.wait();
        self.take_news_back();
        test_line!("installer", "answer: Close");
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
            (t!("Package"), fact(|package| package.file.clone())),
            (t!("Goes to"), fact(|package| tf!("{folder}, and into the Menu", folder = package.plan.folder))),
            (
                t!("Needs"),
                fact(|package| {
                    let size = size_words(package.plan.needs_bytes);
                    match package.head.files.len() {
                        1 => tf!("{size} on the volume (1 file)", size = size),
                        files => tf!("{size} on the volume ({files} files)", size = size, files = files),
                    }
                }),
            ),
            (
                t!("Installed"),
                fact(|package| match &package.plan.replaces {
                    Some(old) => tf!("version {version}", version = old.version),
                    None => String::from(tr("not yet")),
                }),
            ),
        ];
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

/// How a box shows in the lines for the test scenarios.
fn mark(ticked: bool) -> char {
    if ticked { 'x' } else { ' ' }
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

/// The word on the button that says yes to it.
fn action(plan: &Plan) -> &'static str {
    match (&plan.replaces, plan.order) {
        (None, _) => t!("Install"),
        (Some(_), Ordering::Equal) => t!("Install again"),
        (Some(_), _) => t!("Replace"),
    }
}

/// Adds a line to the log of the system. A copy of the Installer that is
/// not the system's own may not; it is refused everything else as well.
fn log(level: LogLevel, text: &str) {
    let _ = system::write_log(level, text);
}

/// Where the program begins: with its window, and with the package it was
/// started for, or with the question which one.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("The Installer shows itself in a window, and the system has given it none."));
        return 1;
    };
    let mut view = View {
        window,
        file: None,
        package: None,
        heading: text(t!("Install a program")),
        about: String::new(),
        language: Language::ENGLISH,
        facts: Vec::new(),
        message: None,
        warning: false,
        status: None,
        progress: None,
        buttons: Vec::new(),
        tick: None,
        focus: Stop::Button(0),
        hovered: None,
        pressed: None,
        in_front: true,
        news: None,
        told: None,
    };
    view.read_about();
    view.draw();

    // An installation that did not end is undone before another begins.
    // The system does that when it starts; this is for one that failed
    // since then and could not be undone at once.
    match packages::recover() {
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
            return 1;
        }
    }

    let argument = env::arguments().next().filter(|file| !file.is_empty()).map(String::from);
    let file = match argument {
        Some(file) => file,
        None => {
            let window = view.window.clone();
            let mut behind = |canvas: &mut Canvas<'_>| {
                view.follow_language();
                view.paint(canvas);
            };
            match pick_file(&window, &mut behind, false, FIRST_FOLDER, "") {
                Some(file) => file,
                None => return 0,
            }
        }
    };
    let name = String::from(name_of(&file));
    view.file = Some(name.clone());
    view.status = Some({
        let name = name.clone();
        Box::new(move || tf!("Reading {name}...", name = name))
    });
    view.draw();

    let mut here = Here;
    let (head, plan) = match packages::check_file(&mut here, &file) {
        Ok(found) => found,
        Err(refusal) => {
            log(LogLevel::Warn, &format!("Installer — {file} was not installed: {refusal}"));
            test_line!("installer", "refused {file}: {refusal}");
            view.heading = text(t!("This package cannot be installed"));
            view.read_about();
            let told = format!("{name} cannot be installed: {refusal}. Nothing was changed.");
            let why = move || sentence(&format!("{}", shown(&refusal)));
            let news = (String::from(tr("This package cannot be installed")), why());
            view.end(Box::new(move || format!("{} {}", why(), tr("Nothing was changed."))), &told, true, news);
            return 1;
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
    view.heading = {
        let package = package.clone();
        Box::new(move || question(&package))
    };
    // A program that is new gets a shortcut on the desktop unless the user
    // says no. One that takes the place of a version leaves the desktop as
    // the user has it.
    let (yes, on_desktop) = view.ask(action(plan), plan.replaces.is_none().then_some(ON_DESKTOP));
    if !yes {
        test_line!("installer", "left {file} alone");
        return 0;
    }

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
        Ok(()) => {
            let done = match &plan.replaces {
                Some(old) => format!(
                    "Replaced {} {} with {} {} in {} (from {file})",
                    old.name, old.version, description.name, description.version, plan.folder
                ),
                None => format!(
                    "Installed {} {} in {} (from {file})",
                    description.name, description.version, plan.folder
                ),
            };
            log(LogLevel::Ok, &done);
            test_line!("installer", "installed {} {} in {}", description.id, description.version, plan.folder);
            view.facts[3].1 = {
                let version = description.version.clone();
                Box::new(move || tf!("version {version}", version = version))
            };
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
            0
        }
        Err(error) => {
            log(LogLevel::Warn, &format!("Installer — {file} was not installed: {error}"));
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
            1
        }
    }
}
