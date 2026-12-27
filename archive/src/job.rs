//! Work in a small window: how far it is, "Cancel", and a question where a name
//! is taken. The window closes by itself unless there is something to say.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_archive::printable;
use duffos_archive::volume::{Answer, Failure, Progress, Taken, Watch};
use duffos_archive::words::Job;
use duffos_explorer::{several, words};
use duffos_sdk::files::{Timestamp, path};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, TICK_LINE, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{shown, t, tf, tr};
use duffos_sdk::{test_line, time};

use crate::work;

/// The window as it is while there is only a bar in it. A question needs more
/// room in some languages: it has four buttons next to each other.
const WIDTH: i32 = 480;
const HEIGHT: usize = 170;
/// Blank space between the edge of the window and what is in it.
const INSET: i32 = 18;
/// Where the text begins, from the left edge: beside the sign.
const TEXT_LEFT: i32 = INSET + icons::LARGE as i32 + 12;
/// Height of a line of text.
const LINE: i32 = 20;
/// Height of the bar.
const BAR: i32 = 8;
/// The bar is not drawn more often than this.
const DRAW_MS: u64 = 60;
/// So many things that went wrong are named; the others are counted.
const MOST_NAMED: usize = 6;

/// What the window shows.
enum Shows {
    /// How far it is.
    Bar,
    /// Lines of text, the first one in bold letters, with a sign.
    Text(Icon, Vec<String>),
}

/// Something in the window that can be pressed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Button(usize),
    Tick,
}

struct View {
    window: Rc<Window>,
    /// What is being worked at, and how much of it is done.
    name: String,
    done: u64,
    total: u64,
    drawn_ms: u64,
    cancelled: bool,
    shows: Shows,
    /// The last one is the one that Escape and closing the window choose.
    buttons: Vec<&'static str>,
    /// The number of the button that stands out in a question. The keyboard is there first.
    main: usize,
    /// The words of the box to tick, if there is one, and whether it is.
    tick: Option<&'static str>,
    ticked: bool,
    focus: Part,
    hovered: Option<Part>,
    pressed: Option<Part>,
    /// What was answered for all that follow.
    for_all: Option<Answer>,
}

impl View {
    fn new(window: Rc<Window>) -> Self {
        window.ask_size(WIDTH as usize, HEIGHT);
        Self {
            window,
            name: String::new(),
            done: 0,
            total: 0,
            drawn_ms: 0,
            cancelled: false,
            shows: Shows::Bar,
            buttons: Vec::from([tr("Cancel")]),
            main: 0,
            tick: None,
            ticked: false,
            focus: Part::Button(0),
            hovered: None,
            pressed: None,
            for_all: None,
        }
    }

    // --- Drawing -------------------------------------------------------------

    fn button_rects(&self, bounds: Rect) -> Vec<Rect> {
        widgets::button_rects(&self.buttons, bounds.w - INSET, bounds.h - INSET - theme::CONTROL_HEIGHT)
    }

    fn tick_rect(&self, bounds: Rect) -> Rect {
        let y = bounds.h - INSET - theme::CONTROL_HEIGHT - 10 - TICK_LINE;
        Rect::new(TEXT_LEFT, y, bounds.w - INSET - TEXT_LEFT, TICK_LINE)
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let room = bounds.w - INSET - TEXT_LEFT;
        let line_y = |line: usize| INSET + line as i32 * LINE + (LINE - CELL_H as i32) / 2;
        match &self.shows {
            Shows::Bar => {
                painter.icon(Icon::Archive, icons::LARGE, INSET, INSET, theme::ACCENT);
                painter.text_fitted(TEXT_LEFT, line_y(0), &self.name, room, theme::TEXT, Weight::Regular);
                let bar = Rect::new(TEXT_LEFT, INSET + LINE + 8, room, BAR);
                painter.round(bar, BAR / 2, theme::DIVIDER);
                let filled = (bar.w as u128 * u128::from(self.done.min(self.total))).checked_div(self.total.into()).unwrap_or(0) as i32;
                if filled > 0 {
                    painter.round(Rect::new(bar.x, bar.y, filled.max(BAR), BAR), BAR / 2, theme::ACCENT_MARK);
                }
                if self.total > 0 {
                    let text = tf!("{done} of {total}", done = words::size(self.done), total = words::size(self.total));
                    painter.text_fitted(TEXT_LEFT, bar.bottom() + 8, &text, room, theme::TEXT_MUTED, Weight::Regular);
                }
            }
            Shows::Text(sign, lines) => {
                painter.icon(*sign, icons::LARGE, INSET, INSET, theme::ACCENT);
                for (index, line) in lines.iter().enumerate() {
                    let (color, weight) = if index == 0 { (theme::TEXT, Weight::Bold) } else { (theme::TEXT, Weight::Regular) };
                    painter.text_fitted(TEXT_LEFT, line_y(index), line, room, color, weight);
                }
            }
        }
        if let Some(words) = self.tick {
            let area = self.tick_rect(bounds);
            let (hovered, focused) = (self.hovered == Some(Part::Tick), self.focus == Part::Tick);
            widgets::tick_box(&mut painter, area, area.right(), words, self.ticked, hovered, focused);
        }
        for (index, rect) in self.button_rects(bounds).into_iter().enumerate() {
            let part = Part::Button(index);
            let is_main = index == self.main && !matches!(self.shows, Shows::Bar);
            let touch = Touch::new(self.hovered == Some(part), self.pressed == Some(part))
                .focused(self.focus == part && self.buttons.len() > 1);
            widgets::button(&mut painter, rect, self.buttons[index], if is_main { Look::Primary } else { Look::Plain }, touch);
        }
    }

    fn draw(&mut self) {
        self.drawn_ms = time::uptime_ms();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    // --- Input ----------------------------------------------------------------

    fn part_at(&self, x: i32, y: i32) -> Option<Part> {
        let (width, height) = self.window.size();
        let bounds = Rect::new(0, 0, width as i32, height as i32);
        if self.tick.is_some() && self.tick_rect(bounds).contains(x, y) {
            return Some(Part::Tick);
        }
        self.button_rects(bounds).iter().position(|rect| rect.contains(x, y)).map(Part::Button)
    }

    /// The parts, in the order in which Tab goes through them.
    fn parts(&self) -> Vec<Part> {
        let tick = self.tick.map(|_| Part::Tick);
        (0..self.buttons.len()).map(Part::Button).chain(tick).collect()
    }

    /// The part so many further on, or as many back.
    fn go(&mut self, steps: usize, back: bool) {
        let parts = self.parts();
        let at = parts.iter().position(|part| *part == self.focus).unwrap_or(0);
        let steps = if back { parts.len() - steps } else { steps };
        self.focus = parts[(at + steps) % parts.len()];
    }

    fn act(&mut self, part: Part) -> Option<usize> {
        match part {
            Part::Button(index) => Some(index),
            Part::Tick => {
                self.ticked = !self.ticked;
                None
            }
        }
    }

    fn key(&mut self, key: KeyEvent) -> Option<usize> {
        match key.key {
            Key::Escape => return Some(self.buttons.len() - 1),
            Key::Enter if self.focus == Part::Tick => return Some(self.main),
            Key::Enter | Key::Character(' ') => return self.act(self.focus),
            Key::Tab => self.go(1, key.modifiers.shift),
            Key::Left | Key::Up => self.go(1, true),
            Key::Right | Key::Down => self.go(1, false),
            _ => {}
        }
        None
    }

    /// Takes an event. The number of the button that was chosen with it, if one
    /// was, and whether anything looks different now.
    fn handle(&mut self, event: WindowEvent) -> (Option<usize>, bool) {
        let chosen = match event {
            WindowEvent::Close | WindowEvent::CloseRequest => Some(self.buttons.len() - 1),
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseMove { x, y } => {
                let hovered = self.part_at(x, y);
                let changed = hovered != self.hovered;
                self.hovered = hovered;
                return (None, changed);
            }
            WindowEvent::MouseLeave => return (None, self.hovered.take().is_some()),
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, .. } => {
                self.hovered = self.part_at(x, y);
                self.pressed = self.hovered;
                if let Some(part) = self.pressed {
                    self.focus = part;
                }
                None
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => match self.pressed.take() {
                Some(part) if self.part_at(x, y) == Some(part) => self.act(part),
                _ => None,
            },
            WindowEvent::Resized | WindowEvent::Focus(_) => None,
            _ => return (None, false),
        };
        (chosen, true)
    }

    /// Shows a name and sentences about it with these buttons until one of them is
    /// chosen, and says which. It begins with the `main` one.
    fn ask(
        &mut self,
        sign: Icon,
        name: String,
        sentences: &[String],
        (buttons, main): (Vec<&'static str>, usize),
        tick: Option<&'static str>,
    ) -> usize {
        let told = alloc::format!("{name} / {}", sentences.join(" / "));
        // The buttons end at the right, so the first one shows how wide they are.
        let first = widgets::button_rects(&buttons, 0, 0).first().map_or(0, |first| first.x);
        let width = WIDTH.max(2 * INSET - first);
        let columns = ((width - INSET - TEXT_LEFT) / CELL_W as i32) as usize;
        let mut lines = Vec::from([name]);
        lines.extend(sentences.iter().flat_map(|sentence| widgets::wrap(sentence, columns)));
        let around = 2 * INSET + theme::CONTROL_HEIGHT + 10 + if tick.is_some() { TICK_LINE + 10 } else { 0 };
        let height = (lines.len() as i32 * LINE + around) as usize;
        let mark = |ticked: bool| if ticked { 'x' } else { ' ' };
        match tick {
            Some(words) => test_line!("archive", "asks: {told} [{}] ( ) {words}", buttons.join(" | ")),
            None => test_line!("archive", "says: {told} [{}]", buttons.join(" | ")),
        }
        let before = core::mem::replace(&mut self.buttons, buttons);
        self.main = main;
        (self.tick, self.ticked) = (tick, false);
        (self.focus, self.hovered, self.pressed) = (Part::Button(main), None, None);
        self.shows = Shows::Text(sign, lines);
        let (wide, high) = self.window.size();
        if width as usize > wide || height > high {
            self.window.ask_size(wide.max(width as usize), high.max(height));
        }
        self.draw();
        let chosen = loop {
            let (chosen, changed) = self.handle(self.window.next_event());
            if let Some(chosen) = chosen {
                break chosen;
            }
            if changed {
                self.draw();
            }
        };
        test_line!("archive", "answer: {}, box ({})", self.buttons[chosen], mark(self.ticked));
        self.shows = Shows::Bar;
        self.buttons = before;
        self.tick = None;
        (self.focus, self.hovered, self.pressed) = (Part::Button(0), None, None);
        self.draw();
        chosen
    }
}

/// One of two files: "3 KB, 6 December 2026, 12:50".
fn told((size, time): (u64, Option<Timestamp>)) -> String {
    alloc::format!("{}, {}", words::size(size), words::long_date(time))
}

/// The answers to the question what becomes of a file whose name is taken, in the
/// order of their buttons.
const ANSWERS: [(&str, Answer); 4] = [
    (t!("Replace"), Answer::Replace),
    (t!("Skip"), Answer::Skip),
    (t!("Keep both"), Answer::KeepBoth),
    (t!("Cancel"), Answer::Cancel),
];

impl Watch for View {
    fn go_on(&mut self, progress: Progress<'_>) -> bool {
        (self.done, self.total) = (progress.done, progress.total);
        if self.name != progress.name {
            self.name = printable(progress.name);
        }
        let mut changed = time::uptime_ms() - self.drawn_ms >= DRAW_MS;
        while let Some(event) = self.window.poll_event() {
            let (chosen, looks_different) = self.handle(event);
            changed |= looks_different;
            // There is only one button.
            self.cancelled |= chosen.is_some();
        }
        if changed {
            self.draw();
        }
        !self.cancelled
    }

    fn taken(&mut self, taken: Taken<'_>) -> Answer {
        if let Some(answer) = self.for_all {
            return answer;
        }
        // On the volume it is a whole path, in an archive it is not.
        let place = match taken.path.strip_prefix('/') {
            Some(_) => tf!("There is a file with this name in {folder}.", folder = path::parent(taken.path)),
            None => String::from(tr("There is a file with this name in the archive.")),
        };
        let name = printable(path::file_name(taken.path).unwrap_or(taken.path));
        let there = tf!("There: {file}", file = told(taken.there));
        let new = tf!("New: {file}", file = told(taken.new));
        let buttons = ANSWERS.map(|(label, _)| tr(label)).to_vec();
        let first = if several::may_lose_newer(taken.there.1, taken.new.1) { Answer::KeepBoth } else { Answer::Replace };
        let first = ANSWERS.iter().position(|(_, answer)| *answer == first).unwrap_or(0);
        let chosen = self.ask(Icon::Warning, name, &[place, there, new], (buttons, first), Some(tr("For all that follow")));
        let answer = ANSWERS[chosen].1;
        if self.ticked {
            self.for_all = Some(answer);
        }
        answer
    }
}

/// Does the work, and shows how far it is. Returns the code to end with.
pub fn run(window: Rc<Window>, job: &Job) -> i32 {
    let title = match job {
        Job::Pack { archive, .. } => tf!("Compressing to {name}", name = path::file_name(archive).unwrap_or(archive)),
        Job::Unpack { archive, .. } => tf!("Extracting {name}", name = path::file_name(archive).unwrap_or(archive)),
    };
    window.set_title(&title);
    test_line!("archive", "{title}");
    let mut view = View::new(window);
    view.draw();
    let outcome = work::run(job, &mut view);
    if outcome.end.is_ok() || outcome.done.files > 0 {
        test_line!("archive", "{} Skipped: {}, left out: {}", outcome.told(), outcome.done.skipped, outcome.done.failed.len());
    }
    let Some(trouble) = outcome.trouble() else { return 0 };
    // Whoever has cancelled it knows.
    if outcome.end == Err(Failure::Cancelled) {
        test_line!("archive", "cancelled");
        return crate::NOT_ALL;
    }
    let mut sentences = Vec::from([alloc::format!("{}", shown(&trouble))]);
    sentences.extend(outcome.done.told(MOST_NAMED));
    if outcome.done.failed.len() > MOST_NAMED {
        sentences.push(tf!("and {count} more", count = outcome.done.failed.len() - MOST_NAMED));
    }
    view.ask(Icon::Warning, title, &sentences, (Vec::from([tr("OK")]), 0), None);
    crate::NOT_ALL
}
