//! The window with the licences of what others have written in this program and in the rest
//! of the system. They are in a file on the volume, which is made with the system and
//! belongs to its version.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use duffos_sdk::files::{self, FsError};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{CELL_H, CELL_W};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{Scrollbar, wrap};
use duffos_sdk::gui::window::{Spec, Window, WindowEvent};
use duffos_sdk::lang::tr;
use duffos_sdk::programs::LICENCES;
use duffos_sdk::{fs, test_line};

/// Height of a line, and the blank space around the text.
const LINE: i32 = CELL_H as i32 + 4;
const EDGE: i32 = 12;
/// The most characters in a line: longer ones are hard to follow.
const COLUMNS: i32 = 90;

pub struct Licences {
    pub window: Rc<Window>,
    /// Licences count in the words they were written in, so nobody has put them in another
    /// language.
    text: String,
    lines: Vec<String>,
    first: usize,
    bar: Scrollbar,
    is_over_bar: bool,
}

impl Licences {
    pub fn open() -> Result<Self, FsError> {
        let text = fs::read_to_string(LICENCES).map_err(files::error)?;
        let window = Window::open_new(&Spec::new(tr("Licences"), (680, 480)).min_size((320, 200))).map_err(files::error)?;
        test_line!("pdf", "the licences are in a window of their own");
        let mut licences = Self { window, text, lines: Vec::new(), first: 0, bar: Scrollbar::new(true), is_over_bar: false };
        licences.arrange();
        Ok(licences)
    }

    /// Breaks the text for the width of the window. The line at the top stays about where
    /// it is.
    fn arrange(&mut self) {
        let (width, _) = self.window.size();
        let columns = ((width as i32 - 2 * EDGE - theme::SCROLLBAR) / CELL_W as i32).clamp(1, COLUMNS) as usize;
        let before = mem::take(&mut self.lines).len().max(1);
        let about = tr("The PDF Viewer and the rest of DuffOS have parts that others have written. These are their licences.");
        for line in [about, ""].into_iter().chain(self.text.lines()) {
            // Some of it stands in columns. A line that fits keeps its blanks.
            if line.chars().count() <= columns {
                self.lines.push(line.into());
            } else {
                self.lines.extend(wrap(line, columns));
            }
        }
        self.move_to((self.first * self.lines.len() / before) as isize);
    }

    /// How many lines are seen.
    fn seen(&self) -> usize {
        ((self.window.size().1 as i32 - 2 * EDGE) / LINE).max(1) as usize
    }

    fn move_to(&mut self, first: isize) {
        self.first = first.clamp(0, self.lines.len().saturating_sub(self.seen()) as isize) as usize;
        let (width, height) = self.window.size();
        let bar = Rect::new(width as i32 - theme::SCROLLBAR, 0, theme::SCROLLBAR, height as i32);
        self.bar.set(bar, self.lines.len(), self.seen(), self.first);
        self.paint();
    }

    fn paint(&self) {
        self.window.draw(|canvas| {
            let bounds = canvas.bounds();
            let mut painter = Painter::new(canvas);
            painter.fill(bounds, theme::SURFACE);
            for (at, line) in self.lines.iter().skip(self.first).take(self.seen()).enumerate() {
                painter.text(EDGE, EDGE + at as i32 * LINE, line, theme::TEXT);
            }
            self.bar.paint(&mut painter, self.is_over_bar);
            bounds
        });
    }

    /// Returns whether the window stays open.
    pub fn handle(&mut self, event: WindowEvent) -> bool {
        let (first, page) = (self.first as isize, self.seen() as isize - 1);
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return false,
            WindowEvent::Key(KeyEvent { key, pressed: true, .. }) => match key {
                Key::Escape => return false,
                Key::Up => self.move_to(first - 1),
                Key::Down => self.move_to(first + 1),
                Key::PageUp => self.move_to(first - page),
                Key::PageDown | Key::Character(' ') => self.move_to(first + page),
                Key::Home => self.move_to(0),
                Key::End => self.move_to(isize::MAX),
                _ => {}
            },
            WindowEvent::Wheel { delta, .. } => self.move_to(first + 3 * delta as isize),
            WindowEvent::MouseDown { x, y, .. } => {
                if let Some(first) = self.bar.contains(x, y).then(|| self.bar.press(x, y)).flatten() {
                    self.move_to(first as isize);
                }
            }
            WindowEvent::MouseMove { x, y } => {
                if let Some(first) = self.bar.drag(x, y) {
                    self.move_to(first as isize);
                } else if self.is_over_bar != self.bar.contains(x, y) {
                    self.is_over_bar = !self.is_over_bar;
                    self.paint();
                }
            }
            WindowEvent::MouseUp { .. } => self.bar.release(),
            WindowEvent::Resized => self.arrange(),
            _ => {}
        }
        true
    }
}
