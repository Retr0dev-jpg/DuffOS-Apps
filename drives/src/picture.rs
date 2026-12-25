//! How a disk looks, and what is drawn beside it: the bar with its pieces, their names,
//! how much of a piece is taken, how far something is, and text that is longer than its room.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets;
use duffos_sdk::lang::{locale, shown, tf, tr};
use duffos_setup::{Owner, Room, Run, Stripe, widths};

/// Blank space around what a page shows.
pub const INSET: i32 = 2 * theme::PADDING;
/// Where a page begins below its heading.
pub const TOP: i32 = INSET + icons::HUGE as i32 + 16;
/// Height of a line of text that belongs together with the next one.
pub const LINE: i32 = CELL_H as i32 + 2;
/// Side of the square that has the colour of a piece, before its name.
const SQUARE: i32 = 10;
/// Height of a line of the names below the picture.
const NAMES_LINE: i32 = 20;
/// Width of the button that shows how much of a piece of free room is taken.
const KNOB: i32 = 14;

/// The colour of a piece of a disk. They are neither very dark nor very light, so
/// they are seen in both themes.
pub fn colour(owner: Owner) -> Color {
    match owner {
        Owner::Nobody => theme::SURFACE,
        Owner::Efi => Color::hex(0xD98B1F),
        Owner::DuffOs => Color::hex(0x2E8B6A),
        Owner::Windows => Color::hex(0x3A7BC8),
        Owner::Linux => Color::hex(0xB5533C),
        Owner::Other => Color::hex(0x7C8C98),
    }
}

/// The width of a character.
const CELL: i32 = CELL_W as i32;

/// How many characters fit into so many pixels.
pub fn columns(width: i32) -> usize {
    (width / CELL).max(1) as usize
}

/// The top of a page: a picture, the heading, and a line about it.
pub fn heading(painter: &mut Painter<'_, '_>, bounds: Rect, icon: Icon, heading: &str, about: &str) {
    painter.icon(icon, icons::HUGE, INSET, INSET, theme::TEXT);
    let x = INSET + icons::HUGE as i32 + theme::PADDING + 4;
    let room = bounds.w - x - INSET;
    painter.text_fitted(x, INSET, heading, room, theme::TEXT, Weight::Bold);
    painter.text_fitted(x, INSET + CELL_H as i32 + 4, about, room, theme::TEXT_MUTED, Weight::Regular);
}

/// Lines of text, as many as there is room for above `bottom`; if there are more,
/// the last ends in dots. Returns where the next thing goes.
pub fn paragraph(painter: &mut Painter<'_, '_>, area: Rect, text: &str, color: Color) -> i32 {
    let columns = columns(area.w);
    let mut lines = widgets::wrap(text, columns);
    let room = (area.h / LINE).max(1) as usize;
    if lines.len() > room {
        lines.truncate(room);
        if let Some(last) = lines.last_mut() {
            let kept: String = last.chars().take(columns.saturating_sub(3)).collect();
            *last = format!("{}...", kept.trim_end());
        }
    }
    let mut y = area.y;
    for line in &lines {
        painter.text(area.x, y, line, color);
        y += LINE;
    }
    y
}

/// How high a paragraph is.
pub fn paragraph_height(text: &str, width: i32) -> i32 {
    widgets::wrap(text, columns(width)).len() as i32 * LINE
}

/// The picture of a disk: its pieces from left to right, those of nobody empty, new ones
/// with a line below.
pub struct Bar<'a> {
    pub stripes: &'a [Stripe],
    /// How narrow a piece can be.
    pub least: u32,
    /// The part of a free piece that is to be taken has its colour already.
    pub room: Option<(&'a Room, Owner)>,
    /// The piece that has a frame, by its place.
    pub chosen: Option<usize>,
}

impl Bar<'_> {
    /// Where each piece is.
    pub fn places(&self, rect: Rect) -> Vec<Rect> {
        let sizes: Vec<u64> = self.stripes.iter().map(|stripe| stripe.run.sectors).collect();
        // There can be more pieces than have room.
        let least = self.least.min(rect.w.max(0) as u32 / sizes.len().max(1) as u32);
        let mut x = rect.x;
        let place = |width: u32| {
            let piece = Rect::new(x, rect.y, width as i32, rect.h).intersect(&rect);
            x += width as i32;
            piece
        };
        widths(&sizes, rect.w.max(0) as u32, least).into_iter().map(place).collect()
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>, rect: Rect) {
        painter.panel(rect, 3, theme::SURFACE, theme::BORDER);
        let places = self.places(rect);
        for (stripe, &piece) in self.stripes.iter().zip(&places) {
            if stripe.owner != Owner::Nobody {
                painter.fill(Rect::new(piece.x + 1, piece.y + 1, piece.w - 2, piece.h - 2), colour(stripe.owner));
            }
            if stripe.is_new {
                painter.fill(Rect::new(piece.x + 1, rect.bottom() + 2, piece.w - 2, 3), theme::ACCENT_MARK);
            }
            let holds = |run: Run| stripe.run.first <= run.first && run.end() <= stripe.run.end();
            let taken = self.room.map(|(room, owner)| (room.run(), owner));
            if let Some((run, owner)) = taken.filter(|(run, _)| holds(*run)) {
                // It begins where the piece does, but for less than a mebibyte.
                let taken = (piece.w as u128 * run.sectors as u128 / stripe.run.sectors.max(1) as u128) as i32;
                let part = Rect::new(piece.x + 1, piece.y + 1, taken.clamp(4, (piece.w - 2).max(4)), piece.h - 2);
                painter.fill(part, colour(owner));
                painter.fill(Rect::new(part.x, rect.bottom() + 2, part.w, 3), theme::ACCENT_MARK);
            }
        }
        if let Some(piece) = self.chosen.and_then(|chosen| places.get(chosen)) {
            // Seen on every colour: the frame has a line of the background inside.
            painter.stroke(piece.inset(-2), 4, theme::TEXT);
            painter.stroke(piece.inset(-1), 3, theme::SURFACE);
        }
    }
}

/// The square that says which piece of the picture words belong to, with its left side at
/// `x`, in the middle of a line that begins at `y`. Returns where the words begin.
pub fn mark(painter: &mut Painter<'_, '_>, x: i32, y: i32, owner: Owner) -> i32 {
    let square = Rect::new(x, y + (CELL_H as i32 - SQUARE) / 2, SQUARE, SQUARE);
    let inside = colour(owner);
    painter.panel(square, 2, inside, if owner == Owner::Nobody { theme::BORDER } else { inside });
    x + BESIDE_MARK
}

/// How far behind the left side of a square its words begin.
pub const BESIDE_MARK: i32 = SQUARE + 6;

/// What a piece is called below the picture, with its size.
fn name(stripe: &Stripe) -> String {
    let (name, size) = (shown(&stripe.name), locale().size(stripe.run.bytes()));
    if stripe.is_new { tf!("{name} {size} (new)", name = name, size = size) } else { format!("{name} {size}") }
}

/// The names of the pieces below the picture, with the colour each has there, in
/// `rows` lines at most. Returns where the next thing goes. With `None` for the
/// painter nothing is drawn.
pub fn names(mut painter: Option<&mut Painter<'_, '_>>, area: Rect, stripes: &[Stripe], rows: i32) -> i32 {
    let (mut x, mut row) = (area.x, 0);
    for (place, stripe) in stripes.iter().enumerate() {
        let name = name(stripe);
        let width = BESIDE_MARK + font::text_width(&name);
        let rest = stripes.len() - place;
        let more = if rest == 1 { tr("and 1 more").into() } else { tf!("and {count} more", count = rest) };
        // The last line keeps room for saying how many are not named.
        let keeps = if row + 1 == rows && rest > 1 { font::text_width(&more) + 2 * CELL } else { 0 };
        if x > area.x && x + width + keeps > area.right() {
            if row + 1 == rows {
                if let Some(painter) = &mut painter {
                    painter.text(x, area.y + row * NAMES_LINE, &more, theme::TEXT_MUTED);
                }
                break;
            }
            (x, row) = (area.x, row + 1);
        }
        let y = area.y + row * NAMES_LINE;
        if let Some(painter) = &mut painter {
            let words = mark(painter, x, y, stripe.owner);
            painter.text(words, y, &name, theme::TEXT);
        }
        x += width + 2 * CELL;
    }
    area.y + (row + 1) * NAMES_LINE
}

/// How much of a piece of free room is taken: a line with a button on it. `track`
/// is where the middle of the button can be.
pub fn slider(painter: &mut Painter<'_, '_>, track: Rect, room: &Room, focused: bool) {
    let line = Rect::new(track.x, track.y + track.h / 2 - 2, track.w, 4);
    painter.round(line, 2, theme::DIVIDER);
    let at = room.place(track.w.max(1) as u32) as i32;
    painter.round(Rect::new(line.x, line.y, at.max(4), line.h), 2, theme::ACCENT_MARK);
    let knob = Rect::new(track.x + at - KNOB / 2, track.y + (track.h - KNOB) / 2, KNOB, KNOB);
    painter.panel(knob, KNOB / 2, theme::ACCENT, theme::SURFACE);
    if focused {
        painter.stroke(knob.inset(-3), KNOB / 2 + 3, theme::ACCENT_MARK);
    }
}

/// How far something is: a bar that fills from the left.
pub fn progress(painter: &mut Painter<'_, '_>, rect: Rect, done: u32, all: u32) {
    painter.round(rect, rect.h / 2, theme::DIVIDER);
    let filled = (rect.w as i64 * done.min(all) as i64 / all.max(1) as i64) as i32;
    let filled = filled.clamp(rect.h, rect.w.max(rect.h));
    painter.round(Rect::new(rect.x, rect.y, filled, rect.h), rect.h / 2, theme::ACCENT_MARK);
}
