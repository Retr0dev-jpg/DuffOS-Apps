//! Backup: a program of the system that keeps files as they were at different times, on another
//! disk, and puts them back.
//!
//! It is the window of `duffos_backup`, which makes the backups, keeps, checks and restores them.
//! What is here shows, asks and waits.
//!
//! * A computer without accounts backs up the files of the one who uses it. With accounts each
//!   user backs up their own, with their own rights, and an administrator those of everybody.
//! * Nothing is written to a disk without somebody having chosen it, and later only if the number
//!   that was written beside the backups is still there ([`place`]).
//! * When a backup is due the desktop starts the program with `--due` ([`due`]); then it has no
//!   window and says in a notice what has come of it. At the prompt it has options ([`console`]).
//! * One at a time in all of the system ([`lock`]).
//!
//! All work is done on other threads, so the window answers while a slow disk makes everybody
//! wait.

#![no_std]
#![no_main]

extern crate alloc;

mod acts;
mod browse;
mod console;
mod due;
mod lock;
mod pages;
mod place;
mod tree;
mod words;
mod work;

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_backup::{Name, Scope};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::widgets::Scrollbar;
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::notify;
use duffos_sdk::volumes::{Asked, Volume};
use duffos_sdk::{env, files, println, process, test_line};

use acts::{Doing, Menu, Preparing};
use browse::Browse;
use place::{Found, Here, Opening};
use work::Running;

/// The picture of the program: a safe with a clock in its door.
const ICON: &str = "#2E7D8C block 6 8 52 48 9; #FFFFFF disc 32 32 16; #2E7D8C disc 32 32 12; #FFFFFF line 32 24 32 33 4, line 32 33 39 37 4";

duffos_sdk::program! {
    main: main,
    id: "backup",
    name: "Backup",
    version: env!("CARGO_PKG_VERSION"),
    window: "660x500",
    window_min: "520x380",
    window_when_read: "no",
    icon: ICON,
    single: "yes",
    about: "Keeps copies of your files on another disk, and puts them back.",
}

/// The code of a program that has not done all it was asked for.
const NOT_ALL: i32 = 1;
/// The code of a program that has not understood what it was asked for.
const NOT_UNDERSTOOD: i32 = 2;

/// How long the program waits before it looks whether anything has changed.
const LOOK_AGAIN_MS: u64 = 1500;
/// How often it looks how far something is.
const FOLLOW_MS: u64 = 150;
/// How long a question waits for what is new behind it.
const SOON_MS: u64 = 500;

/// Which page the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// What is chosen, and the backups there are.
    Main,
    /// The folders that are backed up.
    Folders,
    /// What is in a backup.
    Browse,
    Working,
}

/// What can be pressed, or has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// Each opens a menu: whose files, which disk, how often.
    Whose,
    Target,
    Every,
    /// Opens the page with the folders.
    Folders,
    /// One folder up.
    Up,
    /// The list of the page.
    List,
    /// A button at the lower right, by its number from the left.
    Button(usize),
}

/// What a thread has found out about the disks.
struct Look {
    here: Here,
    found: Found,
    /// The volumes that can be chosen, and whether another Backup is at work.
    volumes: Vec<Volume>,
    is_busy: bool,
}

struct App {
    window: Rc<Window>,
    page: Page,
    here: Here,
    found: Found,
    volumes: Vec<Volume>,
    /// The ones that the menu for the disk was opened with: there can be others by the time
    /// one of them is chosen.
    offered: Vec<Volume>,
    /// Another Backup works, the one that the desktop has started.
    is_busy: bool,
    looking: Option<Asked<Look>>,
    has_looked: bool,
    /// Something else was chosen since the look began, and it has to be looked at once more.
    again: bool,
    /// What the next look does about the disk with the backups, if it is closed. It opens it when
    /// somebody has just asked for that. Otherwise it was closed by somebody, and that is how it
    /// stays.
    opening: Opening,
    /// How many changes there had been to any volume by then.
    generation: u64,
    /// The folders as they are on their page.
    folders: Vec<String>,
    browse: Option<Browse>,
    preparing: Option<Preparing>,
    running: Option<(Running, Doing)>,
    /// What came of the last thing that was done, until something else is.
    said: String,
    /// The marked line of the list of the page, and how many are above those in view.
    mark: usize,
    above: usize,
    /// The same of the page that the work was begun on.
    kept: (usize, usize),
    bar: Scrollbar,
    focus: Stop,
    hovered: Option<(Stop, usize)>,
    pressed: Option<Stop>,
    menu: Menu,
    in_front: bool,
    /// The notice that says what came of something to somebody who works elsewhere.
    told: Option<u32>,
}

impl App {
    /// Looks at the disks, on a thread of its own.
    fn look(&mut self) {
        if self.looking.is_some() {
            self.again = true;
            return;
        }
        self.generation = files::generation();
        let is_everybodys = self.here.scope == Scope::Everybody;
        let opening = core::mem::take(&mut self.opening);
        let poster = self.window.poster();
        let look = move || {
            let here = Here::read(is_everybodys);
            let found = here.look(opening);
            let volumes = duffos_sdk::volumes::for_people(duffos_sdk::volumes::list().unwrap_or_default());
            Look { here, found, volumes, is_busy: lock::is_taken() }
        };
        self.looking = Some(Asked::send(look, move || {
            let _ = poster.post(0);
        }));
    }

    /// Shows what a look has found, once it is over or at most this long from now. Returns
    /// whether that is something else.
    fn take_look(&mut self, milliseconds: u64) -> bool {
        let Some(look) = self.looking.as_mut().and_then(|looking| looking.answer(milliseconds)) else {
            return false;
        };
        self.looking = None;
        // It is of the time before: whose files it is about, or where they go, may be something
        // else by now, and would be again what it was.
        if core::mem::take(&mut self.again) {
            self.look();
            return false;
        }
        self.show(look)
    }

    /// The backups, the last one first, as the list has them.
    fn backups(&self) -> impl DoubleEndedIterator<Item = &Name> + ExactSizeIterator {
        self.found.backups.iter().rev()
    }

    /// Shows what was found. Returns whether that is something else.
    fn show(&mut self, look: Look) -> bool {
        let is_first = !core::mem::replace(&mut self.has_looked, true);
        let is_new = is_first
            || (&look.here, &look.found, look.is_busy) != (&self.here, &self.found, self.is_busy)
            || look.volumes != self.volumes;
        // The marked backup stays the marked one while others come and go.
        let marked = (self.page == Page::Main).then(|| self.backups().nth(self.mark).copied()).flatten();
        (self.here, self.found, self.volumes, self.is_busy) = (look.here, look.found, look.volumes, look.is_busy);
        if let Some(place) = marked.and_then(|marked| self.backups().position(|name| *name == marked)) {
            self.mark = place;
        }
        if is_new && self.page == Page::Main {
            self.keep_in_view();
            self.tell();
        }
        is_new
    }

    /// Whether what is shown may not be so any more.
    fn has_changed(&mut self) -> bool {
        files::generation() != self.generation || lock::is_taken() != self.is_busy
    }

    fn go_to(&mut self, page: Page) {
        let from = core::mem::replace(&mut self.page, page);
        (self.mark, self.above) = (0, 0);
        self.hovered = None;
        self.focus = match page {
            // The keyboard is where it was before.
            Page::Main if from == Page::Folders => Stop::Folders,
            Page::Main | Page::Folders | Page::Browse => Stop::List,
            Page::Working => Stop::Button(0),
        };
        self.keep_focus();
        self.tell();
    }

    // --- What the person does ----------------------------------------------------

    /// What had the keyboard may not be there any more.
    fn keep_focus(&mut self) {
        let stops = self.stops(self.bounds());
        if !stops.iter().any(|(stop, _)| *stop == self.focus)
            && let Some((first, _)) = stops.iter().rev().find(|(stop, _)| matches!(stop, Stop::Button(_))).or(stops.first())
        {
            self.focus = *first;
        }
    }

    /// Presses a button, or what opens a menu.
    fn press(&mut self, stop: Stop) {
        match stop {
            Stop::Whose => self.open_whose(),
            Stop::Target => self.open_targets(),
            Stop::Every => self.open_every(),
            Stop::Folders => {
                self.folders = self.here.scope.paths(&self.here.choice.folders);
                self.go_to(Page::Folders);
            }
            Stop::Up => self.go_up(),
            Stop::Button(index) => {
                if let Some(&(act, _, true)) = self.buttons().get(index) {
                    self.act(act);
                }
            }
            Stop::List => {}
        }
    }

    fn mark(&mut self, place: usize) {
        let place = place.min(self.lines().saturating_sub(1));
        if place != self.mark {
            self.mark = place;
            self.said.clear();
            self.keep_in_view();
            self.tell_marked();
        }
    }

    fn key(&mut self, key: KeyEvent) {
        let stops = self.stops(self.bounds());
        match (key.key, self.focus) {
            (Key::Tab, focus) if !stops.is_empty() => {
                let step = if key.modifiers.shift { stops.len() - 1 } else { 1 };
                let at = stops.iter().position(|(stop, _)| *stop == focus);
                self.focus = stops[at.map_or(0, |at| (at + step) % stops.len())].0;
            }
            (Key::Escape, _) => self.escape(),
            (Key::Function(5), _) if self.page == Page::Main => {
                self.opening = Opening::Asking;
                self.look();
            }
            (Key::Backspace, _) if self.page == Page::Browse => self.go_up(),
            (Key::Up, _) if key.modifiers.alt && self.page == Page::Browse => self.go_up(),
            (Key::Enter, Stop::List) => self.open_line(),
            (Key::Delete, Stop::List) => self.delete_line(),
            (Key::Function(10), Stop::List) if key.modifiers.shift => self.open_line_menu(None),
            (Key::Enter | Key::Character(' '), stop) => self.press(stop),
            (Key::Down, Stop::Whose | Stop::Target | Stop::Every) => self.press(self.focus),
            (Key::Left | Key::Right, Stop::Button(index)) => {
                let is_next = |stop: &&(Stop, _)| match (key.key, stop.0) {
                    (Key::Left, Stop::Button(other)) => other < index,
                    (_, Stop::Button(other)) => other > index,
                    _ => false,
                };
                let next = if key.key == Key::Left { stops.iter().rev().find(is_next) } else { stops.iter().find(is_next) };
                self.focus = next.map_or(self.focus, |(stop, _)| *stop);
            }
            (moves, Stop::List) => {
                if let Some(to) = moved(moves, self.mark, self.lines(), self.lines_in_view()) {
                    self.mark(to);
                }
            }
            _ => {}
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32, clicks: u8) {
        if self.bar.contains(x, y) {
            self.above = self.bar.press(x, y).unwrap_or(self.above);
            return;
        }
        let Some((stop, place)) = self.at(x, y) else {
            return;
        };
        self.focus = stop;
        self.pressed = Some(stop);
        if stop == Stop::List {
            self.mark(place);
            if clicks == 2 {
                self.open_line();
            }
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        self.bar.release();
        if let Some(pressed) = self.pressed.take()
            && self.at(x, y).is_some_and(|(stop, _)| stop == pressed)
        {
            self.press(pressed);
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) -> bool {
        if self.bar.dragging() {
            self.above = self.bar.drag(x, y).unwrap_or(self.above);
            return true;
        }
        let over = self.at(x, y);
        core::mem::replace(&mut self.hovered, over) != over
    }

    /// Something happened. Returns whether the program is over.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close => {
                // Whatever is half done can stay so: the next backup goes on from there. But it
                // is better to be told than to be cut off.
                if let Some((running, _)) = self.running.take() {
                    running.stop();
                    let _ = running.end();
                }
                return true;
            }
            WindowEvent::CloseRequest => {
                if self.running.is_none() {
                    return true;
                }
                if !self.ask_to_stop() {
                    return false;
                }
            }
            WindowEvent::Posted(_) => {
                if !self.follow() {
                    return false;
                }
            }
            WindowEvent::Focus(in_front) => {
                self.in_front = in_front;
                if let Some(number) = self.told.take_if(|_| in_front) {
                    let _ = notify::withdraw(number);
                }
                return false;
            }
            WindowEvent::Resized => self.keep_in_view(),
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseMove { x, y } => {
                if !self.mouse_move(x, y) {
                    return false;
                }
            }
            WindowEvent::MouseLeave => self.hovered = None,
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, clicks, .. } => self.mouse_down(x, y, clicks),
            WindowEvent::MouseDown { x, y, button: MouseButton::Right, .. } => {
                if let Some((Stop::List, place)) = self.at(x, y) {
                    self.focus = Stop::List;
                    self.mark(place);
                    self.open_line_menu(Some((x, y)));
                }
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => self.mouse_up(x, y),
            WindowEvent::Wheel { delta, .. } => self.above = self.above.saturating_add_signed(3 * delta as isize),
            WindowEvent::Menu(Some(id)) => self.menu_chosen(id),
            _ => return false,
        }
        self.keep_focus();
        self.draw();
        false
    }

    /// Looks whether the other threads have something to tell. Returns whether the window has
    /// something else to show for it.
    fn follow(&mut self) -> bool {
        let mut is_new = self.running.is_some();
        is_new |= self.take_look(0);
        is_new |= self.follow_preparing();
        self.follow_work();
        self.keep_focus();
        is_new
    }

    fn run(&mut self) {
        self.look();
        self.draw();
        loop {
            let is_waiting = self.looking.is_some() || self.running.is_some() || self.preparing.is_some();
            match self.window.next_event_timeout(if is_waiting { FOLLOW_MS } else { LOOK_AGAIN_MS }) {
                Some(event) => {
                    if self.handle(event) {
                        return;
                    }
                }
                None if is_waiting => {
                    if self.follow() {
                        self.draw();
                    }
                }
                None if self.has_changed() => self.look(),
                None => {}
            }
        }
    }
}

/// Where a key leads to in a list with `count` lines, of which `in_view` are seen.
fn moved(key: Key, from: usize, count: usize, in_view: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match key {
        Key::Up => from.saturating_sub(1),
        Key::Down => (from + 1).min(last),
        Key::PageUp => from.saturating_sub(in_view),
        Key::PageDown => (from + in_view).min(last),
        Key::Home => 0,
        Key::End => last,
        _ => return None,
    })
}

fn main() -> i32 {
    let arguments: Vec<&str> = env::arguments().filter(|word| !word.is_empty()).collect();
    let Some(asked) = console::read(&arguments) else {
        return console::explain();
    };
    match asked {
        console::Asked::Window => {}
        console::Asked::Due => return due::run(),
        asked => return console::run(&asked),
    }
    let Some(window) = Window::open() else {
        // It was started at the prompt, which reads what it writes. There is nothing to be read.
        return match process::spawn_detached(env::path(), &[]) {
            Ok(_) => 0,
            Err(error) => {
                println!("backup: {}", process::describe(error));
                NOT_ALL
            }
        };
    };
    lock::let_go_of_old();
    let here = Here::read(false);
    let mut app = App {
        window,
        page: Page::Main,
        here,
        found: Found::default(),
        volumes: Vec::new(),
        offered: Vec::new(),
        is_busy: false,
        looking: None,
        has_looked: false,
        again: false,
        opening: Opening::Quietly,
        generation: 0,
        folders: Vec::new(),
        browse: None,
        preparing: None,
        running: None,
        said: String::new(),
        mark: 0,
        above: 0,
        kept: (0, 0),
        bar: Scrollbar::new(true),
        focus: Stop::Target,
        hovered: None,
        pressed: None,
        menu: Menu::Whose,
        in_front: true,
        told: None,
    };
    app.run();
    test_line!("backup", "closed");
    0
}
