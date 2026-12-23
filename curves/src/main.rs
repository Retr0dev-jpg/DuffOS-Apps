//! Curves: a sample DuffOS program that calculates with floating-point numbers.
//! It shows a sine, a cosine and a wave made of eight sines, which move, and
//! calculates every point of them anew for each picture.
//!
//! ```text
//! curves.app            the curves go by at a quarter of a turn a second
//! curves.app <turns>    at this many turns a second: 2, 0.1, -0.5; 1000 at most
//! ```
//!
//! The space bar stops them and lets them go on; Escape closes the window.
//! Where the pointer is, the legend shows the numbers.
//!
//! What such a program needs is in three places: the word `float` in
//! programs.txt, the feature `float` of the SDK in its Cargo.toml, and
//! `duffos_sdk::float::math` for the functions that `core` does not have. The
//! numbers are in `numbers.rs`.

#![no_std]
#![no_main]

extern crate alloc;

mod numbers;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;

use duffos_sdk::float::math;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::{Blender, Color};
use duffos_sdk::gui::font::{CELL_H, CELL_W, Weight};
use duffos_sdk::gui::keyboard::Key;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::window::{Window, WindowEvent};
use duffos_sdk::{env, println, test_line, time};

use numbers::{Check, Curves, TURNS};

duffos_sdk::program! {
    main: main,
    id: "curves",
    name: "Curves",
    version: env!("CARGO_PKG_VERSION"),
    window: "680x420",
    window_min: "400x260",
    icon: "#2C6CB0 block 2 2 60 60 14; #FFFFFF line 9 32 15 21 5, line 15 21 21 17 5, line 21 17 27 21 5, line 27 21 37 43 5, line 37 43 43 47 5, line 43 47 49 43 5, line 49 43 55 32 5",
    about: "Three curves that move, calculated with floating-point numbers.",
}

/// The time from one picture to the next: thirty of them in a second.
const PICTURE_MS: u64 = 33;
/// Turns a second, unless the program is told otherwise.
const USUAL_SPEED: f64 = 0.25;
/// The most that it can be told. Nobody sees a difference far below that; and with a
/// number that is far too large, what is calculated from it is no number any more.
const MOST_SPEED: f64 = 1000.0;
/// Pictures between two lines for the tests.
const REPORT: u32 = 100;

const CELL: i32 = CELL_W as i32;
/// The height of the legend above the picture.
const LEGEND: i32 = 34;
/// The room for the numbers on the left of the picture and below it.
const LEFT: i32 = 4 * CELL;
const BELOW: i32 = CELL_H as i32 + 8;
/// How far the picture reaches above 1 and below -1. The wave overshoots.
const HEIGHT: f64 = 1.35;
/// Half the width of a curve.
const HALF: f64 = 1.0;

/// The colours of the curves, in the light theme and in the dark one: three that
/// can be told apart whatever colours somebody sees.
fn colours() -> [Color; 3] {
    if theme::is_dark() {
        [Color::hex(0x5A9BE0), Color::hex(0xD9762B), Color::hex(0x3DB58C)]
    } else {
        [Color::hex(0x2C6CB0), Color::hex(0xD9730D), Color::hex(0x2E8B6A)]
    }
}

/// How far a point is from the straight line between two others.
fn distance((x, y): (f64, f64), (ax, ay): (f64, f64), (bx, by): (f64, f64)) -> f64 {
    let (along_x, along_y) = (bx - ax, by - ay);
    let part = ((x - ax) * along_x + (y - ay) * along_y) / (along_x * along_x + along_y * along_y);
    let part = part.clamp(0.0, 1.0);
    let (left_x, left_y) = (x - ax - part * along_x, y - ay - part * along_y);
    math::sqrt(left_x * left_x + left_y * left_y)
}

/// Draws a curve that has a height for each column of `plot`. Each pixel takes
/// as much of the colour as its distance from the curve says, so that the edges
/// are smooth.
fn draw_curve(canvas: &mut Canvas<'_>, plot: Rect, curve: &[f64], colour: Color) {
    let mut canvas = canvas.region(plot);
    let blender = Blender::current();
    let colour = colour.to_native();
    let middle = f64::from(plot.h) / 2.0;
    let row_of = |height: f64| middle - height / HEIGHT * middle;
    for (column, &height) in curve.iter().enumerate() {
        let x = column as f64;
        let here = (x, row_of(height));
        let before = (x - 1.0, column.checked_sub(1).map_or(here.1, |place| row_of(curve[place])));
        let behind = (x + 1.0, curve.get(column + 1).map_or(here.1, |&height| row_of(height)));
        let top = here.1.min(before.1).min(behind.1) - HALF - 1.0;
        let bottom = here.1.max(before.1).max(behind.1) + HALF + 1.0;
        for row in top as i32..=bottom as i32 {
            let pixel = (x, f64::from(row));
            let far = distance(pixel, before, here).min(distance(pixel, here, behind));
            let covered = (HALF + 0.5 - far).clamp(0.0, 1.0);
            canvas.blend_pixel(column as i32, row, colour, (covered * 255.0) as u8, &blender);
        }
    }
}

struct View {
    window: Rc<Window>,
    size: (i32, i32),
    curves: Curves,
    check: Check,
    /// Whether the check has ever failed.
    failed: bool,
    /// Turns a second.
    speed: f64,
    /// How far the curves have gone, in turns.
    turned: f64,
    moving: bool,
    pictures: u32,
    /// Where the pointer is.
    pointer: Option<(i32, i32)>,
}

impl View {
    fn new(window: Rc<Window>, speed: f64) -> Self {
        let check = Check::new(speed);
        let curves = Curves::new();
        test_line!(
            "curves",
            "window {}: calculates with {}, {speed} turns a second; the check gives {:.9}",
            window.id(),
            curves.instructions(),
            check.first
        );
        Self {
            window,
            size: (0, 0),
            curves,
            check,
            failed: false,
            speed,
            turned: 0.0,
            moving: true,
            pictures: 0,
            pointer: None,
        }
    }

    /// Where the curves are drawn.
    fn plot(&self) -> Rect {
        let (width, height) = self.size;
        let (right, bottom) = (width - 2 * theme::PADDING, height - theme::STATUS_HEIGHT - BELOW);
        let left = theme::PADDING + LEFT;
        Rect::new(left, LEGEND, (right - left).max(1), (bottom - LEGEND).max(1))
    }

    /// Calculates and draws the next picture, `ms` after the one before it.
    fn next_picture(&mut self, ms: u64) {
        if self.moving {
            // The curves look the same after every second turn, and a small
            // number is an exact one.
            self.turned = math::fmod(self.turned + self.speed * ms as f64 / 1000.0, 2.0);
        }
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.curves.set_places(self.plot().w as usize);
        self.curves.calculate(self.turned);
        if !self.check.again() && !self.failed {
            self.failed = true;
            test_line!("curves", "window {}: THE CHECK GIVES ANOTHER NUMBER after {} times", self.window.id(), self.check.times);
        }
        self.pictures += 1;
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if self.pictures.is_multiple_of(REPORT) {
            self.report("");
        }
    }

    /// Says in the log of a test how many pictures there were and what became of
    /// the check.
    fn report(&self, ends: &str) {
        let (window, pictures, times) = (self.window.id(), self.pictures, self.check.times);
        test_line!("curves", "window {window}: {ends}{pictures} pictures, the check was right {times} times");
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let plot = self.plot();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        self.paint_grid(&mut painter, plot);

        let column = self.pointer.filter(|&(x, y)| plot.contains(x, y)).map(|(x, _)| x - plot.x);
        if let Some(column) = column {
            painter.fill(Rect::new(plot.x + column, plot.y, 1, plot.h), theme::TEXT_MUTED);
        }
        let mut x = plot.x;
        for ((name, curve), colour) in
            [("sin", &self.curves.sine), ("cos", &self.curves.cosine), ("wave", &self.curves.wave)].into_iter().zip(colours())
        {
            draw_curve(painter.canvas(), plot, curve, colour);
            // The legend: the colour, the name, and the number at the pointer.
            painter.round(Rect::new(x, LEGEND / 2 - 1, 18, 3), 1, colour);
            let words = match column.and_then(|column| curve.get(column as usize)) {
                Some(height) => format!("{name} {height:+.3}"),
                None => String::from(name),
            };
            painter.text(x + 24, (LEGEND - CELL_H as i32) / 2, &words, theme::TEXT);
            x += 24 + 14 * CELL;
        }
        self.paint_status(&mut painter, bounds);
    }

    /// The lines behind the curves, with their numbers.
    fn paint_grid(&self, painter: &mut Painter<'_, '_>, plot: Rect) {
        for height in [1.0, 0.0, -1.0] {
            let y = plot.y + (f64::from(plot.h) / 2.0 * (1.0 - height / HEIGHT)) as i32;
            let colour = if height == 0.0 { theme::BORDER } else { theme::DIVIDER };
            painter.fill(Rect::new(plot.x, y, plot.w, 1), colour);
            let words = format!("{height}");
            painter.text(plot.x - 8 - words.len() as i32 * CELL, y - CELL_H as i32 / 2, &words, theme::TEXT_MUTED);
        }
        let quarters = (TURNS * 4.0) as i32;
        for quarter in 0..=quarters {
            let x = plot.x + (plot.w - 1) * quarter / quarters;
            painter.fill(Rect::new(x, plot.y, 1, plot.h), theme::DIVIDER);
            if quarter % 2 == 0 {
                let words = format!("{}", quarter * 90);
                painter.text(x - words.len() as i32 * CELL / 2, plot.bottom() + 4, &words, theme::TEXT_MUTED);
            }
        }
    }

    /// The bar at the bottom: what the numbers are calculated with, and what the
    /// check says.
    fn paint_status(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let status = Rect::new(0, bounds.h - theme::STATUS_HEIGHT, bounds.w, theme::STATUS_HEIGHT);
        painter.fill(status, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, status.y, bounds.w, 1), theme::DIVIDER);
        let (words, colour) = if self.failed {
            (String::from("The check has given another number: something changed the registers of this program"), theme::DANGER)
        } else {
            let how = self.curves.instructions();
            let (first, times) = (self.check.first, self.check.times);
            (format!("Calculated with {how}. The check gave {first:.6}, {times} times."), theme::TEXT_MUTED)
        };
        let width = bounds.w - 2 * theme::PADDING;
        painter.text_fitted(theme::PADDING, text_y(status) + 1, &words, width, colour, Weight::Regular);
    }

    /// Returns whether the window is to stay.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return false,
            WindowEvent::Key(key) if key.pressed && key.key == Key::Escape => return false,
            WindowEvent::Key(key) if key.pressed && key.character == Some(' ') => {
                self.moving = !self.moving;
                test_line!("curves", "window {}: {}", self.window.id(), if self.moving { "goes on" } else { "stands still" });
            }
            WindowEvent::MouseMove { x, y } => self.pointer = Some((x, y)),
            WindowEvent::MouseLeave => self.pointer = None,
            _ => {}
        }
        true
    }
}

/// Where the program begins.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("Curves shows itself in a window, and the system has given it none.");
        return 1;
    };
    let speed = env::arguments().next().and_then(|word| word.parse().ok()).filter(|speed: &f64| speed.abs() <= MOST_SPEED);
    let mut view = View::new(window, speed.unwrap_or(USUAL_SPEED));
    let mut last = time::uptime_ms();
    view.next_picture(0);
    loop {
        // Everything that happens until the next picture is due. On a computer
        // that is too busy for thirty of them there are fewer, and the curves are
        // as far as they would be.
        loop {
            let left = (last + PICTURE_MS).saturating_sub(time::uptime_ms());
            match view.window.next_event_timeout(left) {
                Some(event) => {
                    if !view.handle(event) {
                        view.report("ends after ");
                        return 0;
                    }
                }
                None => break,
            }
        }
        let now = time::uptime_ms();
        view.next_picture(now - last);
        last = now;
    }
}
