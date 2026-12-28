//! Settings: the program behind the "Settings" window.
//!
//! A list of pages at the left, and the page that is chosen beside it. What
//! is set here goes to the registry, to the branch `system`: the kernel
//! builds its view of that branch again after every change, so a setting
//! is in use at once, and it is on the disk when the change returns. The
//! one exception is the size of the screen: only the firmware can change
//! it, so it is used from the next start, and the page offers to restart.
//!
//! Which keys the settings are and how their values are read is in
//! `duffos_registry::system`, which the kernel uses as well: this program
//! has no way to the settings that another program of the system would
//! not have.
//!
//! Every page is a file of its own under `pages/`, behind the trait of
//! `page.rs`. This file hands the events of the window on to the page that
//! shows, and changes from one page to another; `frame.rs` is the window
//! around the page.
//!
//! A click on the sign of the network in the taskbar starts Settings with
//! the word `network`, and the program opens on that page; the name of any
//! page does the same. The sign of the battery does so with `power`.

#![no_std]
#![no_main]

extern crate alloc;

mod frame;
mod layouts;
mod page;
mod pages;
mod switch;
mod test_page;

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::mem;

// The list that several pages have.
use choices::list;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::tr;
use duffos_sdk::{appearance, env, println};

use crate::frame::Frame;
use crate::page::{Held, Press};

// The size of the client area of a new window, and the smallest the
// program can work with.
duffos_sdk::program! {
    main: main,
    id: "settings",
    name: "Settings",
    version: env!("CARGO_PKG_VERSION"),
    window: "640x440",
    window_min: "560x340",
    icon: "gear",
    // One window at most: asking for it again brings that one to the front.
    single: "yes",
}

/// Rows a list moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

struct SettingsWindow {
    frame: Frame,
    /// Every page, in the order of the list.
    pages: Vec<Box<dyn Held>>,
    /// How things were to look when the settings were last read.
    look: u32,
}

impl SettingsWindow {
    fn new(window: Rc<Window>) -> Self {
        let mut frame = Frame::new(window);
        let pages = pages::all(frame.settings());
        for page in &pages {
            frame.list(page.title(), page.name_in_list(), page.icon());
        }
        Self {
            frame,
            pages,
            look: appearance::changes(),
        }
    }

    /// Shows the page in a row of the list.
    fn show(&mut self, row: usize) {
        if row != self.frame.chosen() {
            self.frame.choose(row);
            self.pages[row].enter(&mut self.frame);
        }
    }

    /// Shows the page with this name, if there is one: what the program
    /// was started with, or was asked for while it ran.
    fn open(&mut self, what: &str) {
        if let Some(row) = self.frame.row_named(what.trim()) {
            self.show(row);
        }
    }

    /// Goes where the page that shows has led to, if it has.
    fn follow(&mut self) {
        if let Some((title, what)) = self.frame.take_wish()
            && let Some(row) = self.frame.row_named(title)
        {
            self.show(row);
            self.pages[row].come_for(&mut self.frame, &what);
        }
    }

    /// The page that shows, and the window around it.
    fn shown(&mut self) -> (&mut dyn Held, &mut Frame) {
        (&mut *self.pages[self.frame.chosen()], &mut self.frame)
    }

    /// The page that shows, for something the mouse did. The others are
    /// told that what they knew of the pointer holds no longer.
    fn under_the_mouse(&mut self) -> (&mut dyn Held, &mut Frame) {
        let chosen = self.frame.chosen();
        for (row, page) in self.pages.iter_mut().enumerate() {
            if row != chosen {
                page.forget_pointer();
            }
        }
        self.shown()
    }

    fn key(&mut self, key: KeyEvent) {
        let (page, frame) = self.shown();
        if page.key(frame, key) {
            return;
        }
        // The keyboard is on the list of pages.
        let at = self.frame.chosen();
        match key.key {
            Key::Up => self.show(at.saturating_sub(1)),
            Key::Down => self.show((at + 1).min(self.pages.len() - 1)),
            Key::Home => self.show(0),
            Key::End => self.show(self.pages.len() - 1),
            _ => {}
        }
    }

    fn mouse_down(&mut self, press: Press) {
        if self.frame.press_bar(press.x, press.y) {
            self.frame.redraw();
        } else if let Some(row) = self.frame.row_at(press.x, press.y) {
            self.show(row);
            self.pages[row].leave();
            self.frame.redraw();
        } else {
            let (page, frame) = self.under_the_mouse();
            page.press(frame, press);
        }
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return Flow::End,
            WindowEvent::Resized => {
                self.frame.fit();
                // The window says this too when things are to look another
                // way: somebody has set that, here or elsewhere.
                if mem::replace(&mut self.look, appearance::changes()) != self.look {
                    self.frame.read_again();
                }
            }
            WindowEvent::Focus(focused) => {
                // What was set elsewhere in the meantime, if anything, and
                // what was installed.
                self.frame.set_focused(focused);
                for page in &mut self.pages {
                    page.read(&mut self.frame);
                }
            }
            // Settings was asked for again, with a page to show.
            WindowEvent::Again => {
                if let Some(what) = self.frame.window().asked() {
                    self.open(&what);
                }
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => self.mouse_down(Press {
                x,
                y,
                clicks,
                shift: modifiers.shift,
            }),
            WindowEvent::MouseDown { .. } => {}
            WindowEvent::MouseMove { x, y } if self.frame.drag_bar(x, y) => {}
            WindowEvent::MouseMove { x, y } => {
                let (page, frame) = self.under_the_mouse();
                page.pointer(frame, x, y);
            }
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => {
                if self.frame.release_bar() {
                    self.frame.redraw();
                }
                let (page, frame) = self.under_the_mouse();
                page.release(frame, x, y);
            }
            WindowEvent::MouseUp { .. } => {}
            WindowEvent::MouseLeave => {
                let (page, frame) = self.under_the_mouse();
                page.pointer_left(frame);
            }
            // One page more or less for a notch: the list is a short one.
            WindowEvent::Wheel { x, delta, .. } if self.frame.wheel(x, delta as isize) => {}
            WindowEvent::Wheel { x, y, delta } => {
                let (page, frame) = self.shown();
                page.wheel(frame, x, y, delta as isize * WHEEL_ROWS);
            }
            WindowEvent::Menu(_) => {}
            // Nothing that is carried is taken here: the system shows that
            // by itself, as long as the window says nothing else.
            WindowEvent::DragOver { .. } | WindowEvent::DragLeave | WindowEvent::Drop { .. } | WindowEvent::DragEnd { .. } => {}
            // The window has asked already how things are to look, and says
            // `Resized` in its place.
            WindowEvent::Appearance => {}
            // No thread of this program posts anything.
            WindowEvent::Posted(_) => {}
            // The keys for music are for a program that plays something.
            WindowEvent::Media(_) => {}
        }
        Flow::Go
    }
}

/// Says in the title that the system is in safe mode, where some of what is chosen here
/// does not show.
fn say_safe_mode(window: &Window) {
    use duffos_sdk::lang::tr;
    window.set_title(&alloc::format!("{} - {}", tr("Settings"), tr("Safe mode")));
}

/// The program: shows the window and lets the user work in it until it is
/// closed.
fn run(window: Rc<Window>) {
    let mut settings = SettingsWindow::new(window.clone());
    // The page the program was started for, if it was started for one.
    if let Some(what) = env::arguments().next() {
        settings.open(what);
    }
    let is_safe = duffos_sdk::boot::info().is_ok_and(|info| info.safe);
    loop {
        if is_safe {
            // Each time, for the language may be another one since.
            say_safe_mode(&window);
        }
        let (page, frame) = settings.shown();
        page.draw(frame);
        // Some pages show things that change by themselves.
        let event = match page.every_ms() {
            Some(every_ms) => window.next_event_timeout(every_ms),
            None => Some(window.next_event()),
        };
        let Some(mut event) = event else {
            page.tick(frame);
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if settings.handle(event) == Flow::End {
                return;
            }
            settings.follow();
            match window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}

/// Where the program begins: with its window.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("Settings shows itself in a window, and the system has given it none."));
        return 1;
    };
    run(window);
    0
}
