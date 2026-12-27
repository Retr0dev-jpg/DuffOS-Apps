//! How a theme looks: a small desktop with a window on it, to click on.

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::lang::tr;
use duffos_sdk::registry::system::{Settings, Theme};

/// Size of the small desktop, and the room between two of them.
pub const SAMPLE: (i32, i32) = (132, 78);
pub const SAMPLE_GAP: i32 = 22;

/// What a theme is called, in the language in use.
pub fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => tr("Light"),
        Theme::Dark => tr("Dark"),
    }
}

/// Where the small desktop of a theme is, if the first one begins at a point.
pub fn sample_rect(x: i32, y: i32, theme: Theme) -> Rect {
    let index = Theme::ALL.iter().position(|other| *other == theme).unwrap_or(0) as i32;
    Rect::new(x + index * (SAMPLE.0 + SAMPLE_GAP), y, SAMPLE.0, SAMPLE.1)
}

/// Paints a desktop with a window on it, in a theme that need not be in use.
pub fn paint_sample(painter: &mut Painter<'_, '_>, area: Rect, theme: Theme, settings: &Settings) {
    let of = |color| theme::shown_in(color, theme, settings.accent);
    painter.panel(area, theme::RADIUS_CONTROL, of(theme::backdrop(settings.backdrop)), theme::BORDER);

    let window = Rect::new(area.x + 14, area.y + 10, area.w - 28, area.h - 18);
    painter.panel(window, 4, of(theme::SURFACE), of(theme::BORDER));
    painter.fill(Rect::new(window.x + 1, window.y + 4, window.w - 2, 8), of(theme::CHROME));
    painter.round(Rect::new(window.x + 6, window.y + 6, 26, 4), 2, of(theme::TEXT));

    // Three lines of a list, the middle one selected, and a button.
    let row = |index: i32| Rect::new(window.x + 6, window.y + 17 + index * 9, window.w - 12, 8);
    painter.round(row(1), 2, of(theme::SELECTION));
    for (index, width, color) in [(0, 46, theme::TEXT), (1, 58, theme::TEXT), (2, 38, theme::TEXT_MUTED)] {
        let line = row(index);
        painter.round(Rect::new(line.x + 4, line.y + 3, width, 3), 1, of(color));
    }
    painter.round(Rect::new(window.right() - 32, window.bottom() - 13, 26, 8), 2, of(theme::ACCENT));
}

/// Paints the line around what is chosen, or around what the pointer is over.
pub fn paint_ring(painter: &mut Painter<'_, '_>, area: Rect, radius: i32, chosen: bool, over: bool) {
    if chosen {
        painter.stroke(area.inset(-2), radius + 2, theme::ACCENT_MARK);
        painter.stroke(area.inset(-3), radius + 3, theme::ACCENT_MARK);
    } else if over {
        painter.stroke(area.inset(-2), radius + 2, theme::BORDER);
    }
}
