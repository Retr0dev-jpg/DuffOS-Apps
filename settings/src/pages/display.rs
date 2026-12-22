//! The page "Display" of Settings: the size of the screen.
//!
//! Only the firmware can change that size, so the one that is chosen is
//! used from the next start; the page says so and offers to restart.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Scrollbar};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::system::{self, Size};

use crate::page::{self, Press, activates};

/// Height of a row in the list of screen sizes.
const SIZE_ROW: i32 = theme::ROW_HEIGHT;
/// Width of the list of screen sizes.
const SIZES_WIDTH: i32 = 300;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The list of sizes.
    Sizes,
    /// A row of it, under the pointer; row 0 is "Automatic".
    Size(usize),
    Scroll,
    Restart,
}

type Place<'a> = page::Place<'a, Part>;

pub struct Display {
    /// The sizes the firmware offers, which do not change while the system
    /// runs, and neither does the size the screen has.
    sizes: Vec<Size>,
    current: Option<Size>,
    /// The row of the list of sizes the keyboard is on.
    cursor: usize,
    /// The first row of the list of sizes that shows.
    top: usize,
    scroll: Scrollbar,
}

impl Display {
    // --- What the screen can be ---------------------------------------------

    /// Number of rows in the list of sizes: "Automatic" and the sizes.
    fn size_rows(&self) -> usize {
        self.sizes.len() + 1
    }

    /// The size a row of the list stands for; `None` for "Automatic".
    fn size_of_row(&self, row: usize) -> Option<Size> {
        row.checked_sub(1).and_then(|index| self.sizes.get(index).copied())
    }

    /// The row of the size that is set. A size that the firmware does not
    /// offer has no row.
    fn chosen_row(&self, settings: &Settings) -> usize {
        match settings.screen {
            None => 0,
            Some(size) => self.sizes.iter().position(|other| *other == size).map_or(usize::MAX, |index| index + 1),
        }
    }

    /// The size the screen will have after the next start, with the
    /// settings as they are. The kernel says which: it is the rule the boot
    /// follows.
    fn next_size(settings: &Settings) -> Option<Size> {
        system::screen_after_restart(settings.screen)
    }

    /// Whether a restart would change the size of the screen.
    fn restart_pending(&self, settings: &Settings) -> bool {
        let next = Self::next_size(settings);
        next.is_some() && next != self.current
    }

    // --- Layout -------------------------------------------------------------

    /// The list of sizes, with its line around it.
    fn sizes_rect(area: Rect) -> Rect {
        // Below it: two lines of explanation and the button to restart.
        let below = 2 * 20 + 12 + theme::CONTROL_HEIGHT + 12;
        Rect::new(area.x, area.y, area.w.min(SIZES_WIDTH), (area.h - below).max(SIZE_ROW + 2))
    }

    /// Rows of the list of sizes that fit.
    fn visible_rows(area: Rect) -> usize {
        ((Self::sizes_rect(area).h - 2) / SIZE_ROW).max(1) as usize
    }

    fn size_row_rect(&self, area: Rect, row: usize) -> Rect {
        let list = Self::sizes_rect(area);
        let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(list.x + 1, list.y + 1 + (row as i32 - self.top as i32) * SIZE_ROW, list.w - 2 - bar, SIZE_ROW)
    }

    fn restart_rect(area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width("Restart now"),
            theme::CONTROL_HEIGHT,
        )
    }

    /// Moves the list of sizes so that the row of the keyboard shows.
    fn show_cursor(&mut self, area: Rect) {
        let visible = Self::visible_rows(area);
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + visible {
            self.top = self.cursor + 1 - visible;
        }
    }

    fn scroll_to(&mut self, place: &mut Place<'_>, top: usize) {
        let last = self.size_rows().saturating_sub(Self::visible_rows(place.area()));
        let top = top.min(last);
        if top != self.top {
            self.top = top;
            place.redraw();
        }
    }

    // --- What can be done -----------------------------------------------------

    fn choose_size(&mut self, place: &mut Place<'_>, row: usize) {
        if row >= self.size_rows() {
            return;
        }
        self.cursor = row;
        self.show_cursor(place.area());
        let size = self.size_of_row(row);
        place.change(self, |settings| settings.screen = size);
    }

    fn restart(&mut self, place: &Place<'_>) {
        if self.restart_pending(place.settings()) {
            // The programs are told to end, as with "Restart" of the Menu;
            // this one hears of it like the others.
            let _ = system::restart();
        }
    }
}

impl page::Page for Display {
    type Part = Part;

    fn new(settings: &Settings) -> Self {
        let mut this = Self {
            sizes: system::screen_sizes(),
            current: system::info().screen,
            cursor: 0,
            top: 0,
            scroll: Scrollbar::new(true),
        };
        this.cursor = this.chosen_row(settings);
        this
    }

    fn title(&self) -> &'static str {
        "Display"
    }

    fn icon(&self) -> Icon {
        Icon::Computer
    }

    fn about(&self) -> &'static str {
        "The size of the screen, in pixels."
    }

    fn stops(&self, place: &Place<'_>) -> Vec<Part> {
        let mut stops = vec![Part::Sizes];
        if self.restart_pending(place.settings()) {
            stops.push(Part::Restart);
        }
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if self.scroll.needed() && self.scroll.contains(x, y) {
            return Some(Part::Scroll);
        }
        let area = place.area();
        let list = Self::sizes_rect(area).inset(1);
        if list.contains(x, y) {
            let row = self.top + ((y - list.y) / SIZE_ROW) as usize;
            if row < self.size_rows() && self.size_row_rect(area, row).contains(x, y) {
                return Some(Part::Size(row));
            }
        }
        Self::restart_rect(area).contains(x, y).then_some(Part::Restart)
    }

    /// Brings the scroll bar of the list of sizes up to date.
    fn arrange(&mut self, place: &mut Place<'_>) {
        let area = place.area();
        let rows = self.size_rows();
        let visible = Self::visible_rows(area);
        self.top = self.top.min(rows.saturating_sub(visible));
        let list = Self::sizes_rect(area);
        self.scroll.set(
            Rect::new(list.right() - 1 - theme::SCROLLBAR, list.y + 1, theme::SCROLLBAR, list.h - 2),
            rows,
            visible,
            self.top,
        );
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let settings = place.settings();
        let list = Self::sizes_rect(area);
        let focused = place.keyboard_on() == Some(Part::Sizes);
        painter.panel(list, theme::RADIUS_CONTROL, theme::SURFACE, if focused { theme::ACCENT_MARK } else { theme::BORDER });
        let chosen = self.chosen_row(settings);
        for row in self.top..(self.top + Self::visible_rows(area)).min(self.size_rows()) {
            let area = self.size_row_rect(area, row);
            let highlight = area.inset(2);
            if row == self.cursor && focused {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if place.is_over(Part::Size(row)) {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::HOVER);
            }
            if row == chosen {
                painter.icon(Icon::Check, icons::SMALL, area.x + 8, area.y + (area.h - icons::SMALL as i32) / 2, theme::ACCENT_MARK);
            }
            let size = self.size_of_row(row);
            let name = size.map_or(String::from("Automatic"), |size| format!("{size}"));
            let x = area.x + 8 + icons::SMALL as i32 + 8;
            if row == chosen {
                painter.bold(x, text_y(area), &name, theme::TEXT);
            } else {
                painter.text(x, text_y(area), &name, theme::TEXT);
            }
            let note = match size {
                None => "the system chooses",
                Some(size) if Some(size) == self.current => "in use",
                Some(_) => "",
            };
            painter.text(area.right() - 10 - font::text_width(note), text_y(area), note, theme::TEXT_MUTED);
        }
        if self.scroll.needed() {
            self.scroll.paint(painter, place.is_over(Part::Scroll));
        }

        let mut y = list.bottom() + 12;
        let now = match self.current {
            Some(size) => format!("The screen is {size} now."),
            None => String::from("There is no screen."),
        };
        painter.text(list.x, y, &now, theme::TEXT);
        y += 20;
        let pending = self.restart_pending(settings);
        let next = match (pending, Self::next_size(settings), settings.screen) {
            (true, Some(size), _) => format!("It will be {size} after a restart."),
            (_, _, Some(set)) if chosen == usize::MAX => {
                format!("{set} is set, but it is not offered here.")
            }
            _ => String::from("Another size is used from the next start."),
        };
        painter.text(list.x, y, &next, if pending { theme::TEXT } else { theme::TEXT_MUTED });

        let look = if pending { Look::Primary } else { Look::Plain };
        let touch = place.touch(Part::Restart).disabled(!pending);
        widgets::button(painter, Self::restart_rect(area), "Restart now", look, touch);
    }

    fn told(&self, place: &Place<'_>) -> String {
        let settings = place.settings();
        let name = |size: Option<Size>| size.map_or(String::from("automatic"), |size| format!("{size}"));
        format!(
            "Display: screen size {}, now {}, after a restart {}, on row {} of {}, keyboard on {}",
            name(settings.screen),
            name(self.current),
            name(Self::next_size(settings)),
            name(self.size_of_row(self.cursor)),
            self.size_rows(),
            place.keyboard_told()
        )
    }

    fn is_button(&self, part: Part) -> bool {
        part == Part::Restart
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Sizes => self.choose_size(place, self.cursor),
            Part::Restart => self.restart(place),
            Part::Size(_) | Part::Scroll => {}
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match (part, key.key) {
            (Part::Sizes, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End) => {
                let area = place.area();
                let last = self.size_rows() - 1;
                let page = Self::visible_rows(area);
                // A size that is set but not offered has no row to start from.
                let cursor = self.cursor.min(last);
                self.cursor = match key.key {
                    Key::Up => cursor.saturating_sub(1),
                    Key::Down => (cursor + 1).min(last),
                    Key::PageUp => cursor.saturating_sub(page),
                    Key::PageDown => (cursor + page).min(last),
                    Key::Home => 0,
                    _ => last,
                };
                self.show_cursor(area);
                place.redraw();
            }
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Size(row) => {
                place.focus_on(Part::Sizes);
                self.choose_size(place, row);
            }
            Part::Scroll => {
                if let Some(top) = self.scroll.press(press.x, press.y) {
                    self.scroll_to(place, top);
                }
            }
            Part::Restart => {
                if self.restart_pending(place.settings()) {
                    place.focus_on(Part::Restart);
                }
            }
            Part::Sizes => {}
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        if !self.scroll.dragging() {
            return false;
        }
        if let Some(top) = self.scroll.drag(x, y) {
            self.scroll_to(place, top);
        }
        true
    }

    fn release(&mut self) {
        self.scroll.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        if Self::sizes_rect(place.area()).contains(x, y) {
            self.scroll_to(place, self.top.saturating_add_signed(rows));
        }
    }
}
