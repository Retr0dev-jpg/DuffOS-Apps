//! What the window of Pictures looks like.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_picture::Size;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::{tf, tr};

use super::{BAR, BUTTON, BUTTONS, EDGE, GAP, OPEN, Target, Viewer, What};

/// Width of a character.
const CELL: i32 = CELL_W as i32;
/// Height of a line of text.
const LINE: i32 = 20;
/// The most characters of a line of text in the middle of the window.
const COLUMNS: i32 = 60;
/// So much of a name is worth more than what else is said about a picture.
const NAME: i32 = 14 * CELL;
/// Blank space between two things that are said about a picture.
const APART: i32 = 2 * CELL;
/// What is around a picture on the whole screen, and what is written there: the same
/// whatever the look of the windows is, or the picture would not be the brightest there.
const NIGHT: Color = Color::hex(0x00_0000);
const ON_NIGHT: Color = Color::hex(0xE4_EAEE);

impl Viewer {
    /// The bar at the bottom of a window of that size.
    fn bar(&self) -> Rect {
        let height = self.bar_height();
        Rect::new(0, self.size.1 - height, self.size.0, height)
    }

    /// Where the buttons in the bar are, and what they do.
    fn buttons(&self) -> Vec<(u16, Icon, &'static str, Rect)> {
        let bar = self.bar();
        let count: usize = BUTTONS.iter().map(|group| group.len()).sum();
        let width = count as i32 * (BUTTON + GAP) + (BUTTONS.len() as i32 - 1) * EDGE;
        let (mut x, y) = (bar.right() - EDGE - width, bar.y + (BAR - theme::CONTROL_HEIGHT) / 2);
        let mut buttons = Vec::with_capacity(count);
        for group in BUTTONS {
            for &(command, icon, hint) in group {
                buttons.push((command, icon, hint, Rect::new(x, y, BUTTON, theme::CONTROL_HEIGHT)));
                x += BUTTON + GAP;
            }
            x += EDGE;
        }
        buttons
    }

    /// Where the button is that opens the first picture.
    fn open_button(&self) -> Rect {
        let width = font::text_width(tr("Open...")) + 4 * CELL;
        let (across, down) = self.room();
        Rect::new((across as i32 - width) / 2, down as i32 / 2 + 4, width, theme::CONTROL_HEIGHT)
    }

    pub(super) fn target_at(&self, x: i32, y: i32) -> Target {
        if self.bar().contains(x, y) {
            let button = self.buttons().into_iter().find(|(.., rect)| rect.contains(x, y));
            return button.map_or(Target::Nothing, |(command, ..)| Target::Button(command));
        }
        if matches!(self.what, What::Nothing) && self.open_button().contains(x, y) {
            return Target::Button(OPEN);
        }
        Target::Picture
    }

    fn touch(&self, command: u16) -> Touch {
        let target = Target::Button(command);
        Touch::new(self.hover == target, self.pressed == Some(target)).disabled(!self.can(command))
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_>) {
        let mut painter = Painter::new(canvas);
        let (width, height) = self.room();
        let room = Rect::new(0, 0, width as i32, height as i32);
        let (ground, ink) = if self.is_full { (NIGHT, ON_NIGHT) } else { (theme::CHROME, theme::TEXT) };
        painter.fill(room, ground);
        match &self.what {
            What::Nothing => {
                let text = tr("Open a picture");
                painter.bold((room.w - font::text_width(text)) / 2, room.h / 2 - 28, text, ink);
                widgets::button(&mut painter, self.open_button(), tr("Open..."), Look::Primary, self.touch(OPEN));
            }
            What::Reading { said: true, .. } => {
                paint_words(&mut painter, room, ink, None, &tf!("Opening {name}...", name = self.name()));
            }
            What::Wrong(words) => paint_words(&mut painter, room, ink, Some(Icon::Warning), words),
            // While another one is read, or drawn, what is there stays.
            What::Reading { said: false, .. } | What::Still(_) | What::Moving(_) | What::Between => {
                if !self.drawn.is_empty() {
                    painter.image(self.drawn_at.x, self.drawn_at.y, &self.drawn, self.drawn_at.w as usize);
                }
            }
        }
        if self.takes == Some(true) {
            painter.stroke(room.inset(2), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        if !self.is_full {
            self.paint_bar(&mut painter);
        } else if let Some(words) = &self.message {
            // There is no bar in which it could be said, so there is a strip of one for a moment.
            let strip = Rect::new(0, room.h - BAR, room.w, BAR);
            painter.fill(strip, NIGHT);
            let most = strip.w - 2 * EDGE;
            let x = strip.x + EDGE + (most - font::text_width(words)).max(0) / 2;
            painter.text_fitted(x, text_y(strip), words, most, ON_NIGHT, Weight::Regular);
        }
    }

    fn paint_bar(&self, painter: &mut Painter<'_, '_>) {
        let bar = self.bar();
        painter.fill(bar, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, bar.y, bar.w, 1), theme::DIVIDER);
        let buttons = self.buttons();
        for &(command, icon, _, rect) in &buttons {
            widgets::icon_button(painter, rect, icon, self.touch(command));
        }
        let hint = buttons.iter().find(|(command, ..)| self.hover == Target::Button(*command)).map(|(_, _, hint, _)| tr(hint));
        let room = Rect::new(EDGE, bar.y, buttons[0].3.x - 2 * EDGE, BAR);
        match (hint, &self.message) {
            (Some(words), _) => _ = painter.text_fitted(room.x, text_y(room), words, room.w, theme::TEXT_MUTED, Weight::Regular),
            (None, Some(words)) => _ = painter.text_fitted(room.x, text_y(room), words, room.w, theme::TEXT_MUTED, Weight::Regular),
            (None, None) => self.paint_facts(painter, room),
        }
    }

    /// The name of the file, and as much of what is known about the picture as there is
    /// room for: its size goes first, then in how many percent it is shown.
    fn paint_facts(&self, painter: &mut Painter<'_, '_>, room: Rect) {
        let mut facts: Vec<String> = Vec::new();
        if let Some((_, whole @ Size { width, height })) = self.facts {
            facts.push(tf!("{width} x {height}", width = width, height = height));
            if self.divided > 1 {
                let there = whole.divided(self.divided);
                facts.push(tf!("read at {width} x {height}", width = there.width, height = there.height));
            }
            facts.push(tf!("{percent} %", percent = self.percent()));
        }
        if let Some(place) = self.row.find(self.name()) {
            facts.push(tf!("{place} of {count}", place = place + 1, count = self.row.count()));
        }
        let name = self.name();
        let taken = |facts: &[String]| facts.iter().map(|fact| font::text_width(fact) + APART).sum::<i32>();
        let least = font::text_width(name).min(NAME);
        let from = (0..facts.len()).find(|&from| taken(&facts[from..]) + least <= room.w).unwrap_or(facts.len());
        let facts = &facts[from..];
        let width = font::text_width(name).min(room.w - taken(facts));
        painter.text_fitted(room.x, text_y(room), name, width, theme::TEXT, Weight::Regular);
        let mut x = room.x + width;
        for fact in facts {
            x = painter.text(x + APART, text_y(room), fact, theme::TEXT_MUTED);
        }
    }
}

/// Words in the middle of the room, with a sign above them.
fn paint_words(painter: &mut Painter<'_, '_>, room: Rect, ink: Color, sign: Option<Icon>, words: &str) {
    let columns = ((room.w - 2 * EDGE) / CELL).clamp(1, COLUMNS);
    let lines = widgets::wrap(words, columns as usize);
    let mut y = room.y + (room.h - lines.len() as i32 * LINE) / 2;
    if let Some(sign) = sign {
        let side = icons::HUGE as i32;
        painter.icon(sign, icons::HUGE, room.x + (room.w - side) / 2, y - side - 12, ink);
    }
    for line in &lines {
        painter.text(room.x + (room.w - font::text_width(line)) / 2, y, line, ink);
        y += LINE;
    }
}
