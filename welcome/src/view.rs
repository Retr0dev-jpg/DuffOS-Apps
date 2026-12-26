//! How the parts of the window look that every page has: the heading, the dots, the line
//! about what went wrong, and where all of it is.

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets;

/// Blank space around what the window shows.
pub const INSET: i32 = 2 * theme::PADDING;
/// Height of a line of text that belongs together with the next one.
pub const LINE: i32 = CELL_H as i32 + 2;
/// Room between two buttons.
pub const BUTTON_GAP: i32 = 8;
/// Where a page begins below the heading.
const TOP: i32 = INSET + icons::HUGE as i32 + 16;
/// How many lines there are for what went wrong, above the buttons.
const TROUBLE_LINES: i32 = 2;
/// Side of a dot, the width of the one for the page that shows, and the room between two.
const DOT: i32 = 8;
const DOT_NOW: i32 = 20;
const DOT_GAP: i32 = 8;

/// The top of the row of buttons.
pub fn buttons_top(bounds: Rect) -> i32 {
    bounds.h - INSET - theme::CONTROL_HEIGHT
}

/// The top of the lines about what went wrong.
fn trouble_top(bounds: Rect) -> i32 {
    buttons_top(bounds) - 8 - TROUBLE_LINES * LINE
}

/// What a page has for itself.
pub fn content(bounds: Rect) -> Rect {
    Rect::new(INSET, TOP, (bounds.w - 2 * INSET).max(0), (trouble_top(bounds) - 6 - TOP).max(0))
}

/// The sign of DuffOS, the question of the page, and a line about it.
pub fn heading(painter: &mut Painter<'_, '_>, bounds: Rect, heading: &str, about: &str) {
    painter.icon(Icon::Logo, icons::HUGE, INSET, INSET, theme::TEXT);
    let x = INSET + icons::HUGE as i32 + theme::PADDING + 4;
    let room = bounds.w - x - INSET;
    painter.text_fitted(x, INSET, heading, room, theme::TEXT, Weight::Bold);
    painter.text_fitted(x, INSET + CELL_H as i32 + 4, about, room, theme::TEXT_MUTED, Weight::Regular);
}

/// Text in as many lines as it takes. Returns where the next thing goes.
pub fn paragraph(painter: &mut Painter<'_, '_>, area: Rect, text: &str, color: Color) -> i32 {
    let mut y = area.y;
    for line in widgets::wrap(text, (area.w / CELL_W as i32).max(1) as usize) {
        painter.text(area.x, y, &line, color);
        y += LINE;
    }
    y
}

/// Says above the buttons what went wrong.
pub fn trouble(painter: &mut Painter<'_, '_>, bounds: Rect, text: &str) {
    let (x, y) = (INSET + icons::SMALL as i32 + 8, trouble_top(bounds));
    painter.icon(Icon::Warning, icons::SMALL, INSET, y, theme::DANGER);
    paragraph(painter, Rect::new(x, y, bounds.w - INSET - x, TROUBLE_LINES * LINE), text, theme::DANGER);
}

/// The dots at the lower left: one for each page, a long one for that which shows.
pub fn dots(painter: &mut Painter<'_, '_>, bounds: Rect, now: usize, count: usize) {
    let y = buttons_top(bounds) + (theme::CONTROL_HEIGHT - DOT) / 2;
    let mut x = INSET;
    for page in 0..count {
        let (width, color) = if page == now { (DOT_NOW, theme::ACCENT_MARK) } else { (DOT, theme::BORDER) };
        painter.round(Rect::new(x, y, width, DOT), DOT / 2, color);
        x += width + DOT_GAP;
    }
}
