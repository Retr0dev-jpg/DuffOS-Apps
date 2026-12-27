//! A text terminal in a window.
//!
//! The text itself (rows of output, the line being typed, scrolling, what is
//! selected) is kept by [`duffos_shell::screen::Screen`], which knows
//! nothing about pixels. This module brings it to the window: a grid of
//! character cells, of which only those that changed are drawn again. The
//! grid follows the size of the window.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::appearance;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{CELL_H, CELL_W, TextStyle};
use duffos_sdk::gui::grid::{self, PADDING};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::window::Window;
use duffos_sdk::time;
use duffos_shell::screen::{Position, Screen};

/// Background of a terminal window.
pub const BACKGROUND: Color = theme::SURFACE;

/// While output is pouring in, the window is brought up to date at most
/// once in this many milliseconds.
const RENDER_INTERVAL_MS: u64 = 30;

/// What a cell of the grid shows.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: char,
    /// Whether the cursor is on the cell.
    cursor: bool,
    /// Whether the cell belongs to the selected text.
    selected: bool,
}

/// The three ways a character is drawn. Each is a table of pixels, so it has
/// the colours there were when it was made.
struct Styles {
    text: TextStyle,
    cursor: TextStyle,
    selected: TextStyle,
    /// The change in how things are to look ([`appearance::changes`]) that
    /// the tables know of.
    look: u32,
}

impl Styles {
    fn new() -> Self {
        Self {
            text: TextStyle::new(theme::TEXT, BACKGROUND),
            cursor: TextStyle::new(theme::ON_ACCENT, theme::ACCENT),
            selected: TextStyle::new(theme::TEXT, theme::SELECTION),
            look: appearance::changes(),
        }
    }
}

/// A cell that is like nothing the grid can show, so that it is drawn.
const UNKNOWN: Cell = Cell {
    ch: '\0',
    cursor: false,
    selected: false,
};

/// A terminal that fills a window. If there is none, nothing of it is seen.
pub struct Terminal {
    window: Option<Rc<Window>>,
    screen: Screen,
    /// The size of the window the grid was laid out for.
    size: (usize, usize),
    columns: usize,
    rows: usize,
    /// What the window shows at the moment, row by row.
    shown: Vec<Cell>,
    /// Whether the text changed since the window was last brought up to date.
    stale: bool,
    /// When the window was last brought up to date, in milliseconds since
    /// the system started.
    last_render: u64,
    /// Where the selection that the mouse is drawing began.
    anchor: Option<Position>,
    styles: Styles,
}

impl Terminal {
    /// A terminal in `window`, whose background is [`BACKGROUND`].
    pub fn new(window: Option<Rc<Window>>) -> Self {
        let size = window.as_ref().map_or((0, 0), |window| window.size());
        let (columns, rows) = grid::grid_size(size.0, size.1);
        Self {
            window,
            screen: Screen::new(columns, rows),
            size,
            columns,
            rows,
            shown: vec![UNKNOWN; columns * rows],
            stale: true,
            last_render: time::uptime_ms(),
            anchor: None,
            styles: Styles::new(),
        }
    }

    /// The window the terminal is shown in.
    pub fn window(&self) -> Option<&Rc<Window>> {
        self.window.as_ref()
    }

    /// Adds output at the end of the text.
    pub fn write(&mut self, text: &str) {
        self.screen.write(text);
        self.stale = true;
    }

    /// Removes all text.
    pub fn clear(&mut self) {
        self.screen.clear();
        self.stale = true;
    }

    /// Shows the line being typed, with the cursor in front of its character
    /// number `cursor`.
    pub fn set_input(&mut self, text: &str, cursor: usize) {
        self.screen.set_input(text, cursor);
        self.stale = true;
    }

    /// Ends the typing: the typed line becomes output.
    pub fn end_input(&mut self) {
        self.screen.end_input();
        self.stale = true;
    }

    /// Ends the typing without a line: what stands there is gone.
    pub fn drop_input(&mut self) {
        self.screen.drop_input();
        self.stale = true;
    }

    /// Takes back the line that output goes to, and the one that is typed behind
    /// it: something else comes in their place.
    pub fn take_line(&mut self) -> String {
        self.stale = true;
        self.screen.take_line()
    }

    /// Scrolls by rows; positive numbers go back to older output.
    pub fn scroll_by(&mut self, rows: isize) {
        self.screen.scroll_by(rows);
        self.stale = true;
    }

    /// Scrolls by pages; positive numbers go back to older output.
    pub fn scroll_pages(&mut self, pages: isize) {
        self.screen.scroll_pages(pages);
        self.stale = true;
    }

    /// The place in the text that a point of the window is nearest to.
    fn place_at(&self, x: i32, y: i32) -> Position {
        let column = (x - PADDING as i32 + CELL_W as i32 / 2).max(0) as usize / CELL_W;
        let row = ((y - PADDING as i32).max(0) as usize / CELL_H).min(self.rows - 1);
        self.screen.position_at(row, column.min(self.columns))
    }

    /// The left mouse button went down at a point of the window: a
    /// selection begins there. The second press of a double click selects
    /// the word, and with `extend` the selection there is reaches to here.
    pub fn press(&mut self, x: i32, y: i32, clicks: u8, extend: bool) {
        let place = self.place_at(x, y);
        match (clicks, extend, self.anchor) {
            (2, _, _) => {
                let (start, end) = self.screen.word_at(place);
                self.screen.select(start, end);
                self.anchor = None;
            }
            (_, true, Some(anchor)) => self.screen.select(anchor, place),
            _ => {
                self.screen.clear_selection();
                self.anchor = Some(place);
            }
        }
        self.stale = true;
    }

    /// The pointer moved with the left button held: the selection reaches
    /// to where it is now. Beyond the top or the bottom, the text scrolls.
    pub fn drag(&mut self, x: i32, y: i32) {
        let Some(anchor) = self.anchor else {
            return;
        };
        if y < 0 {
            self.screen.scroll_by(1);
        } else if y >= self.size.1 as i32 {
            self.screen.scroll_by(-1);
        }
        self.screen.select(anchor, self.place_at(x, y));
        self.stale = true;
    }

    /// Whether any text is selected.
    pub fn has_selection(&self) -> bool {
        self.screen.selection().is_some()
    }

    /// The selected text.
    pub fn selected_text(&self) -> Option<String> {
        self.screen.selected_text()
    }

    pub fn select_all(&mut self) {
        self.screen.select_all();
        self.anchor = None;
        self.stale = true;
    }

    pub fn clear_selection(&mut self) {
        self.screen.clear_selection();
        self.anchor = None;
        self.stale = true;
    }

    /// Lays the grid out again if the window has a new size. Returns
    /// whether it had.
    fn follow_window(&mut self, window: &Window) -> bool {
        let size = window.size();
        if size == self.size {
            return false;
        }
        self.size = size;
        (self.columns, self.rows) = grid::grid_size(size.0, size.1);
        self.screen.resize(self.columns, self.rows);
        self.shown = vec![UNKNOWN; self.columns * self.rows];
        self.anchor = None;
        self.stale = true;
        true
    }

    /// Makes the styles again if things are to look otherwise. Returns
    /// whether they are.
    ///
    /// The system is asked for that here, as it is for the size of the
    /// window: while a command runs, or a program that was started here,
    /// what happens to the window stays in its queue.
    fn follow_look(&mut self) -> bool {
        appearance::refresh();
        if self.styles.look == appearance::changes() {
            return false;
        }
        self.styles = Styles::new();
        self.shown.fill(UNKNOWN);
        self.stale = true;
        true
    }

    /// Brings the window up to date if the text, the window or the colours
    /// changed.
    pub fn render(&mut self) {
        self.last_render = time::uptime_ms();
        let Some(window) = self.window.clone() else {
            return;
        };
        let afresh = self.follow_window(&window) | self.follow_look();
        if !core::mem::take(&mut self.stale) {
            return;
        }
        let Self {
            screen,
            columns,
            rows,
            shown,
            styles,
            ..
        } = self;
        let (columns, rows) = (*columns, *rows);
        let cursor_at = screen.cursor();
        window.draw(|canvas| {
            let mut changed = Rect::default();
            if afresh {
                // The edges around the grid are not the same any more.
                canvas.clear(BACKGROUND.to_native());
                changed = canvas.bounds();
            }
            for row in 0..rows {
                for column in 0..columns {
                    let cell = Cell {
                        ch: screen.cell(row, column),
                        cursor: cursor_at == Some((row, column)),
                        selected: screen.is_selected(row, column),
                    };
                    let slot = &mut shown[row * columns + column];
                    if *slot == cell {
                        continue;
                    }
                    *slot = cell;
                    let area = Rect::new(
                        (PADDING + column * CELL_W) as i32,
                        (PADDING + row * CELL_H) as i32,
                        CELL_W as i32,
                        CELL_H as i32,
                    );
                    let style = match (cell.cursor, cell.selected) {
                        (true, _) => &styles.cursor,
                        (false, true) => &styles.selected,
                        (false, false) => &styles.text,
                    };
                    canvas.draw_char(area.x, area.y, cell.ch, style);
                    changed = changed.union(&area);
                }
            }
            changed
        });
    }

    /// Brings the window up to date if that has not been done for a moment.
    ///
    /// For use while a command is producing output: drawing after every
    /// piece of it would take far longer than producing it.
    pub fn render_if_due(&mut self) {
        if time::uptime_ms().saturating_sub(self.last_render) >= RENDER_INTERVAL_MS {
            self.render();
        }
    }
}
