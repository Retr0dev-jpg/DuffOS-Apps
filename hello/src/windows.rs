//! `hello --windows`: a program with several windows, for whoever wants to see how that goes, or to
//! write one. Hello has no window from its start, so the first one that it opens is its main window.
//!
//! One thread looks after all of them and waits for them together. Another one counts, and has
//! nothing to do with windows but the number that it posts to one of them.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::Dialog;
use duffos_sdk::gui::window::{Poster, Spec, Window, WindowEvent, next_event};
use duffos_sdk::lang::{tf, tr};
use duffos_sdk::{Error, println, thread, time};

/// Space between the edge of a window and what is in it.
const EDGE: i32 = 16;
/// From one line of text to the next.
const LINE: i32 = 22;
/// How far the thread counts, and how long it takes for each number.
const COUNTS: u64 = 5;
const COUNT_MS: u64 = 300;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Main,
    Another,
    Tool,
}

/// A window, and what it shows.
struct Shown {
    window: Rc<Window>,
    kind: Kind,
    /// What has happened to it last, in the words of the user.
    last: String,
}

impl Shown {
    fn open(kind: Kind) -> Result<Self, Error> {
        let spec = match kind {
            Kind::Main => Spec::new(tr("Hello, the main window"), (460, 200)),
            Kind::Another => Spec::new(tr("Hello, another window"), (420, 160)),
            Kind::Tool => Spec::new(tr("Hello, a tool"), (330, 140)).tool(),
        };
        let shown = Self { window: Window::open_new(&spec)?, kind, last: String::new() };
        shown.draw();
        Ok(shown)
    }

    /// What this program calls it where it says what happens.
    fn name(&self) -> String {
        match self.kind {
            Kind::Main => String::from("The main window"),
            Kind::Another => format!("Window {}", self.window.id()),
            Kind::Tool => format!("Tool {}", self.window.id()),
        }
    }

    fn draw(&self) {
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let lines = match self.kind {
            Kind::Main => [tr("N opens another window, and T another tool."), tr("When I am closed, all others are too.")],
            Kind::Another => [tr("I am a window like any other."), tr("When I am closed, the others stay.")],
            Kind::Tool => [tr("I stay in front of the main window,"), tr("and come and go with it.")],
        };
        let area = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(area, theme::SURFACE);
        for (at, line) in (0..).zip(lines) {
            painter.text(EDGE, EDGE + at * LINE, line, theme::TEXT);
        }
        let below = Rect::new(EDGE, EDGE + 3 * LINE - LINE / 2, area.w - 2 * EDGE, 1);
        painter.fill(below, theme::BORDER);
        painter.bold(EDGE, EDGE + 3 * LINE, &self.last, theme::TEXT);
    }

    /// Tells the user something in the middle of the window, and waits until that was read.
    fn tells(&self) {
        let text = tr("A thread counts meanwhile. I show how far it has come when you have closed this.");
        Dialog::message(tr("The user has the word"), text).run(&self.window, &mut |canvas| self.paint(canvas));
        self.draw();
    }

    /// Something has happened to it: it shows that.
    fn shows(&mut self, last: String) {
        self.last = last;
        self.draw();
    }
}

/// A thread that has no window counts, and tells one so.
fn counts(poster: Poster) {
    let thread = thread::spawn("counting", move || {
        for count in 1..=COUNTS {
            let _ = time::sleep_ms(COUNT_MS);
            // The window may have been closed by now.
            if poster.post(count).is_err() {
                return;
            }
        }
        println!("The thread is done.");
    });
    if let Err(error) = thread {
        println!("hello: nobody counts: {}", error.message());
    }
}

/// Opens one more, and says so.
fn open_more(shown: &mut Vec<Shown>, kind: Kind) {
    match Shown::open(kind) {
        Ok(more) => {
            println!("{} is open; I have {} now.", more.name(), shown.len() + 1);
            shown.push(more);
        }
        Err(error) => println!("I have {} windows and get no more: {}.", shown.len(), error.message()),
    }
}

pub fn show() -> i32 {
    let mut shown = Vec::new();
    for kind in [Kind::Main, Kind::Another, Kind::Tool] {
        match Shown::open(kind) {
            Ok(window) => shown.push(window),
            Err(error) => {
                println!("hello: a window did not open: {}", error.message());
                return 1;
            }
        }
    }
    let ids: Vec<u32> = shown.iter().map(|shown| shown.window.id()).collect();
    println!("I have three windows: {} is the main one, {} another one, and {} a tool.", ids[0], ids[1], ids[2]);
    println!("In any of them N opens another window, T another tool, and with U it says that it has work that is not saved.");
    println!("With D a thread counts again, while the window shows a dialog.");
    counts(shown[2].window.poster());

    loop {
        let windows: Vec<&Window> = shown.iter().map(|shown| &*shown.window).collect();
        let Some((id, event)) = next_event(&windows, None) else {
            continue;
        };
        if event == WindowEvent::Close {
            println!("I am to end.");
            return 0;
        }
        let Some(at) = shown.iter().position(|shown| shown.window.id() == id) else {
            continue;
        };
        let (name, kind) = (shown[at].name(), shown[at].kind);
        match event {
            WindowEvent::CloseRequest if kind == Kind::Main => {
                println!("{name} is closed, and with it {} more.", shown.len() - 1);
                return 0;
            }
            WindowEvent::CloseRequest => {
                // Letting go of it closes it.
                shown.remove(at);
                println!("{name} is closed; I have {} now.", shown.len());
            }
            WindowEvent::Key(key) if key.pressed => {
                let Some(typed) = key.character.filter(|typed| !typed.is_control()) else {
                    continue;
                };
                println!("{name}: {typed} was typed.");
                shown[at].shows(tf!("You typed {typed}", typed = typed));
                match typed {
                    'n' | 'N' => open_more(&mut shown, Kind::Another),
                    't' | 'T' => open_more(&mut shown, Kind::Tool),
                    'u' | 'U' => shown[at].window.set_unsaved(true),
                    // What the thread posts meanwhile waits behind the dialog.
                    'd' | 'D' => {
                        counts(shown[at].window.poster());
                        shown[at].tells();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseDown { x, y, .. } => {
                println!("{name}: a click at {x}, {y}.");
                shown[at].shows(tf!("You clicked at {x}, {y}", x = x, y = y));
            }
            WindowEvent::Posted(count) => {
                println!("{name}: a thread has counted to {count}.");
                shown[at].shows(tf!("A thread has counted to {count}", count = count));
            }
            WindowEvent::Focus(true) => println!("{name} has the keyboard."),
            WindowEvent::Resized => {
                let (width, height) = shown[at].window.size();
                println!("{name} is {width} x {height} now.");
                shown[at].draw();
            }
            _ => {}
        }
    }
}
