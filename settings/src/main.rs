//! Settings: the program behind the "Settings" window.
//!
//! A list of pages at the left, and the page that is chosen beside it. What
//! is set here goes to the registry, to the branch `system`: the kernel
//! builds its view of that branch again after every change, so a setting
//! is in use at once, and it is on the disk when the change returns. The
//! one exception is the size of the screen: only the firmware can change
//! it, so it is used from the next start, and the page offers to restart.
//!
//! Which keys the settings are and how their values are read is in
//! `duffos_registry::system`, which the kernel uses as well: this program
//! has no way to the settings that another program of the system would
//! not have.
//!
//! The page "Apps" lists the programs that the Installer has put on the
//! system from packages, each with its version and with what it holds on
//! the volume, and takes one off again: out of the Menu, off the volume
//! and out of the registry. How that is done is in
//! `duffos_pack::install`, the same code the Installer installs with.
//!
//! The page "Network" is in `network.rs`. A click on the sign of the
//! network in the taskbar starts Settings with the word `network`, and
//! the program opens on that page; the name of any page does the same.

#![no_std]
#![no_main]

extern crate alloc;

mod network;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_desk::shortcut::{self, Points, Shortcut};
use duffos_desk::standard;
use duffos_explorer::several;
use duffos_sdk::files as fs;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look, Scrollbar, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::packages::{self, Installed};
use duffos_sdk::registry::system::{self as stored, Backdrop, Settings};
use duffos_sdk::system::{self, LogLevel, Size};
use duffos_sdk::{env, println, registry, test_line, time};
use files::Disk;

use crate::network::{Control, NetworkPage};

// The size of the client area of a new window, and the smallest the
// program can work with.
duffos_sdk::program! {
    main: main,
    id: "settings",
    name: "Settings",
    version: env!("CARGO_PKG_VERSION"),
    window: "640x440",
    window_min: "540x340",
    icon: "gear",
    // One window at most: asking for it again brings that one to the front.
    single: "yes",
}

/// Width of the list of pages.
const SIDEBAR: i32 = 168;
/// Height of a row in the list of pages.
const PAGE_ROW: i32 = 34;
/// Blank space around the contents of a page.
const MARGIN: i32 = 24;
/// Where the controls of a page begin, below its heading.
const CONTROLS_TOP: i32 = 84;
/// Height of a row in the list of screen sizes.
const SIZE_ROW: i32 = theme::ROW_HEIGHT;
/// Width of the list of screen sizes.
const SIZES_WIDTH: i32 = 300;
/// Height of a setting that is switched on or off, with its explanation.
const SWITCH_ROW: i32 = 62;
/// Size of a sample of a colour of the desktop.
const SWATCH: (i32, i32) = (56, 36);
const SWATCH_GAP: i32 = 12;
/// Height of a row in the list of installed programs.
const APP_ROW: i32 = theme::ROW_HEIGHT;
/// Width of the column of sizes in that list.
const APP_SIZE: i32 = 9 * font::CELL_W as i32;

/// A size in words: "72 KB".
fn size_words(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..0x10_0000 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{}.{} MB", bytes / 0x10_0000, bytes % 0x10_0000 * 10 / 0x10_0000),
    }
}

/// What a program holds on the volume, in words: "2 files, 72 KB".
fn held_words((files, bytes): (usize, u64)) -> String {
    format!("{files} {}, {}", if files == 1 { "file" } else { "files" }, size_words(bytes))
}
/// Rows a list moves by for one notch of the mouse wheel.
const WHEEL_ROWS: isize = 3;
/// The button that puts the marked program on the desktop.
const ON_DESKTOP: &str = "Put on the desktop";
/// The button that puts back the icons of a new desktop.
const PUT_BACK: &str = "Put the standard icons back";
/// What stands above that button until it was pressed.
const PUT_BACK_HINT: &str = "For the icons of a new desktop that are gone.";
/// How often the page "About" looks at the system again.
const ABOUT_REFRESH_MS: u64 = 2000;
/// How often the page "Network" looks at the network while it shows.
const NETWORK_REFRESH_MS: u64 = 1000;
/// The picture of the page "Apps": four squares, in lines of the colour
/// of the text like the pictures of the other pages. It is a drawing of
/// this program's own: the pictures the system has for programs and for
/// "about" are coloured ones.
const APPS_ICON: &str =
    "tint outline 6 6 22 22 5 5, outline 36 6 22 22 5 5, outline 6 36 22 22 5 5, outline 36 36 22 22 5 5";
/// The picture of the page "About": the letter i in a circle, in lines.
const ABOUT_ICON: &str = "tint ring 32 32 25 5, disc 32 20 4, line 32 30 32 46 6";
/// The picture of the page "Keyboard": a board with a row of keys and the
/// long key below them, in lines.
const KEYBOARD_ICON: &str = "tint outline 4 14 56 36 6 5, block 13 23 7 6 2, block 24 23 7 6 2, block 34 23 7 6 2,                              block 45 23 7 6 2, line 21 39 43 39 5";

/// The pages of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Display,
    Desktop,
    Taskbar,
    Keyboard,
    Network,
    Apps,
    About,
}

const PAGES: [Page; 7] = [
    Page::Display,
    Page::Desktop,
    Page::Taskbar,
    Page::Keyboard,
    Page::Network,
    Page::Apps,
    Page::About,
];

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Display => "Display",
            Page::Desktop => "Desktop",
            Page::Taskbar => "Taskbar",
            Page::Keyboard => "Keyboard",
            Page::Network => "Network",
            Page::Apps => "Apps",
            Page::About => "About",
        }
    }

    /// The picture beside the name of the page: a few lines in the colour
    /// of the text, for every page alike. A drawing is read once and kept.
    fn icon(self) -> Icon {
        match self {
            Page::Display => Icon::Computer,
            Page::Desktop => Icon::Pictures,
            Page::Taskbar => Icon::Taskbar,
            Page::Keyboard => Icon::from_description(KEYBOARD_ICON).unwrap_or(Icon::Terminal),
            Page::Network => Icon::Network,
            Page::Apps => Icon::from_description(APPS_ICON).unwrap_or(Icon::Package),
            Page::About => Icon::from_description(ABOUT_ICON).unwrap_or(Icon::Info),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Page::Display => "The size of the screen, in pixels.",
            Page::Desktop => "What is behind the windows.",
            Page::Taskbar => "The bar at the bottom of the screen.",
            Page::Keyboard => "The keys, and what the menus say about them.",
            Page::Network => "The cable, the address, the name of the computer.",
            Page::Apps => "The programs that were installed from packages.",
            Page::About => "This system and the computer it runs on.",
        }
    }
}

/// A setting that is either on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Switch {
    DesktopIcons,
    GroupWindows,
    ShowDate,
    /// The keys beside the items of a menu: one setting for the menus of
    /// the system and of every program.
    ShortcutHints,
}

impl Switch {
    fn label(self) -> &'static str {
        match self {
            Switch::DesktopIcons => "Icons on the desktop",
            Switch::GroupWindows => "One button for all windows of a program",
            Switch::ShowDate => "Date beside the clock",
            Switch::ShortcutHints => "Shortcuts beside the items of a menu",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Switch::DesktopIcons => "Shortcuts to folders and programs.",
            Switch::GroupWindows => "A click on the button shows its windows.",
            Switch::ShowDate => "Without it the taskbar shows the time alone.",
            Switch::ShortcutHints => "Ctrl+V beside Paste, in every program.",
        }
    }

    fn is_on(self, settings: &Settings) -> bool {
        match self {
            Switch::DesktopIcons => settings.desktop_icons,
            Switch::GroupWindows => settings.group_windows,
            Switch::ShowDate => settings.show_date,
            Switch::ShortcutHints => settings.shortcut_hints,
        }
    }

    fn set(self, settings: &mut Settings, on: bool) {
        match self {
            Switch::DesktopIcons => settings.desktop_icons = on,
            Switch::GroupWindows => settings.group_windows = on,
            Switch::ShowDate => settings.show_date = on,
            Switch::ShortcutHints => settings.shortcut_hints = on,
        }
    }
}

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Pages,
    Sizes,
    Restart,
    Switch(Switch),
    Colours,
    /// The list of installed programs.
    Apps,
    Uninstall,
    /// The button that puts the marked program on the desktop.
    OnDesktop,
    /// The button that puts the standard icons back.
    PutBack,
    /// Something on the page "Network".
    Network(Control),
}

/// What the pointer can be over, and pressed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Nothing,
    Page(Page),
    /// A row of the list of sizes; row 0 is "Automatic".
    Size(usize),
    Scroll,
    Restart,
    Switch(Switch),
    Colour(Backdrop),
    /// A row of the list of installed programs.
    App(usize),
    Uninstall,
    OnDesktop,
    PutBack,
    /// Something on the page "Network".
    Network(Control),
}

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

struct SettingsWindow {
    window: Rc<Window>,
    size: (i32, i32),
    focused: bool,
    page: Page,
    focus: Focus,
    hover: Part,
    /// What the left button went down on and is still held on.
    pressed: Part,
    /// The settings as they were last read from the registry.
    settings: Settings,
    /// The sizes the firmware offers, which do not change while the system
    /// runs, and neither does the size the screen has.
    sizes: Vec<Size>,
    current: Option<Size>,
    /// The size the screen will have after the next start, with the
    /// settings as they are.
    next: Option<Size>,
    /// The row of the list of sizes the keyboard is on.
    cursor: usize,
    /// The first row of the list of sizes that shows.
    top: usize,
    scroll: Scrollbar,
    /// The name of the processor, which does not change.
    processor: String,
    /// The programs that were installed from packages, in the order of
    /// their names.
    apps: Vec<Installed>,
    /// What each of them holds on the volume: its files and their bytes.
    /// Nothing for a program whose folder cannot be read.
    app_sizes: Vec<Option<(usize, u64)>>,
    /// The row of the list of programs that is marked.
    app_cursor: usize,
    /// The first row of the list of programs that shows.
    apps_top: usize,
    /// What was last done for the marked program, in a sentence: it stands
    /// in place of the line about the program until another is marked.
    apps_said: String,
    /// What putting the standard icons back did, in a sentence.
    icons_said: String,
    /// The page "Network".
    network: NetworkPage,
    stale: bool,
    /// What the tests were last told.
    told: String,
}

/// A number of bytes as mebibytes with one decimal, such as `511.4 MiB`.
struct Mib(u64);

impl fmt::Display for Mib {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MIB: u64 = 1024 * 1024;
        write!(f, "{}.{} MiB", self.0 / MIB, self.0 % MIB * 10 / MIB)
    }
}

/// The settings as the registry has them now.
fn stored_settings() -> Settings {
    stored::read(|key| registry::read(key).ok().flatten()).0
}

/// A span of time in words: "42 s", "5 min", "2 h 13 min".
fn duration_text(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    match (seconds / 3600, seconds % 3600 / 60) {
        (0, 0) => format!("{seconds} s"),
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

impl SettingsWindow {
    fn new(window: Rc<Window>) -> Self {
        let (width, height) = window.size();
        let settings = stored_settings();
        let info = system::info();
        let mut this = Self {
            window,
            size: (width as i32, height as i32),
            focused: true,
            page: Page::Display,
            focus: Focus::Pages,
            hover: Part::Nothing,
            pressed: Part::Nothing,
            settings,
            sizes: system::screen_sizes(),
            current: info.screen,
            next: system::screen_after_restart(settings.screen),
            cursor: 0,
            top: 0,
            scroll: Scrollbar::new(true),
            processor: info.processor,
            apps: Vec::new(),
            app_sizes: Vec::new(),
            app_cursor: 0,
            apps_top: 0,
            apps_said: String::new(),
            icons_said: String::new(),
            network: NetworkPage::new(),
            stale: true,
            told: String::new(),
        };
        this.cursor = this.chosen_row();
        this.read_apps();
        this
    }

    // --- What the screen can be ---------------------------------------------

    /// The sizes the firmware offers.
    fn sizes(&self) -> &[Size] {
        &self.sizes
    }

    /// Number of rows in the list of sizes: "Automatic" and the sizes.
    fn size_rows(&self) -> usize {
        self.sizes().len() + 1
    }

    /// The size a row of the list stands for; `None` for "Automatic".
    fn size_of_row(&self, row: usize) -> Option<Size> {
        row.checked_sub(1).and_then(|index| self.sizes().get(index).copied())
    }

    /// The row of the size that is set. A size that the firmware does not
    /// offer has no row.
    fn chosen_row(&self) -> usize {
        match self.settings.screen {
            None => 0,
            Some(size) => self.sizes().iter().position(|other| *other == size).map_or(usize::MAX, |index| index + 1),
        }
    }

    /// The size the screen has now.
    fn current_size(&self) -> Option<Size> {
        self.current
    }

    /// The size the screen will have after the next start. The kernel
    /// says which: it is the rule the boot follows.
    fn next_size(&self) -> Option<Size> {
        self.next
    }

    /// Whether a restart would change the size of the screen.
    fn restart_pending(&self) -> bool {
        self.next_size().is_some() && self.next_size() != self.current_size()
    }

    /// Reads the settings again: they may have been changed elsewhere.
    fn read_settings(&mut self) {
        self.settings = stored_settings();
        self.next = system::screen_after_restart(self.settings.screen);
        self.stale = true;
    }

    /// Reads again which programs are installed: the Installer may have
    /// run since.
    fn read_apps(&mut self) {
        self.apps = packages::installed();
        self.app_sizes = self.apps.iter().map(packages::size_of).collect();
        self.app_cursor = self.app_cursor.min(self.apps.len().saturating_sub(1));
        if self.apps.is_empty() && matches!(self.focus, Focus::Uninstall | Focus::OnDesktop) {
            self.focus = Focus::Apps;
        }
        self.stale = true;
    }

    // --- Layout -------------------------------------------------------------

    fn page_rect(&self, page: Page) -> Rect {
        let index = PAGES.iter().position(|other| *other == page).unwrap_or(0) as i32;
        Rect::new(8, 10 + index * PAGE_ROW, SIDEBAR - 16, PAGE_ROW - 4)
    }

    /// The part of the window the chosen page has for its controls.
    fn content(&self) -> Rect {
        let left = SIDEBAR + 1 + MARGIN;
        Rect::new(left, CONTROLS_TOP, (self.size.0 - left - MARGIN).max(0), (self.size.1 - CONTROLS_TOP - MARGIN).max(0))
    }

    /// The list of sizes, with its line around it.
    fn sizes_rect(&self) -> Rect {
        let content = self.content();
        // Below it: two lines of explanation and the button to restart.
        let below = 2 * 20 + 12 + theme::CONTROL_HEIGHT + 12;
        Rect::new(content.x, content.y, content.w.min(SIZES_WIDTH), (content.h - below).max(SIZE_ROW + 2))
    }

    /// Rows of the list of sizes that fit.
    fn visible_rows(&self) -> usize {
        ((self.sizes_rect().h - 2) / SIZE_ROW).max(1) as usize
    }

    fn size_row_rect(&self, row: usize) -> Rect {
        let list = self.sizes_rect();
        let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(list.x + 1, list.y + 1 + (row as i32 - self.top as i32) * SIZE_ROW, list.w - 2 - bar, SIZE_ROW)
    }

    fn restart_rect(&self) -> Rect {
        let content = self.content();
        Rect::new(
            content.x,
            content.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width("Restart now"),
            theme::CONTROL_HEIGHT,
        )
    }

    /// The list of installed programs, with its line around it.
    fn apps_rect(&self) -> Rect {
        let content = self.content();
        // Below it: a line about the program that is marked, and the
        // button that takes it off.
        let below = 20 + 12 + theme::CONTROL_HEIGHT + 12;
        Rect::new(content.x, content.y, content.w, (content.h - below).max(APP_ROW + 2))
    }

    /// Rows of the list of programs that fit.
    fn visible_apps(&self) -> usize {
        ((self.apps_rect().h - 2) / APP_ROW).max(1) as usize
    }

    fn app_row_rect(&self, row: usize) -> Rect {
        let list = self.apps_rect();
        Rect::new(list.x + 1, list.y + 1 + (row as i32 - self.apps_top as i32) * APP_ROW, list.w - 2, APP_ROW)
    }

    fn uninstall_rect(&self) -> Rect {
        let content = self.content();
        Rect::new(
            content.x,
            content.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width("Uninstall"),
            theme::CONTROL_HEIGHT,
        )
    }

    /// The button that puts the marked program on the desktop, beside the
    /// one that takes it off.
    fn on_desktop_rect(&self) -> Rect {
        let uninstall = self.uninstall_rect();
        Rect::new(uninstall.right() + 10, uninstall.y, widgets::button_width(ON_DESKTOP), theme::CONTROL_HEIGHT)
    }

    /// The button that puts the standard icons back, at the foot of the
    /// page "Desktop".
    fn put_back_rect(&self) -> Rect {
        let content = self.content();
        Rect::new(
            content.x,
            content.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width(PUT_BACK),
            theme::CONTROL_HEIGHT,
        )
    }

    /// The switches of the chosen page, from the top.
    fn switches(&self) -> &'static [Switch] {
        match self.page {
            Page::Desktop => &[Switch::DesktopIcons],
            Page::Taskbar => &[Switch::GroupWindows, Switch::ShowDate],
            Page::Keyboard => &[Switch::ShortcutHints],
            Page::Display | Page::Network | Page::Apps | Page::About => &[],
        }
    }

    fn switch_rect(&self, switch: Switch) -> Rect {
        let content = self.content();
        let index = self.switches().iter().position(|other| *other == switch).unwrap_or(0) as i32;
        Rect::new(content.x - 8, content.y + index * SWITCH_ROW, content.w + 16, SWITCH_ROW - 10)
    }

    fn swatch_rect(&self, backdrop: Backdrop) -> Rect {
        let content = self.content();
        let index = Backdrop::ALL.iter().position(|other| *other == backdrop).unwrap_or(0) as i32;
        Rect::new(
            content.x + index * (SWATCH.0 + SWATCH_GAP),
            content.y + SWITCH_ROW + 30,
            SWATCH.0,
            SWATCH.1,
        )
    }

    /// Where the keyboard can go on the chosen page, in the order of Tab.
    fn stops(&self) -> Vec<Focus> {
        let mut stops = vec![Focus::Pages];
        match self.page {
            Page::Display => {
                stops.push(Focus::Sizes);
                if self.restart_pending() {
                    stops.push(Focus::Restart);
                }
            }
            Page::Desktop => {
                stops.push(Focus::Switch(Switch::DesktopIcons));
                stops.push(Focus::Colours);
                stops.push(Focus::PutBack);
            }
            Page::Taskbar => {
                stops.push(Focus::Switch(Switch::GroupWindows));
                stops.push(Focus::Switch(Switch::ShowDate));
            }
            Page::Keyboard => stops.push(Focus::Switch(Switch::ShortcutHints)),
            Page::Network => stops.extend(self.network.stops().into_iter().map(Focus::Network)),
            Page::Apps => {
                stops.push(Focus::Apps);
                if !self.apps.is_empty() {
                    stops.push(Focus::Uninstall);
                    stops.push(Focus::OnDesktop);
                }
            }
            Page::About => {}
        }
        stops
    }

    fn part_at(&self, x: i32, y: i32) -> Part {
        for page in PAGES {
            if self.page_rect(page).contains(x, y) {
                return Part::Page(page);
            }
        }
        match self.page {
            Page::Display => {
                if self.scroll.needed() && self.scroll.contains(x, y) {
                    return Part::Scroll;
                }
                let list = self.sizes_rect().inset(1);
                if list.contains(x, y) {
                    let row = self.top + ((y - list.y) / SIZE_ROW) as usize;
                    if row < self.size_rows() && self.size_row_rect(row).contains(x, y) {
                        return Part::Size(row);
                    }
                }
                if self.restart_rect().contains(x, y) {
                    return Part::Restart;
                }
            }
            Page::Desktop | Page::Taskbar | Page::Keyboard => {
                for &switch in self.switches() {
                    if self.switch_rect(switch).contains(x, y) {
                        return Part::Switch(switch);
                    }
                }
                if self.page == Page::Desktop {
                    for backdrop in Backdrop::ALL {
                        if self.swatch_rect(backdrop).contains(x, y) {
                            return Part::Colour(backdrop);
                        }
                    }
                    if self.put_back_rect().contains(x, y) {
                        return Part::PutBack;
                    }
                }
            }
            Page::Network => {
                if let Some(control) = self.network.control_at(x, y) {
                    return Part::Network(control);
                }
            }
            Page::Apps => {
                let list = self.apps_rect().inset(1);
                if list.contains(x, y) {
                    let row = self.apps_top + ((y - list.y) / APP_ROW) as usize;
                    if row < self.apps.len() {
                        return Part::App(row);
                    }
                }
                if self.uninstall_rect().contains(x, y) {
                    return Part::Uninstall;
                }
                if self.on_desktop_rect().contains(x, y) {
                    return Part::OnDesktop;
                }
            }
            Page::About => {}
        }
        Part::Nothing
    }

    /// Brings the scroll bar of the list of sizes up to date, and the list
    /// of programs to where its marked row shows.
    fn arrange(&mut self) {
        self.network.place(self.content());
        // The field the keyboard is on shows it, and no other does.
        let on_field = match self.focus {
            Focus::Network(control) if self.focused && self.page == Page::Network => Some(control),
            _ => None,
        };
        self.network.set_focus(on_field, false);
        let visible = self.visible_apps();
        self.apps_top = self.apps_top.min(self.apps.len().saturating_sub(visible));
        if self.app_cursor < self.apps_top {
            self.apps_top = self.app_cursor;
        } else if self.app_cursor >= self.apps_top + visible {
            self.apps_top = self.app_cursor + 1 - visible;
        }
        let rows = self.size_rows();
        let visible = self.visible_rows();
        self.top = self.top.min(rows.saturating_sub(visible));
        let list = self.sizes_rect();
        self.scroll.set(
            Rect::new(list.right() - 1 - theme::SCROLLBAR, list.y + 1, theme::SCROLLBAR, list.h - 2),
            rows,
            visible,
            self.top,
        );
    }

    /// Moves the list of sizes so that the row of the keyboard shows.
    fn show_cursor(&mut self) {
        let visible = self.visible_rows();
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + visible {
            self.top = self.cursor + 1 - visible;
        }
    }

    // --- Painting -----------------------------------------------------------

    fn paint_switch(&self, painter: &mut Painter<'_, '_>, switch: Switch) {
        let row = self.switch_rect(switch);
        let hovered = self.hover == Part::Switch(switch);
        if hovered {
            painter.round(row, theme::RADIUS_CONTROL, theme::HOVER);
        }
        let on = switch.is_on(&self.settings);
        let (width, height) = widgets::SWITCH_SIZE;
        let knob = Rect::new(row.right() - 8 - width, row.y + (row.h - height) / 2, width, height);
        let word = if on { "On" } else { "Off" };
        let word_x = knob.x - 10 - font::text_width(word);
        painter.text(word_x, text_y(knob), word, theme::TEXT_MUTED);
        // The words at the left end where the ones at the right begin.
        let room = word_x - 12 - (row.x + 8);
        painter.text_fitted(row.x + 8, row.y + 8, switch.label(), room, theme::TEXT, font::Weight::Regular);
        painter.text_fitted(row.x + 8, row.y + 8 + 20, switch.hint(), room, theme::TEXT_MUTED, font::Weight::Regular);
        let touch = Touch::new(hovered, self.pressed == Part::Switch(switch))
            .focused(self.focused && self.focus == Focus::Switch(switch));
        widgets::switch(painter, knob, on, touch);
    }

    fn paint_display(&self, painter: &mut Painter<'_, '_>) {
        let list = self.sizes_rect();
        let focused = self.focused && self.focus == Focus::Sizes;
        painter.panel(list, theme::RADIUS_CONTROL, theme::SURFACE, if focused { theme::ACCENT } else { theme::BORDER });
        let chosen = self.chosen_row();
        let current = self.current_size();
        for row in self.top..(self.top + self.visible_rows()).min(self.size_rows()) {
            let area = self.size_row_rect(row);
            let highlight = area.inset(2);
            if row == self.cursor && focused {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Part::Size(row) {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::HOVER);
            }
            if row == chosen {
                painter.icon(Icon::Check, icons::SMALL, area.x + 8, area.y + (area.h - icons::SMALL as i32) / 2, theme::ACCENT);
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
                Some(size) if Some(size) == current => "in use",
                Some(_) => "",
            };
            painter.text(area.right() - 10 - font::text_width(note), text_y(area), note, theme::TEXT_MUTED);
        }
        if self.scroll.needed() {
            self.scroll.paint(painter, self.hover == Part::Scroll);
        }

        let mut y = list.bottom() + 12;
        let now = match current {
            Some(size) => format!("The screen is {size} now."),
            None => String::from("There is no screen."),
        };
        painter.text(list.x, y, &now, theme::TEXT);
        y += 20;
        let pending = self.restart_pending();
        let next = match (pending, self.next_size(), self.settings.screen) {
            (true, Some(size), _) => format!("It will be {size} after a restart."),
            (_, _, Some(set)) if self.chosen_row() == usize::MAX => {
                format!("{set} is set, but it is not offered here.")
            }
            _ => String::from("Another size is used from the next start."),
        };
        painter.text(list.x, y, &next, if pending { theme::TEXT } else { theme::TEXT_MUTED });

        let button = self.restart_rect();
        let touch = Touch::new(self.hover == Part::Restart, self.pressed == Part::Restart)
            .disabled(!pending)
            .focused(self.focused && self.focus == Focus::Restart);
        let look = if pending { Look::Primary } else { Look::Plain };
        widgets::button(painter, button, "Restart now", look, touch);
    }

    fn paint_desktop(&self, painter: &mut Painter<'_, '_>) {
        self.paint_switch(painter, Switch::DesktopIcons);
        let content = self.content();
        let first = self.swatch_rect(Backdrop::ALL[0]);
        painter.text(content.x, first.y - 26, "Colour of the desktop", theme::TEXT);
        let focused = self.focused && self.focus == Focus::Colours;
        for backdrop in Backdrop::ALL {
            let area = self.swatch_rect(backdrop);
            let chosen = backdrop == self.settings.backdrop;
            painter.panel(area, theme::RADIUS_CONTROL, theme::backdrop(backdrop), theme::BORDER);
            if chosen {
                painter.stroke(area.inset(-2), theme::RADIUS_CONTROL + 2, theme::ACCENT);
                painter.stroke(area.inset(-3), theme::RADIUS_CONTROL + 3, theme::ACCENT);
                painter.icon_centred(Icon::Check, icons::SMALL, area, theme::ACCENT);
            } else if self.hover == Part::Colour(backdrop) {
                painter.stroke(area.inset(-2), theme::RADIUS_CONTROL + 2, theme::BORDER);
            }
            let name = backdrop.name();
            let color = if chosen { theme::TEXT } else { theme::TEXT_MUTED };
            painter.text(area.x + (area.w - font::text_width(name)) / 2, area.bottom() + 8, name, color);
        }
        if focused {
            let row = Rect::new(
                first.x - 8,
                first.y - 8,
                Backdrop::ALL.len() as i32 * (SWATCH.0 + SWATCH_GAP) - SWATCH_GAP + 16,
                SWATCH.1 + 16 + 8 + CELL_H as i32,
            );
            painter.stroke(row, theme::RADIUS_CONTROL + 2, theme::ACCENT);
        }

        // The icons of a new desktop, for where they are gone.
        let button = self.put_back_rect();
        let said = if self.icons_said.is_empty() { PUT_BACK_HINT } else { self.icons_said.as_str() };
        let muted = theme::TEXT_MUTED;
        painter.text_fitted(content.x, button.y - 12 - CELL_H as i32, said, content.w, muted, font::Weight::Regular);
        let touch = Touch::new(self.hover == Part::PutBack, self.pressed == Part::PutBack)
            .focused(self.focused && self.focus == Focus::PutBack);
        widgets::button(painter, button, PUT_BACK, Look::Plain, touch);
    }

    fn paint_apps(&self, painter: &mut Painter<'_, '_>) {
        let list = self.apps_rect();
        let focused = self.focused && self.focus == Focus::Apps;
        painter.panel(list, theme::RADIUS_CONTROL, theme::SURFACE, if focused { theme::ACCENT } else { theme::BORDER });
        if self.apps.is_empty() {
            let room = list.w - 24;
            let muted = theme::TEXT_MUTED;
            painter.text_fitted(list.x + 12, list.y + 12, "No program was installed from a package.", room, muted, font::Weight::Regular);
            painter.text_fitted(list.x + 12, list.y + 32, "Open a package (a .duff file) to install one.", room, muted, font::Weight::Regular);
        }
        for row in self.apps_top..(self.apps_top + self.visible_apps()).min(self.apps.len()) {
            let area = self.app_row_rect(row);
            let highlight = area.inset(2);
            if row == self.app_cursor {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Part::App(row) {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let program = &self.apps[row];
            painter.icon(Icon::Package, icons::SMALL, area.x + 8, area.y + (area.h - icons::SMALL as i32) / 2, theme::TEXT);
            let size = self.app_sizes.get(row).copied().flatten().map_or(String::new(), |(_, bytes)| size_words(bytes));
            painter.text(area.right() - 10 - font::text_width(&size), text_y(area), &size, theme::TEXT_MUTED);
            let version = format!("version {}", program.version);
            let version_x = area.right() - 10 - APP_SIZE - font::text_width(&version);
            let x = area.x + 8 + icons::SMALL as i32 + 8;
            painter.text_fitted(x, text_y(area), &program.name, version_x - 12 - x, theme::TEXT, font::Weight::Bold);
            painter.text(version_x, text_y(area), &version, theme::TEXT_MUTED);
        }

        let about = match self.apps.get(self.app_cursor) {
            Some(_) if !self.apps_said.is_empty() => self.apps_said.clone(),
            Some(program) => match self.app_sizes.get(self.app_cursor).copied().flatten() {
                Some(held) => format!("{} {} is in {}: {}.", program.name, program.version, program.folder, held_words(held)),
                None => format!("{} {} is in {}.", program.name, program.version, program.folder),
            },
            None => String::from("The system's own programs are not listed here."),
        };
        painter.text_fitted(list.x, list.bottom() + 12, &about, list.w, theme::TEXT_MUTED, font::Weight::Regular);
        let touch = Touch::new(self.hover == Part::Uninstall, self.pressed == Part::Uninstall)
            .disabled(self.apps.is_empty())
            .focused(self.focused && self.focus == Focus::Uninstall);
        widgets::button(painter, self.uninstall_rect(), "Uninstall", Look::Plain, touch);
        let touch = Touch::new(self.hover == Part::OnDesktop, self.pressed == Part::OnDesktop)
            .disabled(self.apps.is_empty())
            .focused(self.focused && self.focus == Focus::OnDesktop);
        widgets::button(painter, self.on_desktop_rect(), ON_DESKTOP, Look::Plain, touch);
    }

    /// The facts of the page "About": what they are called and what they
    /// are.
    fn facts(&self) -> Vec<(&'static str, String)> {
        let info = system::info();
        let memory = format!("{}, {} free", Mib(info.memory_bytes), Mib(info.memory_free_bytes));
        let disk = match fs::info() {
            Ok(info) => format!("\"{}\": {}, {} free", info.label, Mib(info.total_bytes), Mib(info.free_bytes)),
            Err(error) => format!("not available ({error})"),
        };
        let screen = match (self.current_size(), info.native_screen) {
            (Some(size), Some(native)) if native != size => format!("{size} (the screen's own size is {native})"),
            (Some(size), _) => format!("{size}"),
            (None, _) => String::from("none"),
        };
        vec![
            ("System", format!("DuffOS {}", info.version)),
            ("Processor", self.processor.clone()),
            ("Memory", memory),
            ("Disk", disk),
            ("Screen", screen),
            ("Running for", duration_text(time::uptime_ms())),
        ]
    }

    fn paint_about(&self, painter: &mut Painter<'_, '_>) {
        let content = self.content();
        painter.icon(Icon::Logo, icons::HUGE, content.x, content.y, theme::ACCENT);
        painter.bold(content.x + icons::HUGE as i32 + 12, content.y + 8, "DuffOS", theme::TEXT);
        let mut y = content.y + icons::HUGE as i32 + 20;
        for (name, value) in self.facts() {
            painter.text(content.x, y, name, theme::TEXT_MUTED);
            painter.text_fitted(content.x + 120, y, &value, content.w - 120, theme::TEXT, font::Weight::Regular);
            y += 26;
        }
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        let (width, height) = self.size;

        painter.fill(Rect::new(0, 0, SIDEBAR, height), theme::CHROME);
        painter.fill(Rect::new(SIDEBAR, 0, 1, height), theme::DIVIDER);
        let pages_focused = self.focused && self.focus == Focus::Pages;
        for page in PAGES {
            let row = self.page_rect(page);
            if page == self.page {
                painter.round(row, theme::RADIUS_CONTROL, theme::SELECTION);
                if pages_focused {
                    painter.stroke(row, theme::RADIUS_CONTROL, theme::ACCENT);
                }
            } else if self.hover == Part::Page(page) {
                painter.round(row, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            painter.icon(page.icon(), icons::SMALL, row.x + 10, row.y + (row.h - icons::SMALL as i32) / 2, theme::TEXT);
            painter.text(row.x + 10 + icons::SMALL as i32 + 10, text_y(row), page.title(), theme::TEXT);
        }

        let left = SIDEBAR + 1 + MARGIN;
        painter.bold(left, 22, self.page.title(), theme::TEXT);
        painter.text_fitted(left, 46, self.page.about(), width - left - MARGIN, theme::TEXT_MUTED, font::Weight::Regular);
        match self.page {
            Page::Display => self.paint_display(&mut painter),
            Page::Desktop => self.paint_desktop(&mut painter),
            Page::Taskbar | Page::Keyboard => {
                for &switch in self.switches() {
                    self.paint_switch(&mut painter, switch);
                }
            }
            Page::Network => {
                let on = |part: Part| match part {
                    Part::Network(control) => Some(control),
                    _ => None,
                };
                let focus = match self.focus {
                    Focus::Network(control) if self.focused => Some(control),
                    _ => None,
                };
                self.network.paint(&mut painter, on(self.hover), on(self.pressed), focus);
            }
            Page::Apps => self.paint_apps(&mut painter),
            Page::About => self.paint_about(&mut painter),
        }
    }

    /// Draws the window again if something changed.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.arrange();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            let yes_no = |flag: bool| if flag { "yes" } else { "no" };
            let name = |size: Option<Size>| size.map_or(String::from("automatic"), |size| format!("{size}"));
            let told = match self.page {
                Page::Display => format!(
                    "Display: screen size {}, now {}, after a restart {}, on row {} of {}, keyboard on {:?}",
                    name(self.settings.screen),
                    name(self.current_size()),
                    name(self.next_size()),
                    name(self.size_of_row(self.cursor)),
                    self.size_rows(),
                    self.focus
                ),
                Page::Desktop => format!(
                    "Desktop: icons {}, colour {}, keyboard on {:?}",
                    yes_no(self.settings.desktop_icons),
                    self.settings.backdrop.name(),
                    self.focus
                ),
                Page::Taskbar => format!(
                    "Taskbar: group windows {}, date {}, keyboard on {:?}",
                    yes_no(self.settings.group_windows),
                    yes_no(self.settings.show_date),
                    self.focus
                ),
                Page::Keyboard => format!(
                    "Keyboard: shortcuts in menus {}, keyboard on {:?}",
                    yes_no(self.settings.shortcut_hints),
                    self.focus
                ),
                Page::Network => {
                    // What a field holds while the keyboard is on it.
                    let typed = match self.focus {
                        Focus::Network(control) if NetworkPage::is_field(control) => {
                            format!(" holding \"{}\"", self.network.text_of(control))
                        }
                        _ => String::new(),
                    };
                    format!("{}, keyboard on {:?}{typed}", self.network.told(), self.focus)
                }
                Page::Apps if self.apps.is_empty() => format!("Apps: nothing is installed, keyboard on {:?}", self.focus),
                Page::Apps => format!(
                    "Apps: {} installed ({}), marked {}, keyboard on {:?}",
                    self.apps.len(),
                    self.apps
                        .iter()
                        .zip(&self.app_sizes)
                        .map(|(program, held)| {
                            let held = held.map_or(String::from("not to be read"), held_words);
                            format!("{} {} in {}, {held}", program.name, program.version, program.folder)
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    self.apps.get(self.app_cursor).map_or("nothing", |program| program.name.as_str()),
                    self.focus
                ),
                Page::About => {
                    let facts = self.facts();
                    // The facts that stay the same from one look to the next.
                    format!("About: {}; screen {}", facts[0].1, facts[4].1)
                }
            };
            if told != self.told {
                test_line!("settings", "{told}");
                self.told = told;
            }
        }
    }

    // --- Changing things ------------------------------------------------------

    /// Changes the settings: every value that `apply` changes is written
    /// to the registry, which puts it to use at once. Says so if a value
    /// could not be kept.
    fn change(&mut self, apply: impl FnOnce(&mut Settings)) {
        let before = stored_settings();
        let mut after = before;
        apply(&mut after);
        let mut failed = None;
        for (key, value) in stored::changes(&before, &after) {
            if let Err(error) = registry::write(key, &value) {
                failed = Some(error);
            }
        }
        self.read_settings();
        if let Some(error) = failed {
            // The registry puts a value to use before it writes it down:
            // where the value is in use, it is the disk that failed.
            let text = if self.settings == after {
                format!(
                    "The setting is in use, but it could not be written to the disk ({}). It will be gone after a restart.",
                    fs::error(error)
                )
            } else {
                format!("The setting could not be changed: {}.", error.message())
            };
            self.tell(Dialog::message("Settings", &text).warning());
        }
    }

    /// Shows a dialog over the window as it is, and returns the number of
    /// the button that was chosen.
    fn tell(&mut self, mut dialog: Dialog) -> usize {
        self.arrange();
        let window = self.window.clone();
        let answer = dialog.run(&window, &mut |canvas| self.paint(canvas));
        self.hover = Part::Nothing;
        self.pressed = Part::Nothing;
        self.scroll.release();
        self.stale = true;
        answer
    }

    fn show_page(&mut self, page: Page) {
        if page != self.page {
            self.page = page;
            self.focus = Focus::Pages;
            self.stale = true;
            self.apps_said.clear();
            self.icons_said.clear();
            if page == Page::Apps {
                self.read_apps();
            }
            if page == Page::Network {
                self.network.enter();
            }
        }
    }

    /// Shows the page with this name, if there is one: what the program
    /// was started with, or was asked for while it ran.
    fn open(&mut self, what: &str) {
        if let Some(page) = PAGES.into_iter().find(|page| page.title().eq_ignore_ascii_case(what.trim())) {
            self.show_page(page);
        }
    }

    // --- The page "Network" -----------------------------------------------------

    /// Asks the DHCP server anew. The window says so before the wait for
    /// the answer begins, which can take seconds.
    fn renew(&mut self) {
        self.network.say_asking();
        self.stale = true;
        self.refresh();
        self.network.renew();
        self.stale = true;
    }

    /// What the space bar, Enter or a click does to something on the page.
    fn network_act(&mut self, control: Control) {
        match control {
            Control::Renew => self.renew(),
            Control::Automatic => self.network.flip_automatic(),
            Control::Address | Control::Mask | Control::Gateway | Control::Dns | Control::Apply => self.network.apply(),
            Control::Name | Control::SetName => self.network.set_name(),
            Control::Time => self.network.flip_time(),
        }
        // What the keyboard was on may be gone: the fields of an address
        // by hand, or the button that renews.
        if !self.stops().contains(&self.focus) {
            self.focus = Focus::Network(Control::Automatic);
        }
        self.stale = true;
    }

    fn network_key(&mut self, control: Control, key: KeyEvent) {
        let field = NetworkPage::is_field(control);
        match key.key {
            Key::Enter => self.network_act(control),
            Key::Character(' ') if !field => self.network_act(control),
            // Up, Down and Escape are not for a field of one line.
            Key::Up | Key::Down | Key::Escape => {}
            _ if field => {
                self.network.key(control, &key);
                self.stale = true;
            }
            _ => {}
        }
    }

    /// The page shows things that change by themselves: looks at them.
    fn tick(&mut self) {
        match self.page {
            Page::Network => self.stale |= self.network.read(),
            _ => self.stale = true,
        }
    }

    /// Takes the program that is marked off the system, if the user says
    /// so once more.
    fn uninstall(&mut self) {
        let Some(program) = self.apps.get(self.app_cursor).cloned() else {
            return;
        };
        let Installed { name, version, folder, .. } = &program;
        self.apps_said.clear();
        let mut question = format!(
            "Take {name} {version} off the system? Its folder {folder} is removed with everything in it, and so is what \
             the program has kept in the registry."
        );
        // The shortcuts to it on the desktop would lead nowhere.
        let leads_to_it = |held: &Shortcut| matches!(&held.points, Points::Program(id) if *id == program.id);
        let shortcuts = shortcut::those_in(&mut Disk, standard::FOLDER).unwrap_or_default();
        match shortcuts.iter().filter(|(_, held)| leads_to_it(held)).count() {
            0 => {}
            1 => question.push_str(" Its shortcut on the desktop goes too."),
            _ => question.push_str(" Its shortcuts on the desktop go too."),
        }
        if self.tell(Dialog::confirm("Uninstall", &question, &["Uninstall", "Cancel"])) != 0 {
            return;
        }
        match packages::uninstall(&program.id) {
            Ok(removed) => {
                let _ = system::write_log(LogLevel::Ok, &format!("Uninstalled {name} {version} ({folder})"));
                test_line!("settings", "uninstalled {} {}", program.id, version);
                let gone = shortcut::remove_those_to(&mut Disk, standard::FOLDER, &program.id);
                if !gone.is_empty() {
                    let _ = system::write_log(LogLevel::Ok, &format!("Took {name} off the desktop ({})", gone.join(", ")));
                    test_line!("settings", "took off the desktop: {}", gone.join(", "));
                }
                if let Some(left) = removed.left {
                    let _ = system::write_log(
                        LogLevel::Warn,
                        &format!("Settings — files of {name} could not be removed yet ({left}); the next start removes them"),
                    );
                    let text = format!(
                        "{name} was taken off the system. Some of its files could not be removed yet ({left}); the system \
                         removes them when it starts next."
                    );
                    self.tell(Dialog::message("Uninstall", &text).warning());
                }
            }
            Err(error) => {
                let _ = system::write_log(LogLevel::Warn, &format!("Settings — {name} was not uninstalled: {error}"));
                test_line!("settings", "could not uninstall {}: {error}", program.id);
                self.tell(Dialog::message("Uninstall", &format!("{name} could not be taken off the system: {error}.")).warning());
            }
        }
        self.read_apps();
    }

    /// Puts a shortcut to the program that is marked on the desktop.
    fn put_on_desktop(&mut self) {
        let Some(program) = self.apps.get(self.app_cursor).cloned() else {
            return;
        };
        self.stale = true;
        match shortcut::place(&mut Disk, standard::FOLDER, &program.name, &Shortcut::to_program(&program.id)) {
            Ok(link) => {
                test_line!("settings", "put {} on the desktop as {link}", program.id);
                self.apps_said = several::shortcut_made(&program.name, shortcut::label(&link));
            }
            Err(error) => {
                let words = several::no_shortcut(&program.name, widgets::explain(error));
                test_line!("settings", "could not put {} on the desktop: {}", program.id, widgets::explain(error));
                self.tell(Dialog::message(&words.title, &words.text).warning());
            }
        }
    }

    /// Puts back the icons of a new desktop that are gone from this one.
    fn put_back(&mut self) {
        self.stale = true;
        match standard::put_back(&mut Disk) {
            Ok(written) if written.is_empty() => {
                test_line!("settings", "no standard icon is missing");
                self.icons_said = String::from("None of the seven is missing.");
            }
            Ok(written) => {
                let labels: Vec<&str> = written.iter().map(|link| shortcut::label(link)).collect();
                let listed = labels.join(", ");
                let (count, were) = match labels.len() {
                    1 => (String::from("1 standard icon"), "was"),
                    more => (format!("{more} standard icons"), "were"),
                };
                let _ = system::write_log(LogLevel::Ok, &format!("Put {count} back on the desktop ({listed})"));
                test_line!("settings", "put back on the desktop: {}", written.join(", "));
                // The line has room for three names; more are counted.
                self.icons_said = match labels.len() {
                    1..=3 => format!("Put back: {listed}."),
                    _ => format!("{count} {were} put back."),
                };
            }
            Err(error) => {
                let why = widgets::explain(error);
                test_line!("settings", "could not put the standard icons back: {why}");
                let text = format!("The standard icons could not be put back. {why}");
                self.tell(Dialog::message("Desktop", &text).warning());
            }
        }
    }

    fn choose_size(&mut self, row: usize) {
        if row >= self.size_rows() {
            return;
        }
        self.cursor = row;
        self.show_cursor();
        let size = self.size_of_row(row);
        self.change(|settings| settings.screen = size);
    }

    fn flip(&mut self, switch: Switch) {
        let on = !switch.is_on(&self.settings);
        self.change(|settings| switch.set(settings, on));
    }

    fn restart(&mut self) {
        if self.restart_pending() {
            // The programs are told to end, as with "Restart" of the Menu;
            // this one hears of it like the others.
            let _ = system::restart();
        }
    }

    // --- Keyboard and mouse ---------------------------------------------------

    fn step_focus(&mut self, forward: bool) {
        let stops = self.stops();
        let at = stops.iter().position(|stop| *stop == self.focus).unwrap_or(0);
        let next = if forward { (at + 1) % stops.len() } else { (at + stops.len() - 1) % stops.len() };
        self.focus = stops[next];
        // A field the keyboard comes to has its text selected: typing
        // replaces it.
        if let Focus::Network(control) = self.focus {
            self.network.set_focus(Some(control), true);
        }
        self.stale = true;
    }

    fn key(&mut self, key: KeyEvent) {
        let activate = matches!(key.key, Key::Enter | Key::Character(' '));
        match (self.focus, key.key) {
            (_, Key::Tab) => self.step_focus(!key.modifiers.shift),
            (Focus::Network(control), _) => self.network_key(control, key),
            (Focus::Pages, Key::Up | Key::Down) => {
                let at = PAGES.iter().position(|page| *page == self.page).unwrap_or(0);
                let next = if key.key == Key::Down { (at + 1).min(PAGES.len() - 1) } else { at.saturating_sub(1) };
                self.show_page(PAGES[next]);
            }
            (Focus::Sizes, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End) => {
                let last = self.size_rows() - 1;
                let page = self.visible_rows();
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
                self.show_cursor();
                self.stale = true;
            }
            (Focus::Sizes, _) if activate => self.choose_size(self.cursor),
            (Focus::Restart, _) if activate => self.restart(),
            (Focus::Apps, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End) => {
                let last = self.apps.len().saturating_sub(1);
                let page = self.visible_apps();
                self.app_cursor = match key.key {
                    Key::Up => self.app_cursor.saturating_sub(1),
                    Key::Down => (self.app_cursor + 1).min(last),
                    Key::PageUp => self.app_cursor.saturating_sub(page),
                    Key::PageDown => (self.app_cursor + page).min(last),
                    Key::Home => 0,
                    _ => last,
                };
                self.apps_said.clear();
                self.stale = true;
            }
            (Focus::Apps, Key::Delete) => self.uninstall(),
            (Focus::Apps | Focus::Uninstall, _) if activate => self.uninstall(),
            (Focus::OnDesktop, _) if activate => self.put_on_desktop(),
            (Focus::PutBack, _) if activate => self.put_back(),
            (Focus::Switch(switch), _) if activate => self.flip(switch),
            (Focus::Colours, Key::Left | Key::Right) => {
                let all = Backdrop::ALL;
                let at = all.iter().position(|other| *other == self.settings.backdrop).unwrap_or(0);
                let next = if key.key == Key::Right { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) };
                self.change(|settings| settings.backdrop = all[next]);
            }
            _ => {}
        }
    }

    fn scroll_to(&mut self, top: usize) {
        let last = self.size_rows().saturating_sub(self.visible_rows());
        let top = top.min(last);
        if top != self.top {
            self.top = top;
            self.stale = true;
        }
    }

    fn mouse_down(&mut self, x: i32, y: i32, clicks: u8, shift: bool) {
        let part = self.part_at(x, y);
        self.pressed = part;
        self.stale = true;
        match part {
            Part::Network(control) => {
                self.focus = Focus::Network(control);
                match control {
                    // A switch turns when the button goes down, like the
                    // switches of the other pages.
                    Control::Automatic | Control::Time => self.network_act(control),
                    _ if NetworkPage::is_field(control) => {
                        self.network.set_focus(Some(control), false);
                        self.network.press(control, x, clicks, shift);
                    }
                    // A button acts when it is let go.
                    _ => {}
                }
            }
            Part::Page(page) => {
                self.show_page(page);
                self.focus = Focus::Pages;
            }
            Part::Size(row) => {
                self.focus = Focus::Sizes;
                self.choose_size(row);
            }
            Part::Scroll => {
                if let Some(top) = self.scroll.press(x, y) {
                    self.scroll_to(top);
                }
            }
            Part::Restart => {
                if self.restart_pending() {
                    self.focus = Focus::Restart;
                }
            }
            Part::Switch(switch) => {
                self.focus = Focus::Switch(switch);
                self.flip(switch);
            }
            Part::Colour(backdrop) => {
                self.focus = Focus::Colours;
                self.change(|settings| settings.backdrop = backdrop);
            }
            Part::App(row) => {
                self.focus = Focus::Apps;
                self.app_cursor = row;
                self.apps_said.clear();
            }
            Part::Uninstall => {
                if !self.apps.is_empty() {
                    self.focus = Focus::Uninstall;
                }
            }
            Part::OnDesktop => {
                if !self.apps.is_empty() {
                    self.focus = Focus::OnDesktop;
                }
            }
            Part::PutBack => self.focus = Focus::PutBack,
            Part::Nothing => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        if self.page == Page::Network && self.network.drag(x) {
            self.stale = true;
            return;
        }
        if self.scroll.dragging() {
            if let Some(top) = self.scroll.drag(x, y) {
                self.scroll_to(top);
            }
            return;
        }
        let part = self.part_at(x, y);
        if part != self.hover {
            self.hover = part;
            self.stale = true;
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        let pressed = core::mem::replace(&mut self.pressed, Part::Nothing);
        self.scroll.release();
        self.network.release();
        self.stale = true;
        if let Part::Network(control @ (Control::Renew | Control::Apply | Control::SetName)) = pressed
            && self.part_at(x, y) == pressed
        {
            self.network_act(control);
        }
        if pressed == Part::Restart && self.part_at(x, y) == Part::Restart {
            self.restart();
        }
        if pressed == Part::Uninstall && self.part_at(x, y) == Part::Uninstall {
            self.uninstall();
        }
        if pressed == Part::OnDesktop && self.part_at(x, y) == Part::OnDesktop {
            self.put_on_desktop();
        }
        if pressed == Part::PutBack && self.part_at(x, y) == Part::PutBack {
            self.put_back();
        }
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return Flow::End,
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                // What was set elsewhere in the meantime, if anything, and
                // what was installed.
                self.read_settings();
                self.read_apps();
                self.network.read();
            }
            // Settings was asked for again, with a page to show.
            WindowEvent::Again => {
                if let Some(what) = self.window.asked() {
                    self.open(&what);
                }
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => self.mouse_down(x, y, clicks, modifiers.shift),
            WindowEvent::MouseDown { .. } => {}
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => self.mouse_up(x, y),
            WindowEvent::MouseUp { .. } => {}
            WindowEvent::MouseLeave => {
                if self.hover != Part::Nothing {
                    self.hover = Part::Nothing;
                    self.stale = true;
                }
            }
            WindowEvent::Wheel { x, y, delta } => {
                if self.page == Page::Display && self.sizes_rect().contains(x, y) {
                    self.scroll_to(self.top.saturating_add_signed(delta as isize * WHEEL_ROWS));
                }
                if self.page == Page::Apps && self.apps_rect().contains(x, y) {
                    let last = self.apps.len().saturating_sub(1);
                    self.app_cursor = self.app_cursor.saturating_add_signed(delta as isize * WHEEL_ROWS).min(last);
                    self.apps_said.clear();
                    self.stale = true;
                }
            }
            WindowEvent::Menu(_) => {}
            // Nothing that is carried is taken here: the system shows that
            // by itself, as long as the window says nothing else.
            WindowEvent::DragOver { .. } | WindowEvent::DragLeave | WindowEvent::Drop { .. } | WindowEvent::DragEnd { .. } => {}
        }
        Flow::Go
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed.
fn run(window: Rc<Window>) {
    let mut settings = SettingsWindow::new(window);
    // The page the program was started for, if it was started for one.
    if let Some(what) = env::arguments().next() {
        settings.open(what);
    }
    loop {
        settings.refresh();
        // Two pages show things that change by themselves.
        let event = match settings.page {
            Page::About => settings.window.next_event_timeout(ABOUT_REFRESH_MS),
            Page::Network => settings.window.next_event_timeout(NETWORK_REFRESH_MS),
            _ => Some(settings.window.next_event()),
        };
        let Some(mut event) = event else {
            settings.tick();
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if settings.handle(event) == Flow::End {
                return;
            }
            match settings.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}

/// Where the program begins: with its window.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("Settings shows itself in a window, and the system has given it none.");
        return 1;
    };
    run(window);
    0
}
