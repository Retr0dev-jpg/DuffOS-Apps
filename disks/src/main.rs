//! Disks: a program of the system that shows what is on the disks of the computer, makes,
//! deletes and formats partitions, and writes and makes images of whole disks.
//!
//! It is the window of `duffos_disks`, which knows what can be done to a disk, what is lost by
//! it, and how it is done so that a power cut costs nothing but what was agreed to. What is
//! here shows, asks and waits.
//!
//! On the left are the disks. On the right is the chosen one, as a bar in proportion and as a
//! table, with buttons for the marked piece. What is about all of the disk is in a menu.
//!
//! * Everybody can look. Before the first change an administrator is asked, once for
//!   everything that is done here; then the disks are read as well, which shows whose each
//!   partition is.
//! * Whatever is lost is said before, with the name of the disk and its size. For a whole disk
//!   a word has to be typed.
//! * The disk that this system runs from, the one the computer was started from and those that
//!   Windows uses together are shown, and nothing on them is changed. A volume can be looked at
//!   for damage all the same.
//! * The parts of the disk that a change writes to are asked of the system
//!   ([`OpenDisk::take`]), and it refuses a write anywhere else, whatever goes wrong here.
//!
//! The disks are read and written to on other threads, so the window answers while a slow
//! disk makes everybody wait.

#![no_std]
#![no_main]

extern crate alloc;

mod acts;
mod form;
mod image;
mod look;
mod pages;
mod work;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use drives::disks::{self, model_of, name_of};
use duffos_disks::Piece;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::widgets::{Edited, Scrollbar};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Said, locale, shown, tf, tr};
use duffos_sdk::notify;
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::volumes::Volume;
use duffos_sdk::{boot, files, println, test_line, users};

use acts::{Action, Errand, UnderWay};
use form::Form;
use look::Found;

duffos_sdk::program! {
    main: main,
    id: "disks",
    name: "Disks",
    version: env!("CARGO_PKG_VERSION"),
    window: "820x560",
    window_min: "560x360",
    icon: "#5B7083 block 4 14 56 36 6; #2E8B6A block 10 20 22 13 2; #D98B1F block 34 20 8 13 2; #FFFFFF block 44 20 10 13 2, line 13 42 31 42 4, disc 49 42 3",
    single: "yes",
}

/// How long the program waits before it looks whether anything has changed.
const LOOK_AGAIN_MS: u64 = 1500;
/// How often it looks how far something is.
const FOLLOW_MS: u64 = 200;

/// Which page the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// The disks, and what is on the chosen one.
    Disks,
    /// The questions about a new volume.
    Form,
    Working,
}

/// What can be pressed, or has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// The list of the disks.
    Disks,
    /// The button with the menu for the whole disk.
    Menu,
    /// The bar and the table: the pieces of the chosen disk.
    Pieces,
    /// The formats there are to choose from.
    Kinds,
    Name,
    Size,
    /// A button at the lower right, by its number from the left.
    Button(usize),
}

/// What a menu is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Actions,
    /// The text in the field for the name.
    Name,
}

struct App {
    window: Rc<Window>,
    page: Page,
    disks: Vec<Found>,
    looking: Option<JoinHandle<Vec<Found>>>,
    /// The disks were looked at at least once.
    has_looked: bool,
    /// How many changes there had been to any volume by then.
    generation: u64,
    /// They have to be looked at once more: all of it anew, or what is on this disk.
    again: Option<Option<u32>>,
    /// An administrator has allowed to read the disks and to change them.
    is_allowed: bool,
    /// What somebody wants to do, for which the disks are being read.
    wanted: Option<Action>,
    /// The chosen disk and the marked piece, by their places.
    disk: usize,
    piece: usize,
    form: Option<Form>,
    running: Option<UnderWay>,
    /// What a volume is doing meanwhile.
    errand: Option<Errand>,
    /// The volume that is looked at for damage while the person does something else.
    checked: Option<Volume>,
    /// The system can look at its own volume when the computer starts.
    checks_at_start: bool,
    /// What came of the last thing that was done, until something else is.
    said: String,
    /// What is said of a disk, by its number, once it is not in the list any more.
    farewell: Option<(u32, String)>,
    /// Somebody wants to close the window while a disk is written to.
    was_warned: bool,
    focus: Stop,
    hovered: Option<(Stop, usize)>,
    pressed: Option<Stop>,
    menu: Menu,
    /// How many disks and pieces are above those in view.
    disks_above: usize,
    pieces_above: usize,
    disks_bar: Scrollbar,
    pieces_bar: Scrollbar,
    in_front: bool,
    /// The notice that says what came of something to somebody who works elsewhere.
    told: Option<u32>,
}

impl App {
    fn found(&self) -> Option<&Found> {
        self.disks.get(self.disk)
    }

    fn pieces(&self) -> &[Piece] {
        self.found().map_or(&[], |found| &found.pieces)
    }

    fn marked(&self) -> Option<&Piece> {
        self.pieces().get(self.piece)
    }

    /// The volume on the marked piece, open or not.
    fn volume(&self) -> Option<&Volume> {
        self.found()?.volume(self.marked()?.number?)
    }

    // --- What there is -----------------------------------------------------------

    /// Whether the disks themselves can be read.
    fn may_read(&self) -> bool {
        self.is_allowed || !users::has_accounts()
    }

    /// Looks at the disks, on a thread of its own. `again` is one that is read whatever is
    /// known of it.
    fn look(&mut self, again: Option<u32>) {
        if self.looking.is_some() {
            // One that is to be read whatever is known of it stays one.
            self.again = Some(again.or(self.again.flatten()));
            return;
        }
        let (poster, before, may_read) = (self.window.poster(), self.disks.clone(), self.may_read());
        let theirs = before.clone();
        let looking = thread::spawn("looking at the disks", move || {
            let found = look::look(&theirs, may_read, again);
            // The window hears of it when this thread is as good as over, and looks by itself
            // now and then.
            let _ = poster.post(0);
            found
        });
        match looking {
            Ok(thread) => self.looking = Some(thread),
            // Then the window waits with everybody else.
            Err(_) => {
                self.show(look::look(&before, may_read, again));
            }
        }
    }

    /// Whether a disk was put in or taken out, a volume opened or closed, or anything was
    /// written to one since the disks were looked at. Asks no disk.
    fn has_changed(&mut self) -> bool {
        let now = files::generation();
        let has_changed = core::mem::replace(&mut self.generation, now) != now;
        has_changed || !self.disks.iter().map(|found| &found.disk).eq(&disks::all()) || self.is_checking()
    }

    /// Shows what was found, with the same disk chosen and the same piece marked as before.
    /// Returns whether that is something else.
    fn show(&mut self, found: Vec<Found>) -> bool {
        let is_first = !core::mem::replace(&mut self.has_looked, true);
        let is_new = is_first || found != self.disks;
        if is_new {
            let before = self.found().cloned();
            let first = self.marked().map(|piece| piece.run.first);
            let count = core::mem::replace(&mut self.disks, found).len();
            let place = before.as_ref().and_then(|before| self.disks.iter().position(|found| found.is(before)));
            match before {
                Some(gone) if place.is_none() => {
                    let farewell = self.farewell.take().filter(|(disk, _)| *disk == gone.disk.number);
                    let taken_out = || tf!("The disk {disk} was taken out.", disk = model_of(&gone.disk));
                    self.say(farewell.map_or_else(taken_out, |(_, words)| words));
                    self.pieces_above = 0;
                    // It was that disk that something was to be done with, and that the questions
                    // of a form were about, and no other one.
                    self.wanted = None;
                    self.form = None;
                }
                // It may be back, or it is another one that has gone.
                _ if count != self.disks.len() => self.said.clear(),
                _ => {}
            }
            self.disk = place.unwrap_or(0);
            // Of a partition that has gone the free room is marked that it has left.
            let holds = |piece: &Piece| place.is_some() && first.is_some_and(|first| first < piece.run.end());
            let last = self.pieces().len().saturating_sub(1);
            self.piece = if place.is_some() { self.pieces().iter().position(holds).unwrap_or(last) } else { 0 };
            self.tell();
        }
        // The questions are about a part of the disk that may not be there any more.
        if self.page == Page::Form && self.form.as_ref().is_none_or(|form| self.has_lost(form)) {
            self.leave_form();
        }
        if let Some(action) = self.wanted.take().filter(|_| self.page == Page::Disks) {
            self.act(action);
            return true;
        }
        is_new
    }

    /// Tells the test scenarios what the window shows.
    fn tell(&self) {
        let names: Vec<String> = self.disks.iter().map(|found| name_of(&found.disk)).collect();
        test_line!("disks", "disks: {}", if names.is_empty() { "none".into() } else { names.join(" | ") });
        self.tell_pieces();
    }

    fn tell_pieces(&self) {
        let Some(found) = self.found() else {
            return;
        };
        let pieces = found.pieces.iter().map(|piece| {
            let words = |said: &Option<Said>| said.as_ref().map_or(String::from("-"), |said| shown(said).to_string());
            let number = piece.number.map_or(String::from("-"), |number| number.to_string());
            let free = piece.free_bytes.map_or(String::from("-"), |bytes| locale().size(bytes));
            let size = locale().size(piece.run.bytes());
            format!("{number} {}, {}, {size}, {free}, {}", shown(&piece.name), words(&piece.format), words(&piece.state))
        });
        test_line!("disks", "disk {}: {}", found.disk.number, pieces.collect::<Vec<_>>().join(" | "));
        self.tell_marked();
    }

    /// Tells them what is marked, what can be done with it, and what is said of it.
    fn tell_marked(&self) {
        let Some(piece) = self.marked() else {
            return;
        };
        let buttons = self.buttons();
        let buttons = buttons.iter().map(|(label, can)| if *can { (*label).into() } else { format!("({label})") });
        let (marked, buttons) = (shown(&piece.name), buttons.collect::<Vec<_>>().join(" | "));
        test_line!("disks", "marked: {marked} [{buttons}] {}", self.words());
    }

    fn choose_disk(&mut self, place: usize) {
        if place != self.disk && place < self.disks.len() {
            self.disk = place;
            (self.piece, self.pieces_above) = (0, 0);
            // What was wanted was wanted of the other one.
            self.wanted = None;
            self.said.clear();
            self.keep_in_view();
            self.tell_pieces();
        }
    }

    fn mark(&mut self, place: usize) {
        if place != self.piece && place < self.pieces().len() {
            self.piece = place;
            self.wanted = None;
            self.said.clear();
            self.keep_in_view();
            self.tell_marked();
        }
    }

    // --- What the person does ----------------------------------------------------

    /// Presses a button at the lower right.
    fn press(&mut self, button: usize) {
        match self.page {
            Page::Disks => {
                if let Some(&(action, true)) = self.actions().get(button) {
                    self.act(action);
                }
            }
            Page::Form if button == 0 => self.form_is_filled_in(),
            Page::Form => self.leave_form(),
            Page::Working => self.ask_to_stop(false),
        }
        self.keep_focus();
    }

    /// What had the keyboard may not be there any more.
    fn keep_focus(&mut self) {
        let stops = self.stops(self.bounds());
        // As long as there are no disks to choose from, what will have it waits for them.
        let is_waiting = self.page == Page::Disks && self.found().is_none();
        if !is_waiting && !stops.iter().any(|(stop, _)| *stop == self.focus) {
            let first = if self.page == Page::Disks { Stop::Pieces } else { Stop::Button(0) };
            self.focus_on(first);
        }
    }

    fn focus_on(&mut self, stop: Stop) {
        self.focus = stop;
        if let Some(form) = &mut self.form {
            form.name.set_focused(stop == Stop::Name);
        }
    }

    fn key(&mut self, key: KeyEvent) {
        let stops = self.stops(self.bounds());
        let buttons = self.buttons();
        match (key.key, self.focus) {
            (Key::Tab, focus) if !stops.is_empty() => {
                let step = if key.modifiers.shift { stops.len() - 1 } else { 1 };
                let at = stops.iter().position(|(stop, _)| *stop == focus);
                self.focus_on(stops[at.map_or(0, |at| (at + step) % stops.len())].0);
            }
            (Key::Escape, _) if self.page != Page::Disks => {
                let last = buttons.len().saturating_sub(1);
                if buttons.get(last).is_some_and(|(_, can)| *can) {
                    self.press(last);
                }
            }
            (Key::Enter | Key::Character(' '), Stop::Button(index)) => {
                if buttons.get(index).is_some_and(|(_, can)| *can) {
                    self.press(index);
                }
            }
            (Key::Enter | Key::Character(' ') | Key::Down, Stop::Menu) => self.open_disk_menu(None),
            (Key::Left | Key::Right, Stop::Button(index)) => {
                let is_there = |place: &usize| buttons.get(*place).is_some_and(|(_, can)| *can);
                let next = match key.key {
                    Key::Left => (0..index).rev().find(is_there),
                    _ => (index + 1..buttons.len()).find(is_there),
                };
                if let Some(next) = next {
                    self.focus_on(Stop::Button(next));
                }
            }
            (Key::Enter, _) if self.page == Page::Form => {
                if buttons.first().is_some_and(|(_, can)| *can) {
                    self.press(0);
                }
            }
            (_, Stop::Name) => {
                if let Some(form) = &mut self.form
                    && form.name.key(&key) == Edited::Text
                {
                    self.tell_form();
                }
            }
            (moves, Stop::Kinds | Stop::Size) => self.key_in_form(moves),
            (Key::Function(5), _) if self.page == Page::Disks => {
                let number = self.found().map(|found| found.disk.number);
                self.look(number);
            }
            (Key::Function(10), Stop::Disks) if key.modifiers.shift => self.open_disk_menu(None),
            (Key::Function(10), _) if key.modifiers.shift && self.page == Page::Disks => self.open_piece_menu(None),
            (Key::Delete, Stop::Pieces) => self.act_if_possible(Action::Delete),
            (moves, Stop::Disks) => {
                if let Some(to) = moved(moves, self.disk, self.disks.len()) {
                    self.choose_disk(to);
                }
            }
            (moves, Stop::Pieces) => {
                if let Some(to) = moved(moves, self.piece, self.pieces().len()) {
                    self.mark(to);
                }
            }
            _ => {}
        }
    }

    /// The left button of the mouse went down.
    fn mouse_down(&mut self, x: i32, y: i32, clicks: u8) {
        if self.page == Page::Disks {
            if self.disks_bar.contains(x, y) {
                self.disks_above = self.disks_bar.press(x, y).unwrap_or(self.disks_above);
                return;
            }
            if self.pieces_bar.contains(x, y) {
                self.pieces_above = self.pieces_bar.press(x, y).unwrap_or(self.pieces_above);
                return;
            }
        }
        let Some((stop, place)) = self.at(x, y) else {
            return;
        };
        self.focus_on(stop);
        self.pressed = Some(stop);
        match stop {
            Stop::Disks => self.choose_disk(place),
            Stop::Pieces => self.mark(place),
            Stop::Kinds => self.choose_kind(place),
            Stop::Size => self.drag_size(x),
            Stop::Name => {
                if let Some(form) = &mut self.form {
                    form.name.press(x, clicks, false);
                }
            }
            Stop::Menu | Stop::Button(_) => {}
        }
    }

    /// The right one: the menu for what the pointer is on.
    fn menu_at(&mut self, x: i32, y: i32) {
        match self.at(x, y) {
            Some((Stop::Disks, place)) => {
                self.focus_on(Stop::Disks);
                self.choose_disk(place);
                self.open_disk_menu(Some((x, y)));
            }
            Some((Stop::Pieces, place)) => {
                self.focus_on(Stop::Pieces);
                self.mark(place);
                self.open_piece_menu(Some((x, y)));
            }
            Some((Stop::Name, _)) => {
                self.focus_on(Stop::Name);
                if let Some(form) = &self.form {
                    self.menu = Menu::Name;
                    self.window.popup_menu(x, y, form.name.menu_items());
                }
            }
            _ => {}
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        self.disks_bar.release();
        self.pieces_bar.release();
        if let Some(form) = &mut self.form {
            form.name.release();
        }
        let Some(pressed) = self.pressed.take() else {
            return;
        };
        let is_there = self.at(x, y).is_some_and(|(stop, _)| stop == pressed);
        match pressed {
            Stop::Size => self.tell_form(),
            Stop::Menu if is_there => self.open_disk_menu(None),
            Stop::Button(index) if is_there => self.press(index),
            _ => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) -> bool {
        if self.disks_bar.dragging() {
            self.disks_above = self.disks_bar.drag(x, y).unwrap_or(self.disks_above);
            return true;
        }
        if self.pieces_bar.dragging() {
            self.pieces_above = self.pieces_bar.drag(x, y).unwrap_or(self.pieces_above);
            return true;
        }
        match self.pressed {
            Some(Stop::Size) => self.drag_size(x),
            Some(Stop::Name) => {
                if let Some(form) = &mut self.form {
                    form.name.drag(x);
                }
            }
            _ => {
                let over = self.at(x, y);
                return core::mem::replace(&mut self.hovered, over) != over;
            }
        }
        true
    }

    /// Something happened. Returns whether the program is over.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close => {
                // The system ends the program. What is half done on a disk is brought to a
                // place where it can stay, if there is time for that.
                if let Some(UnderWay { running, .. }) = self.running.take() {
                    running.stop();
                    let _ = running.end();
                }
                return true;
            }
            WindowEvent::CloseRequest => {
                if self.page != Page::Working {
                    return true;
                }
                self.ask_to_stop(true);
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
            WindowEvent::MouseDown { x, y, button: MouseButton::Right, .. } => self.menu_at(x, y),
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => self.mouse_up(x, y),
            WindowEvent::Wheel { x, delta, .. } if self.page == Page::Disks => {
                let is_left = x < self.places(self.bounds()).disks.right();
                let above = if is_left { &mut self.disks_above } else { &mut self.pieces_above };
                *above = above.saturating_add_signed(delta as isize);
            }
            WindowEvent::Menu(Some(id)) => self.menu_chosen(id),
            _ => return false,
        }
        self.draw();
        false
    }

    /// Looks whether the other threads have something to tell. Returns whether the window has
    /// something else to show for it.
    fn follow(&mut self) -> bool {
        let mut is_new = self.running.is_some();
        if let Some(looking) = self.looking.take_if(|looking| looking.is_finished()) {
            is_new |= self.show(looking.join());
            if let Some(again) = self.again.take() {
                self.look(again);
            }
        }
        self.follow_work();
        is_new |= self.follow_volumes();
        self.keep_focus();
        is_new
    }

    fn run(&mut self) {
        self.look(None);
        self.draw();
        loop {
            let is_waiting = self.looking.is_some() || self.running.is_some() || self.errand.is_some();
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
                None if self.page != Page::Working && self.has_changed() => self.look(None),
                None => {}
            }
        }
    }
}

/// Where a key leads to in a list with `count` entries.
fn moved(key: Key, from: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match key {
        Key::Up | Key::Left => from.saturating_sub(1),
        Key::Down | Key::Right => (from + 1).min(last),
        Key::PageUp => from.saturating_sub(5),
        Key::PageDown => (from + 5).min(last),
        Key::Home => 0,
        Key::End => last,
        _ => return None,
    })
}

fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("This program shows itself in a window, and the system has given it none."));
        return 1;
    };
    let mut app = App {
        window,
        page: Page::Disks,
        disks: Vec::new(),
        looking: None,
        has_looked: false,
        generation: files::generation(),
        again: None,
        is_allowed: false,
        wanted: None,
        disk: 0,
        piece: 0,
        form: None,
        running: None,
        errand: None,
        checked: None,
        checks_at_start: boot::info().is_ok_and(|info| info.offers.contains(&boot::NextStart::Check)),
        said: String::new(),
        farewell: None,
        was_warned: false,
        focus: Stop::Disks,
        hovered: None,
        pressed: None,
        menu: Menu::Actions,
        disks_above: 0,
        pieces_above: 0,
        disks_bar: Scrollbar::new(true),
        pieces_bar: Scrollbar::new(true),
        in_front: true,
        told: None,
    };
    app.run();
    test_line!("disks", "closed");
    0
}
