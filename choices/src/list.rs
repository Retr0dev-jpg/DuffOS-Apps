//! A list that scrolls, as several pages have one: a line around it, a row
//! the keyboard is on, a mark at what is chosen, and a bar where the rows do
//! not fit. What stands in a row is the page's business.

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::Scrollbar;

/// Height of a row.
pub const ROW: i32 = theme::ROW_HEIGHT;
/// Where the text of a row begins, behind the place of the mark.
const TEXT_LEFT: i32 = 8 + icons::SMALL as i32 + 8;
/// Room between the end of the text of a row and its right edge.
const TEXT_RIGHT: i32 = 10;

/// What of the list is at a point of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Row(usize),
    Bar,
}

impl Spot {
    /// A number for each of them.
    pub fn number(self) -> usize {
        match self {
            Spot::Bar => 0,
            Spot::Row(row) => row + 1,
        }
    }
}

/// How the rows are to be painted.
pub struct Marks {
    /// The keyboard is on the list.
    pub focused: bool,
    /// What the pointer is over.
    pub over: Option<Spot>,
    /// The row of what is chosen, if it has one.
    pub chosen: Option<usize>,
}

pub struct List {
    /// The list with the line around it.
    rect: Rect,
    /// Height of a row.
    row: i32,
    rows: usize,
    /// The row the keyboard is on.
    pub cursor: usize,
    /// The first row that shows.
    top: usize,
    bar: Scrollbar,
}

impl Default for List {
    fn default() -> Self {
        Self::new()
    }
}

impl List {
    pub fn new() -> Self {
        Self::with_rows_of(ROW)
    }

    /// One whose rows are as high as this: for more than one line in each.
    pub fn with_rows_of(row: i32) -> Self {
        Self {
            rect: Rect::new(0, 0, 0, 0),
            row,
            rows: 0,
            cursor: 0,
            top: 0,
            bar: Scrollbar::new(true),
        }
    }

    /// Gives every row another height, because what stands in them needs it. What the keyboard is on still shows if it has shown
    /// before.
    pub fn set_row(&mut self, row: i32) {
        if row != self.row {
            let shows = (self.top..self.top + self.visible()).contains(&self.cursor);
            self.row = row;
            if shows {
                self.show_cursor();
            }
        }
    }

    /// Puts the list where it is to be in the window, with so many rows.
    pub fn arrange(&mut self, rect: Rect, rows: usize) {
        self.rect = rect;
        self.rows = rows;
        let visible = self.visible();
        self.top = self.top.min(rows.saturating_sub(visible));
        let bar = Rect::new(rect.right() - 1 - theme::SCROLLBAR, rect.y + 1, theme::SCROLLBAR, rect.h - 2);
        self.bar.set(bar, rows, visible, self.top);
    }

    /// The height of a list with so many rows, with the line around it.
    pub fn height_of(rows: usize) -> i32 {
        rows as i32 * ROW + 2
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// How many rows fit.
    fn visible(&self) -> usize {
        ((self.rect.h - 2) / self.row).max(1) as usize
    }

    fn row_rect(&self, row: usize) -> Rect {
        let bar = if self.bar.needed() { theme::SCROLLBAR } else { 0 };
        let y = self.rect.y + 1 + (row as i32 - self.top as i32) * self.row;
        Rect::new(self.rect.x + 1, y, self.rect.w - 2 - bar, self.row)
    }

    /// The part of a row that is there for what stands in it.
    pub fn inside(&self, row: usize) -> Rect {
        let area = self.row_rect(row);
        Rect::new(area.x + TEXT_LEFT, area.y, area.w - TEXT_LEFT - TEXT_RIGHT, area.h)
    }

    /// How wide that part is at least: as it is beside the bar.
    pub fn narrowest(&self) -> i32 {
        self.rect.w - 2 - theme::SCROLLBAR - TEXT_LEFT - TEXT_RIGHT
    }

    /// What of the list is at a point of the window.
    pub fn at(&self, x: i32, y: i32) -> Option<Spot> {
        if self.bar.needed() && self.bar.contains(x, y) {
            return Some(Spot::Bar);
        }
        let inside = self.rect.inset(1);
        if !inside.contains(x, y) {
            return None;
        }
        let row = self.top + ((y - inside.y) / self.row) as usize;
        (row < self.rows && self.row_rect(row).contains(x, y)).then_some(Spot::Row(row))
    }

    /// Moves the rows so that the one of the keyboard shows.
    pub fn show_cursor(&mut self) {
        let visible = self.visible();
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top.saturating_add(visible) {
            self.top = self.cursor + 1 - visible;
        }
    }

    /// What the keyboard is on is in this row now, because others have come before it, or have gone. It stays where it
    /// is on the screen as far as that is possible.
    pub fn follow(&mut self, row: usize) {
        self.top = self.top.saturating_add_signed(row as isize - self.cursor as isize);
        self.cursor = row;
    }

    fn scroll_to(&mut self, top: usize) {
        self.top = top.min(self.rows.saturating_sub(self.visible()));
    }

    /// A key that goes from row to row. `false` for any other.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        let last = self.rows.saturating_sub(1);
        let page = self.visible();
        // What is chosen may have no row, and then there is none to start from.
        let cursor = self.cursor.min(last);
        self.cursor = match key.key {
            Key::Up => cursor.saturating_sub(1),
            Key::Down => (cursor + 1).min(last),
            Key::PageUp => cursor.saturating_sub(page),
            Key::PageDown => (cursor + page).min(last),
            Key::Home => 0,
            Key::End => last,
            _ => return false,
        };
        self.show_cursor();
        true
    }

    /// The left button went down at a point of the window. `None` if that is not on the
    /// list; otherwise the row that the keyboard is on from now on, if it was a row.
    pub fn press(&mut self, x: i32, y: i32) -> Option<Option<usize>> {
        match self.at(x, y)? {
            Spot::Row(row) => {
                self.cursor = row;
                Some(Some(row))
            }
            Spot::Bar => {
                self.press_bar(x, y);
                Some(None)
            }
        }
    }

    /// The left button went down on the bar.
    pub fn press_bar(&mut self, x: i32, y: i32) {
        if let Some(top) = self.bar.press(x, y) {
            self.scroll_to(top);
        }
    }

    /// The pointer moved. Says whether the bar moves with it.
    pub fn drag(&mut self, x: i32, y: i32) -> bool {
        if !self.bar.dragging() {
            return false;
        }
        if let Some(top) = self.bar.drag(x, y) {
            self.scroll_to(top);
        }
        true
    }

    pub fn release(&mut self) {
        self.bar.release();
    }

    /// The wheel was turned at a point of the window, by so many rows. Says
    /// whether that moved the list.
    pub fn wheel(&mut self, x: i32, y: i32, rows: isize) -> bool {
        let before = self.top;
        if self.rect.contains(x, y) {
            self.scroll_to(self.top.saturating_add_signed(rows));
        }
        self.top != before
    }

    /// Paints the list. `row` paints what stands in a row, into the part of it
    /// that is there for text.
    pub fn paint(&self, painter: &mut Painter<'_, '_>, marks: &Marks, mut row: impl FnMut(&mut Painter<'_, '_>, usize, Rect)) {
        let line = if marks.focused { theme::ACCENT_MARK } else { theme::BORDER };
        painter.panel(self.rect, theme::RADIUS_CONTROL, theme::SURFACE, line);
        for index in self.top..(self.top + self.visible()).min(self.rows) {
            let area = self.row_rect(index);
            if index == self.cursor && marks.focused {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::SELECTION);
            } else if marks.over == Some(Spot::Row(index)) {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::HOVER);
            }
            if marks.chosen == Some(index) {
                let y = area.y + (area.h - icons::SMALL as i32) / 2;
                painter.icon(Icon::Check, icons::SMALL, area.x + 8, y, theme::ACCENT_MARK);
            }
            row(painter, index, self.inside(index));
        }
        if self.bar.needed() {
            self.bar.paint(painter, marks.over == Some(Spot::Bar));
        }
    }
}
