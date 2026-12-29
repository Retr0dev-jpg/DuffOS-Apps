//! What a page of Settings is.
//!
//! A page is one file under `pages/` with a type that implements [`Page`],
//! and one line in the list of `pages/mod.rs`. Everything a page is made
//! of stands in its file: its name, what it shows, what the keyboard and
//! the mouse do on it, and the line the automated tests read. What all
//! pages have in common is here and in `frame.rs`: Tab goes through the
//! stops of the page, the pointer lights up what it is over, a button acts
//! when it is let go.
//!
//! What the keyboard can be on and the pointer over are the *parts* of a
//! page. Each page has a type of its own for them ([`Page::Part`]), which
//! the rest of the program only compares. A page reaches the window it
//! stands in through its [`Place`].

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_sdk::{env, programs};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::widgets::{Chooser, Dialog, Touch};
use duffos_sdk::gui::window::Window;
use duffos_sdk::lang::{tf, tr, tr_name};
use duffos_sdk::registry::system::Settings;

use crate::frame::Frame;

/// The left mouse button going down.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    pub x: i32,
    pub y: i32,
    /// 1 for a click, 2 for the second one of a double click, and so on.
    pub clicks: u8,
    pub shift: bool,
}

/// A page of the settings. What has a default here is for the pages that
/// need it.
pub trait Page {
    /// What the keyboard can be on and the pointer over, on this page. The
    /// tests are told the name of the part the keyboard is on.
    type Part: Copy + PartialEq + fmt::Debug;

    /// The page as it is when the program starts, with the settings the
    /// registry has then.
    fn new(settings: &Settings) -> Self
    where
        Self: Sized;

    /// The name of the page: in the list, above the page, and as the word
    /// that Settings is started with to show it. It is in English and is
    /// translated where it is painted, as the line about the page is.
    fn title(&self) -> &'static str;

    /// The name in the list, which has room for 14 characters: another one if that of the page is
    /// longer.
    fn name_in_list(&self) -> &'static str {
        self.title()
    }

    /// The picture beside the name of the page: a few lines in the colour
    /// of the text, for every page alike.
    fn icon(&self) -> Icon;

    /// The line below the name of the page.
    fn about(&self) -> &'static str;

    /// Where the keyboard can go on the page, in the order of Tab. The
    /// list of pages comes before them and is not among them.
    fn stops(&self, _place: &Place<'_, Self::Part>) -> Vec<Self::Part> {
        Vec::new()
    }

    /// What of the page is at a point of the window.
    fn part_at(&self, _place: &Place<'_, Self::Part>, _x: i32, _y: i32) -> Option<Self::Part> {
        None
    }

    /// Paints the page, below its name.
    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_, Self::Part>);

    /// What the page shows, in one line that begins with its name: for the
    /// automated tests.
    fn told(&self, place: &Place<'_, Self::Part>) -> String;

    /// The window is about to be drawn: brings lists, scroll bars and
    /// fields to where they are in a window of this size.
    fn arrange(&mut self, _place: &mut Place<'_, Self::Part>) {}

    /// The user has come to this page: nothing of an earlier visit is
    /// still said.
    fn enter(&mut self, _place: &mut Place<'_, Self::Part>) {}

    /// Another page has led the user here ([`Place::lead_to`]), for `what`. The page has been entered already.
    fn come_for(&mut self, _place: &mut Place<'_, Self::Part>, _what: &str) {}

    /// The window has come to the front or left it: reads again what may
    /// have been changed elsewhere, whether the page shows or not. (The
    /// settings of the system are read again without it.)
    fn read(&mut self, _place: &mut Place<'_, Self::Part>) {}

    /// How often [`Page::tick`] is called while the page shows: for pages
    /// that show things that change by themselves.
    fn every_ms(&self) -> Option<u64> {
        None
    }

    /// Looks at those things. Says whether the page has to be drawn again.
    fn tick(&mut self, _place: &mut Place<'_, Self::Part>) -> bool {
        true
    }

    /// The keyboard has come to a part with Tab.
    fn come_to(&mut self, _part: Self::Part) {}

    /// Whether the part is a button: it acts when the mouse button is let
    /// go over it, and not when it goes down.
    fn is_button(&self, _part: Self::Part) -> bool {
        false
    }

    /// Does what a part is there for: Enter or the space bar was pressed
    /// on it, or a button was let go.
    fn act(&mut self, _place: &mut Place<'_, Self::Part>, _part: Self::Part) {}

    /// A key other than Tab, with the keyboard on a part.
    fn key(&mut self, place: &mut Place<'_, Self::Part>, part: Self::Part, key: KeyEvent) {
        if activates(&key) {
            self.act(place, part);
        }
    }

    /// The left button went down on a part.
    fn press(&mut self, place: &mut Place<'_, Self::Part>, part: Self::Part, _press: Press) {
        place.focus_on(part);
    }

    /// The pointer moved. Says whether something of the page moves with
    /// it, a scroll bar or a selection that is being made.
    fn drag(&mut self, _place: &mut Place<'_, Self::Part>, _x: i32, _y: i32) -> bool {
        false
    }

    /// The button was let go: nothing moves with the pointer any more.
    fn release(&mut self) {}

    /// The wheel was turned over the window, by so many rows of a list.
    fn wheel(&mut self, _place: &mut Place<'_, Self::Part>, _x: i32, _y: i32, _rows: isize) {}
}

/// Whether a key does what a click does: Enter or the space bar.
pub fn activates(key: &KeyEvent) -> bool {
    matches!(key.key, Key::Enter | Key::Character(' '))
}

/// The one after or before another in a row, which ends at its ends.
pub fn beside<T: Copy + PartialEq>(all: &[T], now: T, forward: bool) -> T {
    let at = all.iter().position(|other| *other == now).unwrap_or(0);
    all[if forward { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) }]
}

/// What the keyboard and the pointer are on, on one page.
struct At<Part> {
    /// `None` while the keyboard is on the list of pages.
    focus: Option<Part>,
    hover: Option<Part>,
    /// What the left button went down on and is still held on.
    pressed: Option<Part>,
}

/// The window as the page that shows sees it: how much room there is, the
/// settings, what the keyboard and the pointer are on, and what the page
/// can ask of the window.
pub struct Place<'a, Part> {
    frame: &'a mut Frame,
    at: &'a mut At<Part>,
}

impl<Part: Copy + PartialEq + fmt::Debug> Place<'_, Part> {
    /// The part of the window the page has for its controls.
    pub fn area(&self) -> Rect {
        self.frame.content()
    }

    /// The settings as they were last read from the registry.
    pub fn settings(&self) -> &Settings {
        self.frame.settings()
    }

    /// What the keyboard is on, also while another window has it.
    pub fn focus(&self) -> Option<Part> {
        self.at.focus
    }

    /// What the keyboard is on, if this window has it.
    pub fn keyboard_on(&self) -> Option<Part> {
        self.at.focus.filter(|_| self.frame.has_keyboard())
    }

    /// Takes the keyboard to a part of the page.
    pub fn focus_on(&mut self, part: Part) {
        self.at.focus = Some(part);
    }

    /// Whether the pointer is over a part.
    pub fn is_over(&self, part: Part) -> bool {
        self.at.hover == Some(part)
    }

    /// What the pointer is over, if it is what `of` picks out: a row of a
    /// list, say.
    pub fn over<T>(&self, of: impl FnOnce(Part) -> Option<T>) -> Option<T> {
        self.at.hover.and_then(of)
    }

    /// How a control stands that is this part.
    pub fn touch(&self, part: Part) -> Touch {
        Touch::new(self.is_over(part), self.at.pressed == Some(part)).focused(self.keyboard_on() == Some(part))
    }

    /// The name of what the keyboard is on: for the automated tests.
    pub fn keyboard_told(&self) -> String {
        match self.at.focus {
            Some(part) => format!("{part:?}"),
            None => String::from("Pages"),
        }
    }

    /// Something that shows has changed: the window is drawn again when
    /// the events that are waiting have been dealt with.
    pub fn redraw(&mut self) {
        self.frame.redraw();
    }

    /// Changes the settings: every value that `apply` changes is written
    /// to the registry, which puts it to use at once. Says so if a value
    /// could not be kept.
    pub fn change(&mut self, page: &mut dyn Page<Part = Part>, apply: impl FnOnce(&mut Settings)) {
        if let Err(text) = self.frame.change(apply) {
            self.tell(page, Dialog::message(tr("Settings"), &text).warning());
        }
    }

    /// Reads the settings again: something else than [`Place::change`] has changed them.
    pub fn read_settings(&mut self) {
        self.frame.read_again();
    }

    /// Starts a program that comes with the system, with a file for it to open if there is one. Says so if
    /// it was not started.
    pub fn start(&mut self, page: &mut dyn Page<Part = Part>, id: &str, file: Option<&str>) {
        let Some(program) = programs::file_of(id) else {
            return;
        };
        if let Err((name, why)) = files::launch(&program, file) {
            let name = tr_name(&name);
            let text = tf!("{name} was not started: {why}.", name = name, why = why);
            self.tell(page, Dialog::message(&tf!("{name} could not be started", name = name), &text).warning());
        }
    }

    /// Shows another page as soon as this one is done with what it is doing: the one with this title, and on it
    /// `what`, if it knows something by that name.
    pub fn lead_to(&mut self, title: &'static str, what: &str) {
        self.frame.wish_for(title, what);
    }

    /// Shows a dialog over the window as it is, and returns the number of
    /// the button that was chosen.
    pub fn tell(&mut self, page: &mut dyn Page<Part = Part>, mut dialog: Dialog) -> usize {
        self.run(page, &mut dialog)
    }

    /// The same with one that is asked afterwards what was typed or ticked in it.
    pub fn run(&mut self, page: &mut dyn Page<Part = Part>, dialog: &mut Dialog) -> usize {
        self.ask(page, |window, behind| dialog.run(window, behind))
    }

    /// Lets the user take one of a few things, and returns its number, if one
    /// was taken.
    pub fn choose(&mut self, page: &mut dyn Page<Part = Part>, mut chooser: Chooser) -> Option<usize> {
        self.ask(page, |window, behind| chooser.run(window, behind)).map(|(taken, _)| taken)
    }

    /// Shows a panel over the window until it is answered. `run` is given the
    /// window and what paints the page behind the panel.
    pub fn ask<T>(
        &mut self,
        page: &mut dyn Page<Part = Part>,
        run: impl FnOnce(&Window, &mut dyn FnMut(&mut Canvas<'_>)) -> T,
    ) -> T {
        page.arrange(self);
        let window = self.frame.window();
        let answer = run(&window, &mut |canvas| self.paint(page, canvas));
        self.frame.pointer_gone();
        self.at.hover = None;
        self.at.pressed = None;
        page.release();
        self.redraw();
        answer
    }

    /// Draws the window again if something changed, and tells the tests
    /// what the page shows. For a page that has something to say before it
    /// waits for an answer; otherwise the program does it by itself.
    pub fn draw(&mut self, page: &mut dyn Page<Part = Part>) {
        if !self.frame.take_stale() {
            return;
        }
        page.arrange(self);
        // Something else may have come under a pointer that did not move.
        self.at.hover = self.frame.pointer().and_then(|(x, y)| self.part_at(page, x, y));
        self.frame.draw(&mut |canvas| self.paint(page, canvas));
        if env::is_test() {
            let told = page.told(self);
            self.frame.tell_the_tests(told);
        }
    }

    fn paint(&self, page: &dyn Page<Part = Part>, canvas: &mut Canvas<'_>) {
        let mut painter = self.frame.paint(canvas, self.at.focus.is_none(), page.title(), page.about());
        page.paint(&mut painter, self);
    }

    /// What of the page is at a point of the window; nothing where the
    /// list of pages is.
    fn part_at(&self, page: &dyn Page<Part = Part>, x: i32, y: i32) -> Option<Part> {
        match self.frame.row_at(x, y) {
            Some(_) => None,
            None => page.part_at(self, x, y),
        }
    }

    /// Takes the keyboard to the next stop, or to the one before: the list
    /// of pages, then the stops of the page.
    fn step(&mut self, page: &mut dyn Page<Part = Part>, forward: bool) {
        let mut stops = vec![None];
        stops.extend(page.stops(self).into_iter().map(Some));
        let at = stops.iter().position(|stop| *stop == self.at.focus).unwrap_or(0);
        let next = if forward { (at + 1) % stops.len() } else { (at + stops.len() - 1) % stops.len() };
        self.at.focus = stops[next];
        if let Some(part) = self.at.focus {
            page.come_to(part);
        }
        self.redraw();
    }
}

/// A page as the window holds it, whatever its parts are: the events of
/// the window, handed on to the page and its place.
pub trait Held {
    fn title(&self) -> &'static str;
    fn name_in_list(&self) -> &'static str;
    fn icon(&self) -> Icon;
    fn every_ms(&self) -> Option<u64>;
    fn enter(&mut self, frame: &mut Frame);
    fn come_for(&mut self, frame: &mut Frame, what: &str);
    fn read(&mut self, frame: &mut Frame);
    fn tick(&mut self, frame: &mut Frame);
    fn draw(&mut self, frame: &mut Frame);
    /// The keyboard goes back to the list of pages.
    fn leave(&mut self);
    /// A key. `false` if the keyboard is on the list of pages, which the
    /// key is for then.
    fn key(&mut self, frame: &mut Frame, key: KeyEvent) -> bool;
    fn press(&mut self, frame: &mut Frame, press: Press);
    fn pointer(&mut self, frame: &mut Frame, x: i32, y: i32);
    fn release(&mut self, frame: &mut Frame, x: i32, y: i32);
    /// The pointer has left the window.
    fn pointer_left(&mut self, frame: &mut Frame);
    /// Something happened with the mouse while another page showed: what
    /// this one knew of the pointer and its button holds no longer.
    fn forget_pointer(&mut self);
    fn wheel(&mut self, frame: &mut Frame, x: i32, y: i32, rows: isize);
}

/// A page together with what the keyboard and the pointer are on.
pub struct Holder<P: Page> {
    page: P,
    at: At<P::Part>,
}

impl<P: Page> Holder<P> {
    pub fn new(settings: &Settings) -> Self {
        Self {
            page: P::new(settings),
            at: At {
                focus: None,
                hover: None,
                pressed: None,
            },
        }
    }

    /// The page and its place in the window.
    fn both<'a>(&'a mut self, frame: &'a mut Frame) -> (&'a mut P, Place<'a, P::Part>) {
        let at = &mut self.at;
        (&mut self.page, Place { frame, at })
    }
}

impl<P: Page> Held for Holder<P> {
    fn title(&self) -> &'static str {
        self.page.title()
    }

    fn name_in_list(&self) -> &'static str {
        self.page.name_in_list()
    }

    fn icon(&self) -> Icon {
        self.page.icon()
    }

    fn every_ms(&self) -> Option<u64> {
        self.page.every_ms()
    }

    fn enter(&mut self, frame: &mut Frame) {
        let (page, mut place) = self.both(frame);
        place.at.focus = None;
        place.redraw();
        page.enter(&mut place);
        page.arrange(&mut place);
    }

    fn come_for(&mut self, frame: &mut Frame, what: &str) {
        let (page, mut place) = self.both(frame);
        page.come_for(&mut place, what);
        place.redraw();
    }

    fn read(&mut self, frame: &mut Frame) {
        let (page, mut place) = self.both(frame);
        page.read(&mut place);
    }

    fn tick(&mut self, frame: &mut Frame) {
        let (page, mut place) = self.both(frame);
        if page.tick(&mut place) {
            place.redraw();
        }
    }

    fn draw(&mut self, frame: &mut Frame) {
        let (page, mut place) = self.both(frame);
        place.draw(page);
    }

    fn leave(&mut self) {
        self.at.focus = None;
    }

    fn key(&mut self, frame: &mut Frame, key: KeyEvent) -> bool {
        let (page, mut place) = self.both(frame);
        match (key.key, place.at.focus) {
            (Key::Tab, _) => place.step(page, !key.modifiers.shift),
            (_, Some(part)) => page.key(&mut place, part, key),
            (_, None) => return false,
        }
        true
    }

    fn press(&mut self, frame: &mut Frame, press: Press) {
        let (page, mut place) = self.both(frame);
        let part = place.part_at(page, press.x, press.y);
        place.at.pressed = part;
        place.redraw();
        if let Some(part) = part {
            page.press(&mut place, part, press);
        }
    }

    fn pointer(&mut self, frame: &mut Frame, x: i32, y: i32) {
        let (page, mut place) = self.both(frame);
        // Where the pointer is counts also when the drag is over.
        let list_changed = place.frame.pointer_at(x, y);
        if page.drag(&mut place, x, y) {
            return;
        }
        let over = place.part_at(page, x, y);
        if list_changed | (place.at.hover != over) {
            place.at.hover = over;
            place.redraw();
        }
    }

    fn release(&mut self, frame: &mut Frame, x: i32, y: i32) {
        let (page, mut place) = self.both(frame);
        let pressed = place.at.pressed.take();
        page.release();
        place.redraw();
        if let Some(part) = pressed
            && page.is_button(part)
            && place.part_at(page, x, y) == pressed
        {
            page.act(&mut place, part);
        }
    }

    fn pointer_left(&mut self, frame: &mut Frame) {
        if frame.pointer_gone() | self.at.hover.take().is_some() {
            frame.redraw();
        }
    }

    fn forget_pointer(&mut self) {
        self.at.hover = None;
        self.at.pressed = None;
        self.page.release();
    }

    fn wheel(&mut self, frame: &mut Frame, x: i32, y: i32, rows: isize) {
        let (page, mut place) = self.both(frame);
        page.wheel(&mut place, x, y, rows);
    }
}
