//! Clock: a small DuffOS program that is not part of the system. It comes
//! as a package (`clock-1.0.0.duff`), and the Installer puts it into
//! `/Apps/Clock` and into the Menu.
//!
//! It shows the time in large digits and the date below them. `H` or a
//! click changes between the 24 hours of the day and twice 12; the program
//! keeps that in its own branch of the registry (`apps/clock/hours`), which
//! goes when the program is taken off the system.
//!
//! There are two versions of it, so that one can be installed over the
//! other: 1.0.0 shows hours and minutes; 1.1.0, which the package
//! `clock-seconds` builds from this same file with the feature `seconds`,
//! shows the seconds too.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::CELL_W;
use duffos_sdk::gui::keyboard::Key;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::time::{self, DateTime};
use duffos_sdk::{println, test_line};

/// Whether this is the version that shows the seconds.
const SECONDS: bool = cfg!(feature = "seconds");
const VERSION: &str = env!("CARGO_PKG_VERSION");

duffos_sdk::program! {
    main: main,
    id: "clock",
    name: "Clock",
    version: VERSION,
    window: "320x170",
    window_min: "240x130",
    icon: "#2C6CB0 disc 32 32 30; #FFFFFF disc 32 32 24; #1B2733 line 32 32 32 15 4, line 32 32 43 38 4, disc 32 32 4",
    about: "Shows the time and the date.",
}

/// Where the program keeps whether it counts 24 hours or twice 12.
const HOURS_KEY: &str = "apps/clock/hours";
/// How long the program waits for something to happen before it looks at
/// the time again.
const TICK_MS: u64 = 200;

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The day of the week of a date, 0 for Sunday.
fn day_of_week(year: u16, month: u8, day: u8) -> usize {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let month = month.clamp(1, 12);
    let year = i32::from(year) - i32::from(month < 3);
    let sum = year + year / 4 - year / 100 + year / 400 + OFFSETS[usize::from(month) - 1] + i32::from(day);
    sum.rem_euclid(7) as usize
}

/// The time as the digits that are shown: "16:05", "4:05" or "16:05:09".
fn digits_of(now: &DateTime, twelve: bool) -> String {
    let hour = match (twelve, now.hour % 12) {
        (false, _) => now.hour,
        (true, 0) => 12,
        (true, hour) => hour,
    };
    let mut digits = if twelve { format!("{hour}:{:02}", now.minute) } else { format!("{hour:02}:{:02}", now.minute) };
    if SECONDS {
        digits.push_str(&format!(":{:02}", now.second));
    }
    digits
}

/// The line below the digits: the day, and before or after noon where the
/// hours are counted to 12.
fn date_of(now: &DateTime, twelve: bool) -> String {
    let month = MONTHS[usize::from(now.month.clamp(1, 12)) - 1];
    let day = DAYS[day_of_week(now.year, now.month, now.day)];
    let half = match (twelve, now.hour < 12) {
        (false, _) => "",
        (true, true) => "  (before noon)",
        (true, false) => "  (after noon)",
    };
    format!("{day}, {} {month} {}{half}", now.day, now.year)
}

/// Which of the seven bars of a digit are lit: top, top left, top right,
/// middle, bottom left, bottom right, bottom.
const BARS: [[bool; 7]; 10] = [
    [true, true, true, false, true, true, true],
    [false, false, true, false, false, true, false],
    [true, false, true, true, true, false, true],
    [true, false, true, true, false, true, true],
    [false, true, true, true, false, true, false],
    [true, true, false, true, false, true, true],
    [true, true, false, true, true, true, true],
    [true, false, true, false, false, true, false],
    [true, true, true, true, true, true, true],
    [true, true, true, true, false, true, true],
];

/// Draws one digit of bars into a box `width` wide and `height` high.
fn paint_digit(painter: &mut Painter<'_, '_>, digit: usize, x: i32, y: i32, width: i32, height: i32) {
    let bar = (width / 5).max(2);
    let half = (height - bar) / 2;
    let bars = [
        Rect::new(x, y, width, bar),
        Rect::new(x, y, bar, half + bar),
        Rect::new(x + width - bar, y, bar, half + bar),
        Rect::new(x, y + half, width, bar),
        Rect::new(x, y + half, bar, height - half),
        Rect::new(x + width - bar, y + half, bar, height - half),
        Rect::new(x, y + height - bar, width, bar),
    ];
    for (rect, lit) in bars.into_iter().zip(BARS[digit % 10]) {
        if lit {
            painter.round(rect, bar / 2, theme::TEXT);
        }
    }
}

struct View {
    window: Rc<Window>,
    /// The hours are counted to 12, not to 24.
    twelve: bool,
    /// What the window shows: the digits and the line below.
    shown: (String, String),
}

impl View {
    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let (digits, date) = &self.shown;
        // The digits fill the width, as far as the height allows. A colon
        // takes half the room of a digit.
        let halves: i32 = digits.chars().map(|character| if character == ':' { 1 } else { 2 }).sum();
        let room_w = bounds.w - 4 * theme::PADDING;
        let room_h = bounds.h - 4 * theme::PADDING - theme::ROW_HEIGHT;
        let gap = 6;
        let count = digits.chars().count() as i32;
        let digit_w = ((room_w - gap * (count - 1)) * 2 / halves.max(1)).min(room_h * 3 / 5).max(8);
        let digit_h = (digit_w * 5 / 3).min(room_h).max(14);
        let total = digit_w * halves / 2 + gap * (count - 1);
        let mut x = (bounds.w - total) / 2;
        let y = (bounds.h - theme::ROW_HEIGHT - digit_h) / 2;
        for character in digits.chars() {
            match character.to_digit(10) {
                Some(digit) => {
                    paint_digit(&mut painter, digit as usize, x, y, digit_w, digit_h);
                    x += digit_w + gap;
                }
                None => {
                    let dot = (digit_w / 5).max(2);
                    let centre = x + digit_w / 4 - dot / 2;
                    painter.round(Rect::new(centre, y + digit_h / 3 - dot / 2, dot, dot), dot / 2, theme::TEXT);
                    painter.round(Rect::new(centre, y + digit_h * 2 / 3 - dot / 2, dot, dot), dot / 2, theme::TEXT);
                    x += digit_w / 2 + gap;
                }
            }
        }
        let width = date.chars().count() as i32 * CELL_W as i32;
        painter.text((bounds.w - width) / 2, bounds.h - theme::ROW_HEIGHT - theme::PADDING / 2, date, theme::TEXT_MUTED);
    }

    fn draw(&self) {
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// Looks at the time. Returns whether the window shows something else
    /// now than before.
    fn look(&mut self) -> bool {
        let shown = match time::now() {
            Some(now) => (digits_of(&now, self.twelve), date_of(&now, self.twelve)),
            None => (String::from("--:--"), String::from("The clock of the computer cannot be read.")),
        };
        if shown == self.shown {
            return false;
        }
        // The seconds would fill the log of a test: it is told the rest.
        let told = |digits: &str| String::from(digits.get(..5).unwrap_or(digits).trim_end_matches(':'));
        if told(&shown.0) != told(&self.shown.0) || shown.1 != self.shown.1 {
            test_line!("clock", "shows {} on {}", told(&shown.0), shown.1);
        }
        self.shown = shown;
        true
    }

    /// Changes between 24 hours and twice 12, and keeps the choice.
    fn change_hours(&mut self) {
        self.twelve = !self.twelve;
        let hours = if self.twelve { 12 } else { 24 };
        match registry::write(HOURS_KEY, &Value::Number(hours)) {
            Ok(_) => test_line!("clock", "counts {hours} hours, and keeps that in {HOURS_KEY}"),
            Err(error) => test_line!("clock", "counts {hours} hours; {HOURS_KEY} could not be stored: {}", error.message()),
        }
    }
}

/// Where the program begins.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("Clock {VERSION} shows the time in a window, and the system has given it none.");
        return 1;
    };
    let mut view = View {
        window,
        twelve: registry::read_number(HOURS_KEY) == Some(12),
        shown: (String::new(), String::new()),
    };
    test_line!(
        "clock",
        "Clock {VERSION} shows hours{}, and counts {} of them",
        if SECONDS { ", minutes and seconds" } else { " and minutes" },
        if view.twelve { 12 } else { 24 }
    );
    view.look();
    view.draw();
    loop {
        let mut redraw = false;
        // Whatever happens to the window, and at the latest after a moment,
        // the time is looked at again.
        let mut event = view.window.next_event_timeout(TICK_MS);
        while let Some(happened) = event {
            match happened {
                WindowEvent::Close | WindowEvent::CloseRequest => return 0,
                WindowEvent::Key(key) if key.pressed => match key.key {
                    Key::Escape => return 0,
                    Key::Character('h') => view.change_hours(),
                    _ => {}
                },
                WindowEvent::MouseDown {
                    button: MouseButton::Left,
                    ..
                } => view.change_hours(),
                _ => {}
            }
            // The window may have another size, or was covered.
            redraw = true;
            event = view.window.poll_event();
        }
        if view.look() || redraw {
            view.draw();
        }
    }
}
