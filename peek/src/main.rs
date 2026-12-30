//! Peek: a sample DuffOS program with a window. It shows what a file
//! holds: the lines of a text, or, of anything else, the bytes as numbers
//! with the characters they stand for beside them.
//!
//! ```text
//! peek.app            says what it is for
//! peek.app <file>     shows this file
//! ```
//!
//! Ctrl+O lets the user choose another file, and one that he lets go over the
//! window or pastes there is shown as well. For none of these the program needs a
//! permission: he has pointed at the file himself. The arrows to the left and to
//! the right go to the file before it and behind it in the same folder. At those
//! nobody has pointed, so that is what the note asks a permission for (`asks`).
//!
//! It is not part of the system: it is here to show what a program of
//! one's own needs. Its note carries a picture that it draws itself
//! (`icon`), and says that it opens every kind of file (`opens`), so that
//! the File Explorer offers it under "Open with" once the system knows
//! the program:
//!
//! ```text
//! reg set system/programs/peek = /samples/peek.app
//! ```

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::abi::Error;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{CELL_H, CELL_W};
use duffos_sdk::gui::keyboard::Key;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::{text, theme};
use duffos_sdk::gui::widgets::{self, Scrollbar};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::shown;
use duffos_sdk::drag::{Carried, Effect};
use duffos_sdk::{clipboard, env, fs, println, test_line};

duffos_sdk::program! {
    main: main,
    id: "peek",
    name: "Peek",
    version: env!("CARGO_PKG_VERSION"),
    asks: "files-read",
    window: "600x400",
    window_min: "320x200",
    icon: "#1F8A70 block 2 2 60 60 14; #FFFFFF ring 32 32 17 5, disc 32 32 6",
    opens: "*",
}

const TITLE: &str = "Peek";
/// The most of a file that is shown.
const MAX_BYTES: usize = 256 * 1024;
/// Bytes on a line where they are shown as numbers.
const BYTES_PER_LINE: usize = 16;
/// Cells a tab reaches to.
const TAB: usize = 8;
const CELL: i32 = CELL_W as i32;
/// Height of a line of the list.
const LINE: i32 = CELL_H as i32 + 2;
/// Blank space around the lines.
const INSET: i32 = 10;
/// Lines the list moves by for one notch of the mouse wheel.
const WHEEL_LINES: isize = 3;

/// What is shown: the lines, and a few words about them.
struct Shown {
    lines: Vec<String>,
    about: String,
}

/// The lines of a text: tabs become blanks, and what else cannot be drawn
/// becomes a dot.
fn text_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| {
            let mut cells = String::new();
            for character in line.chars() {
                match character {
                    '\t' => {
                        let blanks = TAB - text::width(&cells) % TAB;
                        cells.extend(core::iter::repeat_n(' ', blanks));
                    }
                    character if character.is_control() => cells.push('.'),
                    character => cells.push(character),
                }
            }
            cells
        })
        .collect()
}

/// The lines for bytes: where in the file they are, sixteen of them as
/// numbers, and the characters they stand for.
fn byte_lines(bytes: &[u8]) -> Vec<String> {
    bytes
        .chunks(BYTES_PER_LINE)
        .enumerate()
        .map(|(index, chunk)| {
            let mut line = format!("{:08X} ", index * BYTES_PER_LINE);
            for place in 0..BYTES_PER_LINE {
                if place == BYTES_PER_LINE / 2 {
                    line.push(' ');
                }
                match chunk.get(place) {
                    Some(byte) => line.push_str(&format!(" {byte:02X}")),
                    None => line.push_str("   "),
                }
            }
            line.push_str("  ");
            line.extend(chunk.iter().map(|&byte| if (0x20..0x7F).contains(&byte) { byte as char } else { '.' }));
            line
        })
        .collect()
}

/// The lines in place of a file that cannot be read. The reason has one of its own: it can be a
/// long one, and the list does not break lines.
fn unreadable(name: &str, error: Error) -> Vec<String> {
    alloc::vec![format!("{name} cannot be read:"), format!("{}.", shown(&fs::describe(error)))]
}

/// The first file that is meant with several paths.
fn first_of(paths: Vec<String>) -> Option<String> {
    paths.into_iter().next()
}

/// Reads the file and decides how to show it.
fn look_at(path: &str) -> Shown {
    let name = path.rsplit('/').next().unwrap_or(path);
    let size = match fs::metadata(path) {
        Ok(found) if found.is_folder => {
            return Shown {
                lines: alloc::vec![format!("{name} is a folder, and Peek shows files.")],
                about: String::from("Nothing to show"),
            };
        }
        Ok(found) => found.size,
        Err(error) => {
            return Shown {
                lines: unreadable(name, error),
                about: String::from("Nothing to show"),
            };
        }
    };
    let mut bytes = alloc::vec![0u8; MAX_BYTES.min(size as usize)];
    let mut read = 0;
    while read < bytes.len() {
        match fs::read_at(path, read as u64, &mut bytes[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) => {
                return Shown {
                    lines: unreadable(name, error),
                    about: String::from("Nothing to show"),
                };
            }
        }
    }
    bytes.truncate(read);
    let part = if (read as u64) < size { format!(", the first {} KB of it", MAX_BYTES / 1024) } else { String::new() };
    // Text is what reads as text: no byte that only other files have. What
    // is cut off in the middle of a character at the very end still is.
    let text = match core::str::from_utf8(&bytes) {
        Ok(text) => Some(text),
        Err(error) if error.error_len().is_none() => core::str::from_utf8(&bytes[..error.valid_up_to()]).ok(),
        Err(_) => None,
    };
    match text.filter(|text| !text.contains('\0')) {
        Some(text) => {
            let lines = text_lines(text);
            test_line!("peek", "shows {path} as text: {} lines", lines.len());
            Shown {
                about: format!("Text, {} lines, {size} bytes{part}", lines.len()),
                lines,
            }
        }
        None => {
            let lines = byte_lines(&bytes);
            test_line!("peek", "shows {path} as bytes: {} lines", lines.len());
            Shown {
                about: format!("Not text: {size} bytes as numbers{part}"),
                lines,
            }
        }
    }
}

/// What the window shows when no file was named.
fn nothing() -> Shown {
    test_line!("peek", "shows nothing");
    Shown {
        lines: [
            "Peek shows what a file holds: text as text, and anything else as",
            "numbers.",
            "",
            "In the File Explorer, click a file with the right mouse button and",
            "choose \"Open with...\". Peek is in that list once the system knows",
            "the program:",
            "",
            "    reg set system/programs/peek = /samples/peek.app",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        about: String::from("No file"),
    }
}

struct View {
    window: Rc<Window>,
    /// The file that is shown, if there is one.
    file: Option<String>,
    shown: Shown,
    size: (i32, i32),
    /// The first line that is in view.
    top: usize,
    scrollbar: Scrollbar,
    scrolling: bool,
}

impl View {
    fn list(&self) -> Rect {
        let (width, height) = self.size;
        Rect::new(0, 0, width, (height - theme::STATUS_HEIGHT).max(0))
    }

    fn rows(&self) -> usize {
        ((self.list().h - 2 * INSET) / LINE).max(1) as usize
    }

    fn scroll_to(&mut self, top: usize) {
        self.top = top.min(self.shown.lines.len().saturating_sub(self.rows()));
    }

    fn scroll_by(&mut self, lines: isize) {
        self.scroll_to(self.top.saturating_add_signed(lines));
    }

    fn arrange(&mut self) {
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.scroll_to(self.top);
        let list = self.list();
        self.scrollbar.set(
            Rect::new(list.right() - theme::SCROLLBAR, list.y, theme::SCROLLBAR, list.h),
            self.shown.lines.len(),
            self.rows(),
            self.top,
        );
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let list = self.list();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let cells = ((list.w - 2 * INSET - theme::SCROLLBAR) / CELL).max(1) as usize;
        for row in 0..self.rows() {
            let Some(line) = self.shown.lines.get(self.top + row) else {
                break;
            };
            // What does not fit is cut off: the window can be made wider.
            let fits: String = text::signs(line).take(cells).collect();
            painter.text(INSET, INSET + row as i32 * LINE, &fits, theme::TEXT);
        }
        self.scrollbar.paint(&mut painter, false);

        let status = Rect::new(0, list.bottom(), bounds.w, theme::STATUS_HEIGHT);
        painter.fill(status, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, status.y, bounds.w, 1), theme::DIVIDER);
        painter.text(theme::PADDING, text_y(status) + 1, &self.shown.about, theme::TEXT_MUTED);
    }

    fn draw(&mut self) {
        self.arrange();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// Shows another file.
    fn open(&mut self, path: &str) {
        let name = path.rsplit('/').next().unwrap_or(path);
        self.window.set_title(&format!("{name} - {TITLE}"));
        self.shown = look_at(path);
        self.file = Some(String::from(path));
        self.top = 0;
    }

    /// Lets the user choose a file, beginning where the last one is.
    fn choose(&mut self) {
        let window = self.window.clone();
        let folder = self.file.as_deref().and_then(|file| file.rsplit_once('/')).map_or("/Home", |(folder, _)| folder);
        let folder = String::from(if folder.is_empty() { "/" } else { folder });
        let chosen = widgets::pick_file(&window, &mut |canvas| self.paint(canvas), false, &folder, "");
        self.arrange();
        if let Some(path) = chosen {
            self.open(&path);
        }
    }

    /// Shows another file of the same folder: the next one, or the one before.
    fn go_on(&mut self, forward: bool) {
        let Some((folder, name)) = self.file.as_deref().and_then(|file| file.rsplit_once('/')) else {
            return;
        };
        let found = fs::list(if folder.is_empty() { "/" } else { folder });
        let mut names: Vec<String> = match found {
            Ok(found) => found.into_iter().filter(|entry| !entry.is_folder).map(|entry| entry.name).collect(),
            Err(error) => {
                // The user has given Peek the one file, and nothing beside it.
                self.shown.about = match error {
                    Error::NotAllowed => String::from("Peek has no permission to read the other files here."),
                    error => format!("The other files here: {}", shown(&fs::describe(error))),
                };
                return;
            }
        };
        names.sort();
        let is_next = |other: &&String| if forward { other.as_str() > name } else { other.as_str() < name };
        let next = if forward { names.iter().find(is_next) } else { names.iter().rfind(is_next) };
        if let Some(next) = next {
            let path = format!("{folder}/{next}");
            self.open(&path);
        }
    }

    /// Returns whether the window is to stay.
    fn handle(&mut self, event: WindowEvent) -> bool {
        let page = self.rows().saturating_sub(1).max(1) as isize;
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return false,
            WindowEvent::Key(key) if key.is_ctrl('o') => self.choose(),
            WindowEvent::Key(key) if key.is_ctrl('v') => {
                if let Some(path) = clipboard::files().and_then(|(paths, _)| first_of(paths)) {
                    self.open(&path);
                }
            }
            // What is carried over the window the program may not have yet. Any file can be shown.
            WindowEvent::DragOver { .. } => {
                let is_file = matches!(self.window.carried(), Some(Carried::Files(_)));
                self.window.answer_drop(if is_file { Effect::Use } else { Effect::Nothing });
            }
            WindowEvent::Drop { .. } => {
                if let Some(Carried::Files(paths)) = self.window.carried()
                    && let Some(path) = first_of(paths)
                {
                    self.open(&path);
                }
            }
            WindowEvent::Key(key) if key.pressed => match key.key {
                Key::Up => self.scroll_by(-1),
                Key::Down => self.scroll_by(1),
                Key::PageUp => self.scroll_by(-page),
                Key::PageDown => self.scroll_by(page),
                Key::Left => self.go_on(false),
                Key::Right => self.go_on(true),
                Key::Home => self.scroll_to(0),
                Key::End => self.scroll_to(usize::MAX),
                Key::Escape => return false,
                _ => {}
            },
            WindowEvent::Wheel { delta, .. } => self.scroll_by(delta as isize * WHEEL_LINES),
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                ..
            } if self.scrollbar.needed() && self.scrollbar.contains(x, y) => {
                self.scrolling = true;
                if let Some(top) = self.scrollbar.press(x, y) {
                    self.scroll_to(top);
                }
            }
            WindowEvent::MouseMove { x, y } if self.scrolling => {
                if let Some(top) = self.scrollbar.drag(x, y) {
                    self.scroll_to(top);
                }
            }
            WindowEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                self.scrolling = false;
                self.scrollbar.release();
            }
            _ => {}
        }
        true
    }
}

/// Where the program begins: with its window, and with the file it was
/// started for, if it was started for one.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("Peek shows itself in a window, and the system has given it none.");
        return 1;
    };
    let file = env::arguments().next().filter(|file| !file.is_empty());
    let mut view = View {
        window,
        file: None,
        shown: if file.is_some() { Shown { lines: Vec::new(), about: String::new() } } else { nothing() },
        size: (0, 0),
        top: 0,
        scrollbar: Scrollbar::new(true),
        scrolling: false,
    };
    if let Some(file) = file {
        view.open(file);
    }
    loop {
        view.draw();
        let mut event = view.window.next_event();
        // Everything that has piled up, before the window is drawn again.
        loop {
            if !view.handle(event) {
                return 0;
            }
            match view.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}
