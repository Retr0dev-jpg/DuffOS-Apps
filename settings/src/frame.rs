//! The window of Settings around the page that shows: the list of pages at
//! its left, the name of the page above it, and the settings as the
//! registry has them, which several pages share.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::files as fs;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::window::Window;
use duffos_sdk::lang::shown;
use duffos_sdk::registry;
use duffos_sdk::registry::system::{self as stored, Settings};
use duffos_sdk::test_line;

/// Width of the list of pages.
const SIDEBAR: i32 = 168;
/// Height of a row in the list of pages.
const PAGE_ROW: i32 = 34;
/// Blank space around the contents of a page.
const MARGIN: i32 = 24;
/// Where the controls of a page begin, below its heading.
const CONTROLS_TOP: i32 = 84;

/// The settings as the registry has them now.
fn stored_settings() -> Settings {
    stored::read(|key| registry::read(key).ok().flatten()).0
}

/// A row of the list of pages.
struct Row {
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
    /// The row of the list the pointer is over.
    over: Option<usize>,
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
            over: None,
            stale: true,
            told: String::new(),
        };
        this.fit();
        this
    }

    /// Puts a page at the end of the list.
    pub fn list(&mut self, title: &'static str, icon: Icon) {
        self.rows.push(Row { title, icon });
    }

    pub fn window(&self) -> Rc<Window> {
        self.window.clone()
    }

    /// The window has another size.
    pub fn fit(&mut self) {
        let (width, height) = self.window.size();
        self.size = (width as i32, height as i32);
        self.stale = true;
    }

    /// The window came to the front or left it. Reads the settings again:
    /// they may have been changed elsewhere.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.read_settings();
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
    }

    /// The row of the page with this name.
    pub fn row_named(&self, name: &str) -> Option<usize> {
        self.rows.iter().position(|row| row.title.eq_ignore_ascii_case(name))
    }

    fn row_rect(&self, row: usize) -> Rect {
        Rect::new(8, 10 + row as i32 * PAGE_ROW, SIDEBAR - 16, PAGE_ROW - 4)
    }

    /// The row of the list at a point of the window.
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.rows.len()).find(|&row| self.row_rect(row).contains(x, y))
    }

    /// The pointer is at a point of the window. Says whether it is over
    /// another row of the list than before, or over none any more.
    pub fn pointer_at(&mut self, x: i32, y: i32) -> bool {
        let over = self.row_at(x, y);
        core::mem::replace(&mut self.over, over) != over
    }

    /// The pointer is over no row of the list. Says whether it was.
    pub fn pointer_gone(&mut self) -> bool {
        self.over.take().is_some()
    }

    // --- The settings -----------------------------------------------------------

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn read_settings(&mut self) {
        self.settings = stored_settings();
        self.stale = true;
    }

    /// Writes every value that `apply` changes to the registry. The error
    /// is a text for the user, about what could not be kept.
    pub fn change(&mut self, apply: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let before = stored_settings();
        let mut after = before;
        apply(&mut after);
        self.store(&before, &after)
    }

    fn store(&mut self, before: &Settings, after: &Settings) -> Result<(), String> {
        let mut failed = None;
        for (key, value) in stored::changes(before, after) {
            if let Err(error) = registry::write(key, &value) {
                failed = Some(error);
            }
        }
        self.read_settings();
        let Some(error) = failed else {
            return Ok(());
        };
        // The registry puts a value to use before it writes it down:
        // where the value is in use, it is the disk that failed.
        Err(if self.settings == *after {
            format!(
                "The setting is in use, but it could not be written to the disk ({}). It will be gone after a restart.",
                shown(&fs::error(error))
            )
        } else {
            format!("The setting could not be changed: {}.", shown(&error))
        })
    }

    // --- Painting ---------------------------------------------------------------

    /// The window is to be drawn again.
    pub fn redraw(&mut self) {
        self.stale = true;
    }

    /// Whether the window has to be drawn again; whoever asks does it.
    pub fn take_stale(&mut self) -> bool {
        core::mem::take(&mut self.stale)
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
    /// pages.
    pub fn paint<'c, 'a>(&self, canvas: &'c mut Canvas<'a>, on_list: bool, title: &str, about: &str) -> Painter<'c, 'a> {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        let (width, height) = self.size;

        painter.fill(Rect::new(0, 0, SIDEBAR, height), theme::CHROME);
        painter.fill(Rect::new(SIDEBAR, 0, 1, height), theme::DIVIDER);
        for (index, Row { title, icon }) in self.rows.iter().enumerate() {
            let row = self.row_rect(index);
            if index == self.chosen {
                painter.round(row, theme::RADIUS_CONTROL, theme::SELECTION);
                if self.focused && on_list {
                    painter.stroke(row, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
                }
            } else if self.over == Some(index) {
                painter.round(row, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            painter.icon(*icon, icons::SMALL, row.x + 10, row.y + (row.h - icons::SMALL as i32) / 2, theme::TEXT);
            painter.text(row.x + 10 + icons::SMALL as i32 + 10, text_y(row), title, theme::TEXT);
        }

        let left = SIDEBAR + 1 + MARGIN;
        painter.bold(left, 22, title, theme::TEXT);
        painter.text_fitted(left, 46, about, width - left - MARGIN, theme::TEXT_MUTED, font::Weight::Regular);
        painter
    }
}
