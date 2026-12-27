//! Welcome: what a computer asks on which DuffOS has just been installed.
//!
//! The system opens this program by itself, before the icons of the desktop show, as
//! long as the registry has the key `system/first start`
//! ([`duffos_sdk::registry::first_start`]). Install DuffOS leaves it behind on the new
//! disk, and the last page takes it away. *Later*, the Escape key and the button that
//! closes the window all mean the same: the next start asks again. So does a computer
//! that is switched off in the middle. What was chosen until then is kept, page by page,
//! and nothing waits for the end to be written down.
//!
//! The pages are files of their own under `pages/`, behind the trait of `page.rs`. A
//! page is there only if there is something to choose on it: the page about the user is
//! not, on a computer that has accounts. What can be chosen is what Settings offers, and
//! goes where Settings writes it. A password is asked for by the system itself and never
//! comes to this program.
//!
//! Started by hand, from the File Explorer or the prompt, it goes through the same pages
//! and has no key to take away.

#![no_std]
#![no_main]

extern crate alloc;

mod guide;
mod page;
mod pages;
mod view;

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::tr;
use duffos_sdk::{println, test_line};

use guide::Guide;
use page::{Page, Press, Way};

duffos_sdk::program! {
    main: main,
    id: "welcome",
    name: "Welcome",
    version: env!("CARGO_PKG_VERSION"),
    window: "640x440",
    window_min: "560x360",
    icon: "logo",
    single: "yes",
}

/// Rows a list moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;
/// How many buttons there are, always the same ones in the same places.
const BUTTONS: usize = 3;

/// What has the keyboard, or was pressed with the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// Something of the page, by its number there.
    Page(usize),
    /// A button at the lower right.
    Button(Way),
}

struct App {
    window: Rc<Window>,
    guide: Guide,
    pages: Vec<Box<dyn Page>>,
    /// The page that shows.
    at: usize,
    focus: Stop,
    /// Where the pointer is, if it is over the window.
    pointer: Option<(i32, i32)>,
    /// The button of the window that the mouse went down on and has not let go of.
    pressed: Option<Way>,
    /// The page on which the last click was that is not one of a quick series.
    clicked: usize,
    /// What the tests were last told.
    told: String,
}

impl App {
    fn new(window: Rc<Window>) -> Self {
        let guide = Guide::new();
        let pages = pages::all(&guide);
        let mut app = Self {
            window,
            guide,
            pages,
            at: 0,
            focus: Stop::Page(0),
            pointer: None,
            pressed: None,
            clicked: 0,
            told: String::new(),
        };
        app.come_to(0);
        app
    }

    fn bounds(&self) -> Rect {
        let (width, height) = self.window.size();
        Rect::new(0, 0, width as i32, height as i32)
    }

    // --- Going from page to page ----------------------------------------------------

    fn come_to(&mut self, page: usize) {
        self.at = page;
        self.guide.trouble = None;
        self.pages[page].enter(&mut self.guide);
        self.focus = if self.pages[page].stops() == 0 { Stop::Button(Way::Next) } else { Stop::Page(0) };
    }

    /// The user has pressed a button. Returns whether the program is over.
    fn go(&mut self, way: Way) -> bool {
        if way == Way::Back && self.at == 0 {
            return false;
        }
        // The page draws nothing while the system asks something over it, and is to look
        // as it did when the button was pressed.
        self.guide.trouble = None;
        self.draw();
        if !self.pages[self.at].keep(&mut self.guide, way) {
            // The keyboard goes to where something is missing.
            if self.pages[self.at].stops() > 0 {
                self.focus = Stop::Page(self.pages[self.at].first_stop());
            }
            return false;
        }
        match way {
            Way::Back => self.come_to(self.at - 1),
            Way::Next if self.at + 1 < self.pages.len() => self.come_to(self.at + 1),
            Way::Next | Way::Later => return true,
        }
        false
    }

    /// The buttons, from the left to the right, whether they can be used, and where they
    /// are.
    fn buttons(&self) -> [(Way, &'static str, bool, Rect); BUTTONS] {
        let is_last = self.at + 1 == self.pages.len();
        let next = if is_last { tr("Start|DuffOS") } else { tr("Next") };
        let bounds = self.bounds();
        let y = view::buttons_top(bounds);
        let mut right = bounds.w - view::INSET;
        let mut buttons = [(Way::Next, next, true), (Way::Back, tr("Back"), self.at > 0), (Way::Later, tr("Later"), true)]
            .map(|(way, label, can)| (way, label, can, Rect::new(0, y, widgets::button_width(label), theme::CONTROL_HEIGHT)));
        for (_, _, _, rect) in buttons.iter_mut().rev() {
            rect.x = right - rect.w;
            right = rect.x - view::BUTTON_GAP;
        }
        buttons
    }

    /// The button at a point of the window that can be used.
    fn button_at(&self, x: i32, y: i32) -> Option<Way> {
        let mut buttons = self.buttons().into_iter();
        buttons.find(|(_, _, can, rect)| *can && rect.contains(x, y)).map(|(way, ..)| way)
    }

    // --- What the person does --------------------------------------------------------

    /// A key was pressed. Returns whether the program is over.
    fn key(&mut self, key: KeyEvent) -> bool {
        match (key.key, self.focus) {
            (Key::Escape, _) => return self.go(Way::Later),
            (Key::Tab, _) => self.move_on(key.modifiers.shift),
            (_, Stop::Page(stop)) if self.pages[self.at].key(&mut self.guide, stop, &key) => {}
            (Key::Enter, Stop::Page(_)) => return self.go(Way::Next),
            (Key::Enter | Key::Character(' '), Stop::Button(way)) => return self.go(way),
            (Key::Left | Key::Right, Stop::Button(way)) => {
                let ways: Vec<Way> = self.buttons().into_iter().filter(|(_, _, can, _)| *can).map(|(way, ..)| way).collect();
                self.focus = Stop::Button(page::beside(&ways, way, key.key == Key::Right));
            }
            _ => {}
        }
        false
    }

    /// The keyboard goes to what comes next, or to what was before.
    fn move_on(&mut self, back: bool) {
        let mut stops: Vec<Stop> = (0..self.pages[self.at].stops()).map(Stop::Page).collect();
        stops.extend(self.buttons().into_iter().filter(|(_, _, can, _)| *can).map(|(way, ..)| Stop::Button(way)));
        let step = if back { stops.len() - 1 } else { 1 };
        let at = stops.iter().position(|stop| *stop == self.focus);
        self.focus = stops[at.map_or(0, |at| (at + step) % stops.len())];
    }

    /// The left button of the mouse went down.
    fn mouse_down(&mut self, press: Press) {
        // Two quick clicks on "Next" mean that button. The next page has another one in the
        // same place, which nobody has read yet.
        if press.clicks <= 1 {
            self.clicked = self.at;
        } else if self.clicked != self.at {
            return;
        }
        if let Some(way) = self.button_at(press.x, press.y) {
            self.pressed = Some(way);
            self.focus = Stop::Button(way);
        } else if let Some(stop) = self.pages[self.at].press(&mut self.guide, press) {
            self.focus = Stop::Page(stop);
        }
    }

    /// It was let go. Returns whether the program is over.
    fn mouse_up(&mut self, x: i32, y: i32) -> bool {
        let page = &mut self.pages[self.at];
        if let Some(list) = page.list() {
            list.release();
        }
        if let Some(field) = page.field() {
            field.release();
        }
        match self.pressed.take() {
            Some(way) if self.button_at(x, y) == Some(way) => self.go(way),
            _ => false,
        }
    }

    /// The pointer is somewhere else. Returns whether anything looks another way now.
    fn mouse_move(&mut self, x: i32, y: i32) -> bool {
        let page = &mut self.pages[self.at];
        let drags_the_bar = page.list().is_some_and(|list| list.drag(x, y));
        let selects = page.field().filter(|field| field.is_selecting()).map(|field| field.drag(x)).is_some();
        let before = self.pointer.replace((x, y));
        let what = |app: &Self, (x, y): (i32, i32)| (app.button_at(x, y), app.pages[app.at].over(x, y));
        drags_the_bar || selects || before.map(|before| what(self, before)) != Some(what(self, (x, y)))
    }

    /// Something happened. Returns whether the program is over.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close => return true,
            // Whoever closes the window wants to be left alone for now.
            WindowEvent::CloseRequest => {
                if self.go(Way::Later) {
                    return true;
                }
                self.window.close_declined();
            }
            WindowEvent::Key(key) if key.pressed => {
                if self.key(key) {
                    return true;
                }
            }
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, clicks, modifiers } => {
                self.mouse_down(Press { x, y, clicks, shift: modifiers.shift });
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                if self.mouse_up(x, y) {
                    return true;
                }
            }
            WindowEvent::MouseMove { x, y } => {
                if !self.mouse_move(x, y) {
                    return false;
                }
            }
            WindowEvent::MouseLeave => self.pointer = None,
            WindowEvent::Wheel { x, y, delta } => {
                let rows = delta as isize * WHEEL_ROWS;
                if !self.pages[self.at].list().is_some_and(|list| list.wheel(x, y, rows)) {
                    return false;
                }
            }
            WindowEvent::Resized | WindowEvent::Focus(_) | WindowEvent::Appearance => {}
            _ => return false,
        }
        self.draw();
        false
    }

    // --- Painting ---------------------------------------------------------------------

    fn draw(&mut self) {
        let area = view::content(self.bounds());
        let focus = self.focus_on_page();
        self.pages[self.at].arrange(area, focus);
        self.window.set_title(tr("Welcome"));
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        self.tell_the_tests();
    }

    /// What of the page has the keyboard.
    fn focus_on_page(&self) -> Option<usize> {
        match self.focus {
            Stop::Page(stop) => Some(stop),
            Stop::Button(_) => None,
        }
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        let bounds = self.bounds();
        let page = &self.pages[self.at];
        view::heading(&mut painter, bounds, page.heading(), page.about());
        page.paint(&mut painter, &self.guide, self.pointer, self.focus_on_page());
        if let Some(trouble) = &self.guide.trouble {
            view::trouble(&mut painter, bounds, trouble);
        }
        view::dots(&mut painter, bounds, self.at, self.pages.len());
        for (way, label, can, rect) in self.buttons() {
            let look = if way == Way::Next { Look::Primary } else { Look::Plain };
            let hovered = self.pointer.is_some_and(|(x, y)| rect.contains(x, y));
            let touch = Touch::new(hovered, self.pressed == Some(way)).disabled(!can);
            widgets::button(&mut painter, rect, label, look, touch.focused(self.focus == Stop::Button(way)));
        }
    }

    /// Tells the tests what the window shows, unless they have just been told the same.
    fn tell_the_tests(&mut self) {
        let page = &self.pages[self.at];
        let on = match self.focus {
            Stop::Page(stop) => page.stop_told(stop),
            Stop::Button(way) => way.told(),
        };
        let (place, count) = (self.at + 1, self.pages.len());
        let told = format!("page {place} of {count}, {}: {}, keyboard on {on}", page.name(), page.told(&self.guide));
        if told != self.told {
            test_line!("welcome", "{told}");
            self.told = told;
        }
    }

    fn run(&mut self) {
        self.draw();
        loop {
            // Some pages show things that change by themselves.
            let event = match self.pages[self.at].every_ms() {
                Some(every_ms) => self.window.next_event_timeout(every_ms),
                None => Some(self.window.next_event()),
            };
            match event {
                Some(event) => {
                    if self.handle(event) {
                        return;
                    }
                }
                None => {
                    self.pages[self.at].tick();
                    self.draw();
                }
            }
        }
    }
}

fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("This program shows itself in a window, and the system has given it none."));
        return 1;
    };
    App::new(window).run();
    test_line!("welcome", "closed");
    0
}
