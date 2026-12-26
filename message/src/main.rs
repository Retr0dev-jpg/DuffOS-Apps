//! Message: a question, or something the user has to know, in a window of
//! its own.
//!
//! A program that has no window to ask in starts this one and waits for
//! it. The Desktop is such a program: what it draws lies behind every
//! window, and a question painted there could lie behind one too.
//!
//! ```text
//! message.app [--warning] <heading> <text> [<button> ...]
//! message.app --pick open|save|folder <program> <folder> <name>
//! ```
//!
//! The heading goes into the title bar. Without a button there is "OK". What it
//! shows is in the language of the user already: the one who asks says it.
//! The first button is the one Enter chooses; the last one changes
//! nothing, and Escape and closing the window choose it. The program ends
//! with the code of the button that was chosen (`files::ask::code_of`): 10
//! for the first one, 11 for the second, 12 for the third.
//!
//! With `--pick` it lets the user choose a file or a folder for another program. That is for the system
//! alone, which starts it so when a program asks for it (`pick::begin` in the SDK), and gives that
//! program what was chosen. Started so by anybody else it shows the panel, and nobody has a use for
//! the answer.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{CELL_H, CELL_W};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::Key;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, ChooserPanel, Look, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{tf, tr, tr_name};
use duffos_sdk::pick::{self, Wanted};
use duffos_sdk::{env, files as fs, println, test_line};
use files::ask;

duffos_sdk::program! {
    main: main,
    id: "message",
    name: "Message",
    version: env!("CARGO_PKG_VERSION"),
    window: "460x170",
    window_min: "320x150",
    icon: "info",
    about: "Shows a question of another program in a window.",
}

/// Blank space between the edge of the window and what is in it.
const INSET: i32 = 18;
/// Blank space between the sign and the text.
const SIGN_GAP: i32 = 12;
/// Height of a line of the text.
const LINE: i32 = 20;
/// Blank space between two buttons.
const BUTTON_GAP: i32 = 8;
/// The window is made as high as the text needs, up to this many lines:
/// what a program has to say in more lines than that is not a message.
const MOST_LINES: usize = 14;
/// The code of a program that was not told what to show.
const NOTHING_TO_SHOW: i32 = 1;
/// The first word for a file that is to be chosen, and the code of a program that has nothing to say
/// about one.
const PICK: &str = "--pick";
const NOTHING_CHOSEN: i32 = 1;

struct View {
    window: Rc<Window>,
    text: String,
    buttons: Vec<String>,
    warning: bool,
    /// The button the keyboard is on.
    focus: usize,
    hovered: Option<usize>,
    pressed: Option<usize>,
}

impl View {
    /// Where the buttons are in a client area of this size: along the
    /// bottom, the last one at the right edge.
    fn button_rects(&self, width: i32, height: i32) -> Vec<Rect> {
        let y = height - INSET - theme::CONTROL_HEIGHT;
        let mut x = width - INSET;
        let mut rects = Vec::with_capacity(self.buttons.len());
        for label in self.buttons.iter().rev() {
            let wide = widgets::button_width(label);
            x -= wide;
            rects.push(Rect::new(x, y, wide, theme::CONTROL_HEIGHT));
            x -= BUTTON_GAP;
        }
        rects.reverse();
        rects
    }

    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        let (width, height) = self.window.size();
        self.button_rects(width as i32, height as i32).iter().position(|rect| rect.contains(x, y))
    }

    /// Where the text begins, from the left edge: beside the sign.
    const TEXT_LEFT: i32 = INSET + icons::LARGE as i32 + SIGN_GAP;
    /// What a window needs in height beside the lines of its text: the
    /// blank space above them, between them and the buttons and below the
    /// buttons, and the buttons.
    const AROUND_TEXT: i32 = 2 * INSET + theme::CONTROL_HEIGHT + INSET / 2;

    /// The text in lines that fit beside the sign in a client area of this
    /// width.
    fn lines(&self, width: i32) -> Vec<String> {
        let columns = ((width - Self::TEXT_LEFT - INSET) / CELL_W as i32).max(1) as usize;
        widgets::wrap(&self.text, columns)
    }

    /// Makes the window as high as the text needs, if it is not: a list
    /// of facts has more lines than a question.
    fn fit(&self) {
        let (width, height) = self.window.size();
        let lines = self.lines(width as i32).len().min(MOST_LINES);
        let needed = (lines as i32 * LINE + Self::AROUND_TEXT) as usize;
        if needed > height {
            self.window.ask_size(width, needed);
        }
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let sign = if self.warning { Icon::Warning } else { Icon::Info };
        painter.icon(sign, icons::LARGE, INSET, INSET, theme::ACCENT);
        let left = Self::TEXT_LEFT;
        let columns = ((bounds.w - left - INSET) / CELL_W as i32).max(1) as usize;
        // The lines that find room above the buttons; the last of them
        // ends with dots if there are more.
        let room = ((bounds.h - Self::AROUND_TEXT) / LINE).max(1) as usize;
        let mut lines = self.lines(bounds.w);
        if lines.len() > room {
            lines.truncate(room);
            if let Some(last) = lines.last_mut() {
                let kept: String = last.chars().take(columns.saturating_sub(3)).collect();
                *last = kept + "...";
            }
        }
        for (index, line) in lines.iter().enumerate() {
            let y = INSET + index as i32 * LINE + (LINE - CELL_H as i32) / 2;
            painter.text(left, y, line, theme::TEXT);
        }
        for (index, rect) in self.button_rects(bounds.w, bounds.h).into_iter().enumerate() {
            let look = if index == 0 { Look::Primary } else { Look::Plain };
            let touch = Touch::new(self.hovered == Some(index), self.pressed == Some(index))
                .focused(self.focus == index && self.buttons.len() > 1);
            widgets::button(&mut painter, rect, &self.buttons[index], look, touch);
        }
    }

    fn draw(&self) {
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// Shows the window until the user has answered. Returns the number of
    /// the button that was chosen.
    fn run(&mut self) -> usize {
        let last = self.buttons.len() - 1;
        self.draw();
        loop {
            match self.window.next_event() {
                // Closing the window changes nothing.
                WindowEvent::Close | WindowEvent::CloseRequest => return last,
                WindowEvent::Key(key) if key.pressed => match key.key {
                    Key::Escape => return last,
                    Key::Enter | Key::Character(' ') => return self.focus,
                    Key::Tab if key.modifiers.shift => self.focus = (self.focus + last) % self.buttons.len(),
                    Key::Tab => self.focus = (self.focus + 1) % self.buttons.len(),
                    Key::Left | Key::Up => self.focus = self.focus.saturating_sub(1),
                    Key::Right | Key::Down => self.focus = (self.focus + 1).min(last),
                    _ => continue,
                },
                WindowEvent::MouseMove { x, y } => {
                    let hovered = self.button_at(x, y);
                    if hovered == self.hovered {
                        continue;
                    }
                    self.hovered = hovered;
                }
                WindowEvent::MouseLeave => {
                    if self.hovered.take().is_none() {
                        continue;
                    }
                }
                WindowEvent::MouseDown {
                    x,
                    y,
                    button: MouseButton::Left,
                    ..
                } => match self.button_at(x, y) {
                    Some(index) => {
                        self.pressed = Some(index);
                        self.hovered = Some(index);
                        self.focus = index;
                    }
                    None => continue,
                },
                WindowEvent::MouseUp {
                    x,
                    y,
                    button: MouseButton::Left,
                } => match self.pressed.take() {
                    Some(index) if self.button_at(x, y) == Some(index) => return index,
                    Some(_) => {}
                    None => continue,
                },
                WindowEvent::Resized | WindowEvent::Focus(_) => {}
                _ => continue,
            }
            self.draw();
        }
    }
}

/// Lets the user choose a file for another program, as the words say.
fn choose<'a>(mut words: impl Iterator<Item = &'a str>) -> i32 {
    let wanted = match words.next() {
        Some("open") => Wanted::File,
        Some("save") => Wanted::Name,
        Some("folder") => Wanted::Folder,
        _ => return NOTHING_CHOSEN,
    };
    let [program, folder, name] = core::array::from_fn(|_| words.next().unwrap_or_default());
    let Some(window) = Window::open() else {
        return NOTHING_CHOSEN;
    };
    let mut panel = ChooserPanel::new(program, wanted, folder, name);
    window.set_title(&format!("{}: {}", tr_name(program), panel.title()));
    while let Some(path) = panel.run(&window) {
        match pick::finish(&path) {
            Ok(()) => return 0,
            Err(error) => {
                let why = fs::error(error);
                test_line!("picker", "not that one: {}", widgets::explain_in_english(why));
                panel.refuse(why);
            }
        }
    }
    NOTHING_CHOSEN
}

/// Where the program begins.
fn main() -> i32 {
    if env::arguments().next() == Some(PICK) {
        return choose(env::arguments().skip(1));
    }
    let mut arguments = env::arguments().peekable();
    let warning = arguments.next_if_eq(&ask::WARNING).is_some();
    let (Some(heading), Some(text)) = (arguments.next(), arguments.next()) else {
        println!(
            "{}",
            tf!(
                "Message shows a question of another program: message.app [{warning}] <heading> <text> [<button> ...]",
                warning = ask::WARNING
            )
        );
        return NOTHING_TO_SHOW;
    };
    let mut buttons: Vec<String> = arguments.take(ask::MAX_BUTTONS).filter(|label| !label.is_empty()).map(String::from).collect();
    if buttons.is_empty() {
        buttons.push(String::from(tr("OK")));
    }
    let Some(window) = Window::open() else {
        println!("{}", tr("Message shows its text in a window, and the system has given it none."));
        return NOTHING_TO_SHOW;
    };
    window.set_title(heading);
    test_line!("message", "{heading}: {} [{}]", text.replace('\n', " "), buttons.join(" | "));
    let mut view = View {
        window,
        text: String::from(text),
        buttons,
        warning,
        focus: 0,
        hovered: None,
        pressed: None,
    };
    view.fit();
    let chosen = view.run();
    test_line!("message", "answer: {}", view.buttons[chosen]);
    ask::code_of(chosen)
}
