//! The test page of a printer: that something arrives, that nothing is cut off at the edges, and
//! that the greys and the colours are what they are to be.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::Weight;
use duffos_sdk::lang::{tf, tr};
use duffos_sdk::print::{CELL_H, CELL_W, Page, Text};

/// Room between the lines around the page and what is on it, in dots.
const INSET: i32 = 60;
/// The thickness of the lines around the page.
const THICK: i32 = 4;
/// Height of a row of fields with colours.
const FIELDS: i32 = 180;
/// How many greys there are, from black to white.
const GREYS: i32 = 16;
/// The colours a printer mixes, and those it mixes them from.
const COLOURS: [u32; 6] = [0xE0_2020, 0x20_A040, 0x20_40D0, 0x00_A8E0, 0xE0_1080, 0xF8_E000];

/// What the page says about the printer, a line each.
pub fn lines(name: &str, address: &str, page: &Page) -> Vec<String> {
    Vec::from([
        tf!("Printer: {name}", name = name),
        tf!("Address: {address}", address = address),
        tf!("Paper: {paper}", paper = page.paper.name()),
        String::new(),
        String::from(tr("If you can read this, the printer works.")),
        String::from(tr("The line around the page has to be whole.")),
    ])
}

/// Draws the page into a canvas that begins at its line `top`.
pub fn draw(page: &Page, lines: &[String], canvas: &mut Canvas<'_>, top: i32) {
    let inside = page.inside();
    let mut fill = |area: Rect, color: Color| canvas.fill_rect(Rect::new(area.x, area.y - top, area.w, area.h), color.to_native());
    let black = Color::hex(0);
    for edge in [
        Rect::new(inside.x, inside.y, inside.w, THICK),
        Rect::new(inside.x, inside.bottom() - THICK, inside.w, THICK),
        Rect::new(inside.x, inside.y, THICK, inside.h),
        Rect::new(inside.right() - THICK, inside.y, THICK, inside.h),
    ] {
        fill(edge, black);
    }
    let (left, width) = (inside.x + INSET, inside.w - 2 * INSET);
    let greys = inside.y + INSET + (lines.len() as i32 + 3) * CELL_H;
    for grey in 0..GREYS {
        let from = width * grey / GREYS;
        let shade = (grey * 255 / (GREYS - 1)) as u32;
        fill(Rect::new(left + from, greys, width * (grey + 1) / GREYS - from, FIELDS), Color::hex(shade * 0x01_0101));
    }
    let count = COLOURS.len() as i32;
    for (at, colour) in COLOURS.into_iter().enumerate() {
        let from = width * at as i32 / count;
        let to = width * (at as i32 + 1) / count;
        fill(Rect::new(left + from, greys + FIELDS + CELL_H, to - from, FIELDS), Color::hex(colour));
    }

    let room = (width / CELL_W).max(1) as usize;
    let mut y = inside.y + INSET - top;
    let title = Text { weight: Weight::Bold, ..Text::BLACK };
    title.draw(canvas, left, y, &format!("DuffOS - {}", tr("Test page")));
    y += 2 * CELL_H;
    for line in lines {
        // An address may be longer than any paper is wide.
        let shown: String = line.chars().take(room).collect();
        Text::BLACK.draw(canvas, left, y, &shown);
        y += CELL_H;
    }
}
