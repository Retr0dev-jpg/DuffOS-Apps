//! The window: what is printed and where, how far it is, and what is wrong.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_print::address::Address;
use duffos_print::send::{News, Sent, Unsent};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::{test_line, time};

use crate::sending::{self, Sending, State, Task};

const WIDTH: i32 = 500;
/// Blank space between the edge of the window and what is in it.
const INSET: i32 = 18;
/// Where the text begins, from the left edge: beside the sign.
const TEXT_LEFT: i32 = INSET + icons::LARGE as i32 + 12;
/// Height of a line of text.
const LINE: i32 = 20;
/// Height of the bar.
const BAR: i32 = 8;
/// From the upper edge of the window to the first line below the bar.
const BELOW_BAR: i32 = INSET + LINE + 8 + BAR + 8;
/// The window closes by itself so long after everything went well.
const LINGER_MS: u64 = 2000;
/// After so long whoever has cancelled can close the window as well. A key that is held down
/// says the same again and again, and is not meant that way.
const AGAIN_MS: u64 = 1000;

/// What has become of a document.
enum Outcome {
    Printed(Sent),
    Cancelled,
    /// What is wrong, in a sentence for the user.
    Wrong(String),
}

/// What the window says.
struct View<'a> {
    window: Rc<Window>,
    task: &'a Task,
    /// The name of the printer.
    printer: String,
    sign: Icon,
    /// How much of the document has gone to the printer, in thousandths.
    done: u32,
    text: String,
    /// The last one is the one that Escape and closing the window choose.
    buttons: Vec<&'static str>,
    focus: usize,
    hovered: Option<usize>,
    pressed: Option<usize>,
}

impl View<'_> {
    fn button_rects(&self, bounds: Rect) -> Vec<Rect> {
        widgets::button_rects(&self.buttons, bounds.w - INSET, bounds.h - INSET - theme::CONTROL_HEIGHT)
    }

    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        let (width, height) = self.window.size();
        self.button_rects(Rect::new(0, 0, width as i32, height as i32)).iter().position(|rect| rect.contains(x, y))
    }

    /// The text in lines that fit into a window of this width.
    fn lines(&self, width: i32) -> Vec<String> {
        widgets::wrap(&self.text, ((width - TEXT_LEFT - INSET) / CELL_W as i32) as usize)
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        painter.icon(self.sign, icons::LARGE, INSET, INSET, theme::ACCENT);
        let room = bounds.w - INSET - TEXT_LEFT;
        let in_line = (LINE - CELL_H as i32) / 2;
        painter.text_fitted(TEXT_LEFT, INSET + in_line, &self.task.title, room, theme::TEXT, Weight::Bold);
        let bar = Rect::new(TEXT_LEFT, INSET + LINE + 8, room, BAR);
        painter.round(bar, BAR / 2, theme::DIVIDER);
        let filled = bar.w * self.done as i32 / 1000;
        if filled > 0 {
            painter.round(Rect::new(bar.x, bar.y, filled.max(BAR), BAR), BAR / 2, theme::ACCENT_MARK);
        }
        for (index, line) in self.lines(bounds.w).iter().enumerate() {
            painter.text(TEXT_LEFT, BELOW_BAR + index as i32 * LINE + in_line, line, theme::TEXT);
        }
        for (index, rect) in self.button_rects(bounds).into_iter().enumerate() {
            let look = if index == 0 && self.buttons.len() > 1 { Look::Primary } else { Look::Plain };
            let touch = Touch::new(self.hovered == Some(index), self.pressed == Some(index))
                .focused(self.focus == index && self.buttons.len() > 1);
            widgets::button(&mut painter, rect, self.buttons[index], look, touch);
        }
    }

    fn draw(&self) {
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// Says something else, with these buttons.
    fn say(&mut self, sign: Icon, text: String, buttons: &[&'static str]) {
        if self.text == text && self.buttons == buttons {
            return;
        }
        test_line!("print", "says: {text} [{}]", buttons.join(" | "));
        (self.sign, self.text) = (sign, text);
        if self.buttons != buttons {
            self.buttons = buttons.to_vec();
            (self.focus, self.hovered, self.pressed) = (0, None, None);
        }
        // What is wrong with a printer takes more lines than where a page goes. The window only
        // grows: one that is now this high and now that is worse than one with room to spare.
        let (width, height) = self.window.size();
        let lines = self.lines(width as i32).len() as i32;
        let needed = (BELOW_BAR + lines * LINE + 10 + theme::CONTROL_HEIGHT + INSET) as usize;
        if needed > height {
            self.window.ask_size(width, needed);
        }
    }

    /// Says how far it is.
    fn say_news(&mut self, news: News) {
        let printer = &self.printer;
        let mut sign = Icon::Printer;
        let (done, text) = match news {
            News::Asking => (0, tf!("Looking for {printer}...", printer = printer)),
            News::Sending { page, pages } => (
                (page.saturating_sub(1).saturating_mul(1000) / pages.max(1)).min(1000),
                tf!("Page {page} of {pages} to {printer}", page = page, pages = pages, printer = printer),
            ),
            News::Handing => (0, tf!("To {printer}", printer = printer)),
            News::PrintingPage { page, pages } => {
                (1000, tf!("{printer} is printing page {page} of {pages}", printer = printer, page = page, pages = pages))
            }
            News::Printing => (1000, tf!("{printer} is printing", printer = printer)),
            News::Waiting => (1000, tf!("{printer} has another document to print first.", printer = printer)),
            News::Busy => (0, tf!("{printer} is busy. Printing begins as soon as it has time.", printer = printer)),
            News::Stalled => (self.done, tf!("{printer} takes nothing at the moment. It should show itself why.", printer = printer)),
            News::Trouble(trouble) => {
                sign = Icon::Warning;
                (self.done, String::from(tr(trouble.words())))
            }
        };
        self.done = done;
        self.say(sign, text, &[tr("Cancel")]);
    }

    /// Takes an event. The number of the button that was chosen with it, if one was.
    fn handle(&mut self, event: WindowEvent) -> Option<usize> {
        let last = self.buttons.len() - 1;
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return Some(last),
            WindowEvent::Key(KeyEvent { pressed: true, key, modifiers, .. }) => match key {
                Key::Escape => return Some(last),
                Key::Enter | Key::Character(' ') => return Some(self.focus),
                Key::Tab if modifiers.shift => self.focus = (self.focus + last) % self.buttons.len(),
                Key::Tab => self.focus = (self.focus + 1) % self.buttons.len(),
                Key::Left | Key::Up => self.focus = self.focus.saturating_sub(1),
                Key::Right | Key::Down => self.focus = (self.focus + 1).min(last),
                _ => return None,
            },
            WindowEvent::MouseMove { x, y } => {
                let hovered = self.button_at(x, y);
                if core::mem::replace(&mut self.hovered, hovered) == hovered {
                    return None;
                }
            }
            WindowEvent::MouseLeave if self.hovered.take().is_none() => return None,
            WindowEvent::MouseLeave | WindowEvent::Resized | WindowEvent::Focus(_) => {}
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, .. } => {
                self.hovered = self.button_at(x, y);
                self.pressed = self.hovered;
                self.focus = self.pressed.unwrap_or(self.focus);
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                let pressed = self.pressed.take();
                if pressed.is_some() && self.button_at(x, y) == pressed {
                    return pressed;
                }
            }
            _ => return None,
        }
        self.draw();
        None
    }

    /// Shows how the document gets to the printer, and lets the user give it up.
    fn send(&mut self) -> Outcome {
        let Some(printer) = self.task.printer() else {
            return Outcome::Wrong(String::from(tr("The printer is not in the list any more. Somebody has removed it in the settings.")));
        };
        self.printer = printer.name.clone();
        let address = match Address::parse(&printer.address) {
            Ok(address) => address,
            Err(error) => return Outcome::Wrong(tf!("The printer cannot be found: {why}.", why = shown(&error))),
        };
        self.done = 0;
        self.say_news(News::Asking);
        self.draw();
        let Ok(sending) = Sending::start(self.task, address, &printer, &self.window) else {
            return Outcome::Wrong(String::from(tr("There is not enough memory to print.")));
        };
        let mut cancelled_ms = None;
        loop {
            // The thread tells this window about everything, and an event may have been about an
            // older state than this.
            match sending.state() {
                State::Over(result) => {
                    // Whoever has given it up does not care what else went wrong meanwhile.
                    let result = result.map_err(|why| if cancelled_ms.is_some() { Unsent::Cancelled } else { why });
                    sending::note(self.task, &self.printer, &result);
                    return match result {
                        Ok(sent) => Outcome::Printed(sent),
                        Err(Unsent::Cancelled) => Outcome::Cancelled,
                        Err(why) => Outcome::Wrong(alloc::format!("{}", shown(&why))),
                    };
                }
                State::Going(_) if cancelled_ms.is_some() => {}
                State::Going(news) => {
                    self.say_news(news);
                    self.draw();
                }
            }
            let event = self.window.next_event();
            if self.handle(event).is_none() {
                continue;
            }
            let is_over = match cancelled_ms {
                None => {
                    sending.stop();
                    cancelled_ms = Some(time::uptime_ms());
                    // No printer has anything of it yet, and while one is called there is nobody who
                    // hears that. The thread ends with the program.
                    matches!(sending.state(), State::Going(News::Asking))
                }
                // The printer is told that nobody wants the document any more, and may not answer.
                // Whoever closes the window does not wait for that.
                Some(then_ms) => time::uptime_ms() >= then_ms + AGAIN_MS,
            };
            if is_over {
                sending::note(self.task, &self.printer, &Err(Unsent::Cancelled));
                return Outcome::Cancelled;
            }
            self.say(Icon::Printer, String::from(tr("Printing is being cancelled...")), &[tr("Close")]);
            self.draw();
        }
    }

    /// Shows the window for a while, unless the user closes it.
    fn linger(&mut self) {
        let end_ms = time::uptime_ms() + LINGER_MS;
        loop {
            let left_ms = end_ms.saturating_sub(time::uptime_ms());
            match self.window.next_event_timeout(left_ms) {
                Some(event) if self.handle(event).is_none() => {}
                _ => return,
            }
        }
    }
}

/// Prints the document, and tries again as long as the user wants to. Whether it was printed. The
/// document is gone before the window is.
pub fn run(window: Rc<Window>, task: &Task) -> bool {
    window.set_title(&tf!("Printing {name}", name = task.title));
    window.ask_size(WIDTH as usize, window.size().1);
    let mut view = View {
        window,
        task,
        printer: String::new(),
        sign: Icon::Printer,
        done: 0,
        text: String::new(),
        buttons: Vec::from([tr("Cancel")]),
        focus: 0,
        hovered: None,
        pressed: None,
    };
    loop {
        let why = match view.send() {
            Outcome::Printed(sent) => {
                task.over();
                view.done = 1000;
                let text = if sent.is_printed {
                    tf!("Printed on {printer}.", printer = view.printer)
                } else {
                    tf!("Sent to {printer}.", printer = view.printer)
                };
                view.say(Icon::Printer, text, &[tr("Close")]);
                view.draw();
                view.linger();
                return true;
            }
            Outcome::Cancelled => {
                task.over();
                return false;
            }
            Outcome::Wrong(why) => why,
        };
        view.say(Icon::Warning, why, &[tr("Try again"), tr("Close")]);
        view.draw();
        let answer = loop {
            let event = view.window.next_event();
            if let Some(button) = view.handle(event) {
                break button;
            }
        };
        test_line!("print", "answer: {}", view.buttons[answer]);
        if answer != 0 {
            task.over();
            return false;
        }
    }
}
