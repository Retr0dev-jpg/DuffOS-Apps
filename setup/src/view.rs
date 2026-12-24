//! How the parts of the window look: the heading, the picture of a disk, lists,
//! and text that is longer than its room. Where they are and what a click on them
//! means is in `pages.rs` and `main.rs`.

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

/// Blank space around what the window shows.
pub const INSET: i32 = 2 * theme::PADDING;
/// Height of a line of text that belongs together with the next one.
pub const LINE: i32 = CELL_H as i32 + 2;
/// Where a page begins below the heading.
pub const TOP: i32 = INSET + icons::HUGE as i32 + 16;
/// Height of the picture of a disk.
pub const BAR: i32 = 26;
/// The narrowest piece in it.
const LEAST_PIECE: u32 = 6;
/// Side of the square that has the colour of a piece, before its name.
const SQUARE: i32 = 10;
/// Height of a line of the names below the picture.
const NAMES_LINE: i32 = 20;
/// Width of the button that shows how much DuffOS gets of a piece of free room.
const KNOB: i32 = 14;

/// The colour of a piece of a disk. They are neither very dark nor very light, so
/// they are seen in both themes.
fn colour(owner: Owner) -> Color {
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

/// The picture of what the program does, the heading, and a line about the page.
pub fn heading(painter: &mut Painter<'_, '_>, bounds: Rect, heading: &str, about: &str) {
    painter.icon(Icon::InstallDisk, icons::HUGE, INSET, INSET, theme::TEXT);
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

/// The picture of a disk: its pieces from left to right, those of nobody empty, new
/// ones with a line below. If `room` is in one of them, the part of it that DuffOS
/// is to get has its colour already.
pub fn disk(painter: &mut Painter<'_, '_>, rect: Rect, stripes: &[Stripe], room: Option<&Room>) {
    let sizes: Vec<u64> = stripes.iter().map(|stripe| stripe.run.sectors).collect();
    let mut x = rect.x;
    painter.panel(rect, 3, theme::SURFACE, theme::BORDER);
    for (stripe, width) in stripes.iter().zip(widths(&sizes, rect.w as u32, LEAST_PIECE)) {
        let piece = Rect::new(x, rect.y, width as i32, rect.h).intersect(&rect);
        x += width as i32;
        if stripe.owner != Owner::Nobody {
            painter.fill(Rect::new(piece.x + 1, piece.y + 1, piece.w - 2, piece.h - 2), colour(stripe.owner));
        }
        if stripe.is_new {
            painter.fill(Rect::new(piece.x + 1, rect.bottom() + 2, piece.w - 2, 3), theme::ACCENT_MARK);
        }
        let holds = |run: Run| stripe.run.first <= run.first && run.end() <= stripe.run.end();
        if let Some(run) = room.map(Room::run).filter(|run| holds(*run)) {
            // It begins where the piece does, but for less than a mebibyte.
            let taken = (piece.w as u128 * run.sectors as u128 / stripe.run.sectors.max(1) as u128) as i32;
            let part = Rect::new(piece.x + 1, piece.y + 1, taken.clamp(4, (piece.w - 2).max(4)), piece.h - 2);
            painter.fill(part, colour(Owner::DuffOs));
            painter.fill(Rect::new(part.x, rect.bottom() + 2, part.w, 3), theme::ACCENT_MARK);
        }
    }
}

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
        let width = SQUARE + 6 + font::text_width(&name);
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
            let square = Rect::new(x, y + (CELL_H as i32 - SQUARE) / 2, SQUARE, SQUARE);
            let colour = colour(stripe.owner);
            painter.panel(square, 2, colour, if stripe.owner == Owner::Nobody { theme::BORDER } else { colour });
            painter.text(x + SQUARE + 6, y, &name, theme::TEXT);
        }
        x += width + 2 * CELL;
    }
    area.y + (row + 1) * NAMES_LINE
}

/// The mark before one of several things of which one is chosen.
pub fn round_mark(painter: &mut Painter<'_, '_>, x: i32, y: i32, chosen: bool, usable: bool) {
    let rect = Rect::new(x, y, 16, 16);
    if chosen {
        painter.panel(rect, 8, theme::ACCENT, theme::ACCENT);
        painter.round(rect.inset(5), 3, theme::ON_ACCENT);
    } else {
        painter.panel(rect, 8, theme::SURFACE, if usable { theme::TEXT_MUTED } else { theme::BORDER });
    }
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

/// A line of the plan, which is longer than the window as a rule.
pub struct PlanLine {
    pub text: String,
    /// It begins a sentence, and has a mark in front.
    pub begins: bool,
    /// It says what is lost.
    pub is_loss: bool,
}

/// Room for the marks before the sentences of a plan.
const MARK: i32 = 16;

/// Breaks the sentences of a plan into lines.
pub fn plan_lines(sentences: &[(String, bool)], width: i32) -> Vec<PlanLine> {
    let mut lines = Vec::new();
    for (sentence, is_loss) in sentences {
        for (row, text) in widgets::wrap(sentence, columns(width - MARK)).into_iter().enumerate() {
            lines.push(PlanLine { text, begins: row == 0, is_loss: *is_loss });
        }
    }
    lines
}

/// Draws those lines of a plan that are in view.
pub fn plan(painter: &mut Painter<'_, '_>, area: Rect, lines: &[PlanLine], top: usize) {
    let mut y = area.y;
    for line in lines.iter().skip(top).take((area.h / LINE).max(1) as usize) {
        if line.begins {
            let color = if line.is_loss { theme::DANGER } else { theme::TEXT_MUTED };
            painter.round(Rect::new(area.x + 3, y + CELL_H as i32 / 2 - 2, 5, 5), 2, color);
        }
        if line.is_loss {
            painter.bold(area.x + MARK, y, &line.text, theme::DANGER);
        } else {
            painter.text(area.x + MARK, y, &line.text, theme::TEXT);
        }
        y += LINE;
    }
}
