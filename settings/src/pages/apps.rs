//! The page "Apps" of Settings: the programs that the Installer has put on
//! the system from packages, each with its version and with what it holds
//! on the volume.
//!
//! The page takes a program off again: out of the Menu, off the volume and
//! out of the registry. How that is done is in `duffos_pack::install`, the
//! same code the Installer installs with. The other button puts a shortcut
//! to the program on the desktop.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_desk::shortcut::{self, Points, Shortcut};
use duffos_desk::standard;
use duffos_explorer::several;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look};
use duffos_sdk::lang::{Name, Plain, locale, said, shown, t, tf, tr, tr_name};
use duffos_sdk::packages::{self, Installed, Kept};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::{Error, rights, test_line};
use files::{Disk, installed};

use crate::page::{self, Page, Press, activates};

/// The picture of the page: four squares, in lines of the colour of the
/// text like the pictures of the other pages. It is a drawing of this
/// program's own: the picture the system has for programs is a coloured
/// one.
const ICON: &str =
    "tint outline 6 6 22 22 5 5, outline 36 6 22 22 5 5, outline 6 36 22 22 5 5, outline 36 36 22 22 5 5";
/// Height of a row in the list of installed programs.
const APP_ROW: i32 = theme::ROW_HEIGHT;
/// Width of the column of sizes in that list.
const APP_SIZE: i32 = 9 * font::CELL_W as i32;
/// The button that puts the marked program on the desktop.
const ON_DESKTOP: &str = t!("Put on the desktop");
/// The button that takes it off the system.
const UNINSTALL: &str = t!("Uninstall");

/// A size in the language in use: "72 KB".
fn size_shown(bytes: u64) -> String {
    match bytes {
        0..1024 => tf!("{count} bytes", count = bytes),
        1024..0x10_0000 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{} MB", locale().decimal(bytes / 0x10_0000 * 10 + bytes % 0x10_0000 * 10 / 0x10_0000)),
    }
}

/// What a program holds on the volume, in the language in use: "2 files,
/// 72 KB".
fn held_shown((files, bytes): (usize, u64)) -> String {
    match files {
        1 => tf!("1 file, {size}", size = size_shown(bytes)),
        _ => tf!("{count} files, {size}", count = files, size = size_shown(bytes)),
    }
}

/// A size as the automated tests are told it: "72 KB".
fn size_words(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..0x10_0000 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{}.{} MB", bytes / 0x10_0000, bytes % 0x10_0000 * 10 / 0x10_0000),
    }
}

/// What a program holds on the volume, as the automated tests are told it:
/// "2 files, 72 KB".
fn held_words((files, bytes): (usize, u64)) -> String {
    format!("{files} {}, {}", if files == 1 { "file" } else { "files" }, size_words(bytes))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The list of installed programs.
    Apps,
    /// A row of it, under the pointer.
    App(usize),
    Uninstall,
    /// The button that puts the marked program on the desktop.
    OnDesktop,
}

type Place<'a> = page::Place<'a, Part>;

pub struct Apps {
    /// The programs that were installed from packages, in the order of
    /// their names.
    apps: Vec<Installed>,
    /// What each of them holds on the volume: its files and their bytes.
    /// Nothing for a program whose folder cannot be read.
    sizes: Vec<Option<(usize, u64)>>,
    /// The row of the list that is marked.
    cursor: usize,
    /// The first row of the list that shows.
    top: usize,
    /// What was last done for the marked program, in a sentence: it stands
    /// in place of the line about the program until another is marked.
    said: String,
}

impl Apps {
    /// Reads again which programs are installed: the Installer may have
    /// run since.
    fn read_apps(&mut self) {
        self.apps = packages::installed();
        self.sizes = self.apps.iter().map(packages::size_of).collect();
        self.cursor = self.cursor.min(self.apps.len().saturating_sub(1));
    }

    // --- Layout -------------------------------------------------------------

    /// The list of installed programs, with its line around it.
    fn list_rect(area: Rect) -> Rect {
        // Below it: a line about the program that is marked, and the
        // button that takes it off.
        let below = 20 + 12 + theme::CONTROL_HEIGHT + 12;
        Rect::new(area.x, area.y, area.w, (area.h - below).max(APP_ROW + 2))
    }

    /// Rows of the list that fit.
    fn visible_rows(area: Rect) -> usize {
        ((Self::list_rect(area).h - 2) / APP_ROW).max(1) as usize
    }

    fn row_rect(&self, area: Rect, row: usize) -> Rect {
        let list = Self::list_rect(area);
        Rect::new(list.x + 1, list.y + 1 + (row as i32 - self.top as i32) * APP_ROW, list.w - 2, APP_ROW)
    }

    fn uninstall_rect(area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width(tr(UNINSTALL)),
            theme::CONTROL_HEIGHT,
        )
    }

    /// The button that puts the marked program on the desktop, beside the
    /// one that takes it off.
    fn on_desktop_rect(area: Rect) -> Rect {
        let uninstall = Self::uninstall_rect(area);
        Rect::new(uninstall.right() + 10, uninstall.y, widgets::button_width(tr(ON_DESKTOP)), theme::CONTROL_HEIGHT)
    }

    // --- What can be done -----------------------------------------------------

    /// Takes the program that is marked off the system, if the user says
    /// so once more.
    fn uninstall(&mut self, place: &mut Place<'_>) {
        let Some(program) = self.apps.get(self.cursor).cloned() else {
            return;
        };
        let Installed { name, version, folder, .. } = &program;
        // As the Menu calls it; the log has the English name.
        let called = tr_name(name);
        self.said.clear();
        let mut question = tf!(
            "Take {name} {version} off the system? Its folder {folder} is removed with everything in it, and so is what the program has kept in the registry.",
            name = called,
            version = version,
            folder = folder
        );
        // The shortcuts to it on the desktop would lead nowhere.
        let leads_to_it = |held: &Shortcut| matches!(&held.points, Points::Program(id) if *id == program.id);
        let shortcuts = shortcut::those_in(&mut Disk, standard::FOLDER).unwrap_or_default();
        match shortcuts.iter().filter(|(_, held)| leads_to_it(held)).count() {
            0 => {}
            1 => {
                question.push(' ');
                question.push_str(tr("Its shortcut on the desktop goes too."));
            }
            _ => {
                question.push(' ');
                question.push_str(tr("Its shortcuts on the desktop go too."));
            }
        }
        // What does not work any more without it. Of many some are counted and not named, for
        // the buttons below the question have to stay in the window.
        let others = packages::needed_by(&program.id);
        let others: Vec<&str> = others.iter().map(|name| tr_name(name)).collect();
        if !others.is_empty() {
            question.push(' ');
            question.push_str(&tf!("It is needed by {programs}.", programs = several::listed(&others)));
        }
        let kept = packages::kept_by(&program.id);
        if let Some((folder, ..)) = &kept {
            question.push(' ');
            question.push_str(&tf!("What it has saved in {folder} stays, unless you say so here.", folder = folder));
        }
        let mut dialog = Dialog::confirm(tr(UNINSTALL), &question, &[tr(UNINSTALL), tr("Cancel")]);
        if let Some((_, files, bytes)) = kept {
            let words = tf!("Delete its files as well ({files})", files = held_shown((files, bytes)));
            dialog = dialog.tick(&words, false);
        }
        if place.run(self, &mut dialog) != 0 {
            return;
        }
        let kept = if dialog.ticked() { Kept::Delete } else { Kept::Stay };
        // The page as it is without the dialog, should there be a question now.
        place.draw(self);
        // Its folder and the line in the Menu are everybody's.
        let wish = said!("Uninstall {name} {version}", name = Name(name), version = Plain(version));
        if let Err(Error::Cancelled) = rights::as_administrator(&wish) {
            test_line!("settings", "left {} alone: no administrator has allowed it", program.id);
            return;
        }
        match installed::take_off(&program, kept, "Settings") {
            Ok(gone) => {
                test_line!("settings", "uninstalled {} {}", program.id, version);
                if !gone.shortcuts.is_empty() {
                    test_line!("settings", "took off the desktop: {}", gone.shortcuts.join(", "));
                }
                if let Some(why) = gone.kept {
                    let text = tf!(
                        "{name} was taken off the system. What it has saved could not all be deleted: {error}.",
                        name = called,
                        error = shown(&why)
                    );
                    place.tell(self, Dialog::message(tr(UNINSTALL), &text).warning());
                }
                if let Some(left) = gone.left {
                    let text = tf!(
                        "{name} was taken off the system. Some of its files could not be removed yet ({left}); the system removes them when it starts next.",
                        name = called,
                        left = shown(&left)
                    );
                    place.tell(self, Dialog::message(tr(UNINSTALL), &text).warning());
                }
            }
            Err(error) => {
                test_line!("settings", "could not uninstall {}: {error}", program.id);
                let text = tf!("{name} could not be taken off the system: {error}.", name = called, error = shown(&error));
                place.tell(self, Dialog::message(tr(UNINSTALL), &text).warning());
            }
        }
        self.read(place);
    }

    /// Puts a shortcut to the program that is marked on the desktop.
    fn put_on_desktop(&mut self, place: &mut Place<'_>) {
        let Some(program) = self.apps.get(self.cursor).cloned() else {
            return;
        };
        place.redraw();
        match shortcut::place(&mut Disk, standard::FOLDER, &program.name, &Shortcut::to_program(&program.id)) {
            Ok(link) => {
                test_line!("settings", "put {} on the desktop as {link}", program.id);
                let label = shortcut::shown_label(shortcut::label(&link), &program.name);
                self.said = several::shortcut_made(tr_name(&program.name), &label);
            }
            Err(error) => {
                let words = several::no_shortcut(tr_name(&program.name), widgets::explain(error));
                test_line!(
                    "settings",
                    "could not put {} on the desktop: {}",
                    program.id,
                    widgets::explain_in_english(error)
                );
                place.tell(self, Dialog::message(&words.title, &words.text).warning());
            }
        }
    }
}

impl Page for Apps {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        let mut this = Self {
            apps: Vec::new(),
            sizes: Vec::new(),
            cursor: 0,
            top: 0,
            said: String::new(),
        };
        this.read_apps();
        this
    }

    fn title(&self) -> &'static str {
        t!("Apps")
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Package)
    }

    fn about(&self) -> &'static str {
        t!("The programs that were installed from packages.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.said.clear();
        self.read(place);
    }

    fn read(&mut self, place: &mut Place<'_>) {
        self.read_apps();
        if self.apps.is_empty() && matches!(place.focus(), Some(Part::Uninstall | Part::OnDesktop)) {
            place.focus_on(Part::Apps);
        }
        place.redraw();
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let mut stops = vec![Part::Apps];
        if !self.apps.is_empty() {
            stops.push(Part::Uninstall);
            stops.push(Part::OnDesktop);
        }
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let area = place.area();
        let list = Self::list_rect(area).inset(1);
        if list.contains(x, y) {
            let row = self.top + ((y - list.y) / APP_ROW) as usize;
            if row < self.apps.len() {
                return Some(Part::App(row));
            }
        }
        if Self::uninstall_rect(area).contains(x, y) {
            return Some(Part::Uninstall);
        }
        Self::on_desktop_rect(area).contains(x, y).then_some(Part::OnDesktop)
    }

    /// Brings the list to where its marked row shows.
    fn arrange(&mut self, place: &mut Place<'_>) {
        let visible = Self::visible_rows(place.area());
        self.top = self.top.min(self.apps.len().saturating_sub(visible));
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + visible {
            self.top = self.cursor + 1 - visible;
        }
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let content = place.area();
        let list = Self::list_rect(content);
        let focused = place.keyboard_on() == Some(Part::Apps);
        painter.panel(list, theme::RADIUS_CONTROL, theme::SURFACE, if focused { theme::ACCENT_MARK } else { theme::BORDER });
        if self.apps.is_empty() {
            let room = list.w - 24;
            let muted = theme::TEXT_MUTED;
            painter.text_fitted(list.x + 12, list.y + 12, tr("No program was installed from a package."), room, muted, font::Weight::Regular);
            painter.text_fitted(list.x + 12, list.y + 32, tr("Open a package (a .duff file) to install one."), room, muted, font::Weight::Regular);
        }
        for row in self.top..(self.top + Self::visible_rows(content)).min(self.apps.len()) {
            let area = self.row_rect(content, row);
            let highlight = area.inset(2);
            if row == self.cursor {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if place.is_over(Part::App(row)) {
                painter.round(highlight, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let program = &self.apps[row];
            painter.icon(Icon::Package, icons::SMALL, area.x + 8, area.y + (area.h - icons::SMALL as i32) / 2, theme::TEXT);
            let size = self.sizes.get(row).copied().flatten().map_or(String::new(), |(_, bytes)| size_shown(bytes));
            painter.text(area.right() - 10 - font::text_width(&size), text_y(area), &size, theme::TEXT_MUTED);
            let version = tf!("version {version}", version = program.version);
            let version_x = area.right() - 10 - APP_SIZE - font::text_width(&version);
            let x = area.x + 8 + icons::SMALL as i32 + 8;
            painter.text_fitted(x, text_y(area), tr_name(&program.name), version_x - 12 - x, theme::TEXT, font::Weight::Bold);
            painter.text(version_x, text_y(area), &version, theme::TEXT_MUTED);
        }

        let about = match self.apps.get(self.cursor) {
            Some(_) if !self.said.is_empty() => self.said.clone(),
            Some(program) => match self.sizes.get(self.cursor).copied().flatten() {
                Some(held) => tf!(
                    "{name} {version} is in {folder}: {held}.",
                    name = tr_name(&program.name),
                    version = program.version,
                    folder = program.folder,
                    held = held_shown(held)
                ),
                None => tf!(
                    "{name} {version} is in {folder}.",
                    name = tr_name(&program.name),
                    version = program.version,
                    folder = program.folder
                ),
            },
            None => String::from(tr("The system's own programs are not listed here.")),
        };
        painter.text_fitted(list.x, list.bottom() + 12, &about, list.w, theme::TEXT_MUTED, font::Weight::Regular);
        let touch = |part: Part| place.touch(part).disabled(self.apps.is_empty());
        widgets::button(painter, Self::uninstall_rect(content), tr(UNINSTALL), Look::Plain, touch(Part::Uninstall));
        widgets::button(painter, Self::on_desktop_rect(content), tr(ON_DESKTOP), Look::Plain, touch(Part::OnDesktop));
    }

    fn told(&self, place: &Place<'_>) -> String {
        let keyboard = place.keyboard_told();
        if self.apps.is_empty() {
            return format!("Apps: nothing is installed, keyboard on {keyboard}");
        }
        format!(
            "Apps: {} installed ({}), marked {}, keyboard on {keyboard}",
            self.apps.len(),
            self.apps
                .iter()
                .zip(&self.sizes)
                .map(|(program, held)| {
                    let held = held.map_or(String::from("not to be read"), held_words);
                    format!("{} {} in {}, {held}", program.name, program.version, program.folder)
                })
                .collect::<Vec<_>>()
                .join(", "),
            self.apps.get(self.cursor).map_or("nothing", |program| program.name.as_str()),
        )
    }

    fn is_button(&self, part: Part) -> bool {
        matches!(part, Part::Uninstall | Part::OnDesktop)
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Apps | Part::Uninstall => self.uninstall(place),
            Part::OnDesktop => self.put_on_desktop(place),
            Part::App(_) => {}
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match (part, key.key) {
            (Part::Apps, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End) => {
                let last = self.apps.len().saturating_sub(1);
                let page = Self::visible_rows(place.area());
                self.cursor = match key.key {
                    Key::Up => self.cursor.saturating_sub(1),
                    Key::Down => (self.cursor + 1).min(last),
                    Key::PageUp => self.cursor.saturating_sub(page),
                    Key::PageDown => (self.cursor + page).min(last),
                    Key::Home => 0,
                    _ => last,
                };
                self.said.clear();
                place.redraw();
            }
            (Part::Apps, Key::Delete) => self.uninstall(place),
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        match part {
            Part::App(row) => {
                place.focus_on(Part::Apps);
                self.cursor = row;
                self.said.clear();
            }
            Part::Uninstall | Part::OnDesktop => {
                if !self.apps.is_empty() {
                    place.focus_on(part);
                }
            }
            Part::Apps => {}
        }
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        if Self::list_rect(place.area()).contains(x, y) {
            let last = self.apps.len().saturating_sub(1);
            self.cursor = self.cursor.saturating_add_signed(rows).min(last);
            self.said.clear();
            place.redraw();
        }
    }
}
