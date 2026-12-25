//! The window of Settings around the page that shows: the list of pages at
//! its left, the name of the page above it, and the settings as the
//! registry has them, which several pages share.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use duffos_sdk::files as fs;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::Scrollbar;
use duffos_sdk::gui::window::Window;
use duffos_sdk::lang::{Word, shown, t, tf, tr};
use duffos_sdk::registry;
use duffos_sdk::registry::system::{self as stored, Settings};
use duffos_sdk::{Error, rights, test_line};

/// Width of the list of pages.
const SIDEBAR: i32 = 168;
/// Height of a row in the list of pages.
const PAGE_ROW: i32 = 34;
/// Blank space above the list of pages, and at least as much below it.
const PAGES_TOP: i32 = 10;
/// Blank space around the contents of a page.
const MARGIN: i32 = 24;
/// Where the controls of a page begin, below its heading.
const CONTROLS_TOP: i32 = 84;

/// The settings as the registry has them now.
pub fn stored_settings() -> Settings {
    stored::read(|key| registry::read(key).ok().flatten()).0
}

/// What an administrator is asked for before the setting at `key` is changed. Most settings are
/// the user's own, and nobody is asked: these are those of the computer.
fn wish_of(key: &str) -> Word {
    Word(match key {
        stored::SCREEN_SIZE => t!("Change the size of the screen"),
        stored::PROCESSORS => t!("Change how many processors are used"),
        stored::POWER_BUTTON => t!("Change what the power button does"),
        stored::LID => t!("Change what closing the lid does"),
        stored::OPEN_REMOVABLE_DISKS => t!("Change whether disks are opened when they are plugged in"),
        _ => t!("Change a setting of the whole computer"),
    })
}

/// A row of the list of pages.
struct Row {
    /// In English: it is translated when it is painted.
    title: &'static str,
    icon: Icon,
}

pub struct Frame {
    window: Rc<Window>,
    size: (i32, i32),
    /// The window has the keyboard.
    focused: bool,
    /// The settings as they were last read from the registry.
    settings: Settings,
    /// The list of pages, and the one that shows.
    rows: Vec<Row>,
    chosen: usize,
    /// The first row that shows, where the window is too low for all of them.
    top: usize,
    bar: Scrollbar,
    /// Where the pointer is, if it is over the window. What it is over is
    /// looked up when it is asked for: the list can move beneath it.
    pointer: Option<(i32, i32)>,
    /// What shows is not what there is any more.
    stale: bool,
    /// What the tests were last told.
    told: String,
}

impl Frame {
    pub fn new(window: Rc<Window>) -> Self {
        let mut this = Self {
            window,
            size: (0, 0),
            focused: true,
            settings: stored_settings(),
            rows: Vec::new(),
            chosen: 0,
            top: 0,
            bar: Scrollbar::new(true),
            pointer: None,
            stale: true,
            told: String::new(),
        };
        this.fit();
        this
    }

    /// Puts a page at the end of the list.
    pub fn list(&mut self, title: &'static str, icon: Icon) {
        self.rows.push(Row { title, icon });
        self.arrange_list();
    }

    pub fn window(&self) -> Rc<Window> {
        self.window.clone()
    }

    /// The window has another size.
    pub fn fit(&mut self) {
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.show_chosen();
        self.stale = true;
    }

    /// The window came to the front or left it. Reads the settings again:
    /// they may have been changed elsewhere.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.read_again();
    }

    pub fn has_keyboard(&self) -> bool {
        self.focused
    }

    // --- The list of pages ------------------------------------------------------

    /// The place of the page that shows.
    pub fn chosen(&self) -> usize {
        self.chosen
    }

    /// Marks another page as the one that shows.
    pub fn choose(&mut self, row: usize) {
        self.chosen = row;
        self.show_chosen();
    }

    /// The row of the page with this name, in English.
    pub fn row_named(&self, name: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.title.eq_ignore_ascii_case(name))
    }

    /// How many rows the window has room for.
    fn visible_rows(&self) -> usize {
        ((self.size.1 - PAGES_TOP) / PAGE_ROW).max(1) as usize
    }

    /// The rows that show.
    fn rows_in_view(&self) -> core::ops::Range<usize> {
        self.top..(self.top + self.visible_rows()).min(self.rows.len())
    }

    /// Brings the first row and the scroll bar to where they can be in a
    /// window of this size.
    fn arrange_list(&mut self) {
        let visible = self.visible_rows();
        self.top = self.top.min(self.rows.len().saturating_sub(visible));
        let track = Rect::new(SIDEBAR - theme::SCROLLBAR, 0, theme::SCROLLBAR, self.size.1);
        self.bar.set(track, self.rows.len(), visible, self.top);
    }

    /// Moves the list so that the page that shows is among the rows in view.
    fn show_chosen(&mut self) {
        self.top = self.top.clamp((self.chosen + 1).saturating_sub(self.visible_rows()), self.chosen);
        self.arrange_list();
    }

    fn scroll_to(&mut self, top: usize) {
        let before = self.top;
        self.top = top;
        self.arrange_list();
        self.stale |= self.top != before;
    }

    /// The wheel was turned over the window. `false` if the pointer is not
    /// over the list of pages, and the wheel is for the page.
    pub fn wheel(&mut self, x: i32, rows: isize) -> bool {
        if x >= SIDEBAR {
            return false;
        }
        self.scroll_to(self.top.saturating_add_signed(rows));
        true
    }

    /// The left button went down. Says whether that was on the scroll bar.
    pub fn press_bar(&mut self, x: i32, y: i32) -> bool {
        if !self.bar.contains(x, y) {
            return false;
        }
        if let Some(top) = self.bar.press(x, y) {
            self.scroll_to(top);
        }
        true
    }

    /// The pointer moved. Says whether the scroll bar moves with it.
    pub fn drag_bar(&mut self, x: i32, y: i32) -> bool {
        if !self.bar.dragging() {
            return false;
        }
        if let Some(top) = self.bar.drag(x, y) {
            self.scroll_to(top);
        }
        true
    }

    /// The button was let go. Says whether it held the scroll bar.
    pub fn release_bar(&mut self) -> bool {
        let held = self.bar.dragging();
        self.bar.release();
        held
    }

    fn row_rect(&self, row: usize) -> Rect {
        let y = PAGES_TOP + (row as i32 - self.top as i32) * PAGE_ROW;
        // Beside the scroll bar a row has less room around its text.
        let (x, right) = if self.bar.needed() { (4, SIDEBAR - theme::SCROLLBAR - 2) } else { (8, SIDEBAR - 8) };
        Rect::new(x, y, right - x, PAGE_ROW - 4)
    }

    /// The row of the list at a point of the window.
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        self.rows_in_view().find(|&row| self.row_rect(row).contains(x, y))
    }

    /// Where the pointer is, if it is over the window.
    pub fn pointer(&self) -> Option<(i32, i32)> {
        self.pointer
    }

    /// The row of the list the pointer is over, and whether it is over the
    /// scroll bar.
    fn over(&self) -> (Option<usize>, bool) {
        self.pointer.map_or((None, false), |(x, y)| (self.row_at(x, y), self.bar.contains(x, y)))
    }

    /// The pointer is at a point of the window. Says whether it is over
    /// another row of the list than before, or over none any more, or the
    /// same of the scroll bar.
    pub fn pointer_at(&mut self, x: i32, y: i32) -> bool {
        let before = self.over();
        self.pointer = Some((x, y));
        self.over() != before
    }

    /// The pointer is not over the window. Says whether it was.
    pub fn pointer_gone(&mut self) -> bool {
        self.pointer.take().is_some()
    }

    // --- The settings -----------------------------------------------------------

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Reads the settings again: they may have been changed elsewhere.
    pub fn read_again(&mut self) {
        self.settings = stored_settings();
        self.stale = true;
    }

    /// Writes every value that `apply` changes to the registry. The error
    /// is a text for the user, about what could not be kept; none if it is
    /// he who has not allowed it.
    pub fn change(&mut self, apply: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let before = stored_settings();
        let mut after = before;
        apply(&mut after);
        self.store(&before, &after)
    }

    fn store(&mut self, before: &Settings, after: &Settings) -> Result<(), String> {
        let mut failed = None;
        for (key, value) in stored::changes(before, after) {
            let place = registry::settings_key(key);
            match rights::with_administrator(&wish_of(key), || registry::write(&place, &value)) {
                Ok(_) => {}
                // What belongs together is asked for once.
                Err(Error::Cancelled) => break,
                Err(error) => failed = Some(error),
            }
        }
        self.read_again();
        let Some(error) = failed else {
            return Ok(());
        };
        // The registry puts a value to use before it writes it down:
        // where the value is in use, it is the disk that failed.
        Err(if self.settings == *after {
            tf!(
                "The setting is in use, but it could not be written to the disk ({error}). It will be gone after a restart.",
                error = shown(&fs::error(error))
            )
        } else {
            tf!("The setting could not be changed: {error}.", error = shown(&error))
        })
    }

    // --- Painting ---------------------------------------------------------------

    /// The window is to be drawn again.
    pub fn redraw(&mut self) {
        self.stale = true;
    }

    /// Whether the window has to be drawn again; whoever asks does it.
    pub fn take_stale(&mut self) -> bool {
        mem::take(&mut self.stale)
    }

    /// Draws the window with what `paint` paints.
    pub fn draw(&self, paint: &mut dyn FnMut(&mut Canvas<'_>)) {
        self.window.draw(|canvas| {
            paint(canvas);
            canvas.bounds()
        });
    }

    /// Tells the tests what the window shows, unless they have just been
    /// told the same.
    pub fn tell_the_tests(&mut self, told: String) {
        if told != self.told {
            test_line!("settings", "{told}");
            self.told = told;
        }
    }

    /// The part of the window the page has for its controls.
    pub fn content(&self) -> Rect {
        let left = SIDEBAR + 1 + MARGIN;
        Rect::new(left, CONTROLS_TOP, (self.size.0 - left - MARGIN).max(0), (self.size.1 - CONTROLS_TOP - MARGIN).max(0))
    }

    /// Paints everything but the controls of the page, and hands the
    /// painter on for those. `on_list`: the keyboard is on the list of
    /// pages. The name of the page and the line about it are in English.
    pub fn paint<'c, 'a>(&self, canvas: &'c mut Canvas<'a>, on_list: bool, title: &'static str, about: &'static str) -> Painter<'c, 'a> {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        let (width, height) = self.size;

        painter.fill(Rect::new(0, 0, SIDEBAR, height), theme::CHROME);
        painter.fill(Rect::new(SIDEBAR, 0, 1, height), theme::DIVIDER);
        let (over, bar_over) = self.over();
        for index in self.rows_in_view() {
            let Row { title, icon } = &self.rows[index];
            let row = self.row_rect(index);
            if index == self.chosen {
                painter.round(row, theme::RADIUS_CONTROL, theme::SELECTION);
                if self.focused && on_list {
                    painter.stroke(row, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
                }
            } else if over == Some(index) {
                painter.round(row, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            let indent = if self.bar.needed() { 8 } else { 10 };
            painter.icon(*icon, icons::SMALL, row.x + indent, row.y + (row.h - icons::SMALL as i32) / 2, theme::TEXT);
            painter.text(row.x + 2 * indent + icons::SMALL as i32, text_y(row), tr(title), theme::TEXT);
        }
        if self.bar.needed() {
            self.bar.paint(&mut painter, bar_over);
        }

        let left = SIDEBAR + 1 + MARGIN;
        painter.bold(left, 22, tr(title), theme::TEXT);
        painter.text_fitted(left, 46, tr(about), width - left - MARGIN, theme::TEXT_MUTED, font::Weight::Regular);
        painter
    }
}
