//! The pages: where each thing on them is, and how they are drawn. The same places say what
//! the mouse is on.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_backup::{Scope, Step, extras};
use duffos_explorer::words as sizes;
use duffos_fs::path;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::{text, theme};
use duffos_sdk::gui::widgets::{self, Look, Touch, way_to};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::{files, test_line};

use crate::acts::{Doing, how_often};
use crate::browse::Line;
use crate::place::State;
use crate::words;
use crate::{App, ICON, Page, Stop};

/// Blank space around what a page shows.
const INSET: i32 = 2 * theme::PADDING;
/// Where a page begins below its heading.
const TOP: i32 = INSET + icons::HUGE as i32 + 16;
/// Height of a line of text that belongs together with the next one.
const LINE: i32 = CELL_H as i32 + 2;
/// Height of a line of a list, and of one with something that can be chosen.
const ROW: i32 = 24;
const FIELD: i32 = theme::CONTROL_HEIGHT;
/// Blank space between two of them, and inside of one.
const NEAR: i32 = 8;
/// How many lines there are for what is said above the buttons.
const WORDS_LINES: i32 = 2;
/// Width of the columns with a size and with a time.
const SIZE: i32 = 80;
const TIME: i32 = 18 * CELL_W as i32;

/// Where the parts of a page are.
struct Places {
    /// The lines with what can be chosen.
    fields: Vec<(Stop, Rect)>,
    /// The line above the list.
    title: Rect,
    list: Rect,
    words: Rect,
}

/// The top of a page: the picture of the program, the heading, and a line about it.
fn heading(painter: &mut Painter<'_, '_>, bounds: Rect, heading: &str, about: &str) {
    painter.icon(icon(), icons::HUGE, INSET, INSET, theme::TEXT);
    let x = INSET + icons::HUGE as i32 + theme::PADDING + 4;
    let room = bounds.w - x - INSET;
    painter.text_fitted(x, INSET, heading, room, theme::TEXT, Weight::Bold);
    painter.text_fitted(x, INSET + CELL_H as i32 + 4, about, room, theme::TEXT_MUTED, Weight::Regular);
}

/// Lines of text, as many as there is room for; if there are more, the last one ends in dots.
fn paragraph(painter: &mut Painter<'_, '_>, area: Rect, text: &str, color: Color) {
    let columns = (area.w / CELL_W as i32).max(1) as usize;
    let mut lines = widgets::wrap(text, columns);
    let room = (area.h / LINE).max(1) as usize;
    if lines.len() > room {
        // It is cut where it is drawn.
        let rest = lines.split_off(room - 1).join(" ");
        lines.push(rest);
    }
    for (index, line) in lines.iter().enumerate() {
        painter.text_fitted(area.x, area.y + index as i32 * LINE, line, area.w, color, Weight::Regular);
    }
}

/// The picture of the program.
fn icon() -> Icon {
    Icon::from_description(ICON).unwrap_or(Icon::Disk)
}

impl App {
    pub fn bounds(&self) -> Rect {
        let (width, height) = self.window.size();
        Rect::new(0, 0, width as i32, height as i32)
    }

    // --- Where things are ----------------------------------------------------------

    /// The top of the buttons at the lower right.
    fn buttons_top(bounds: Rect) -> i32 {
        bounds.bottom() - INSET + 6 - theme::CONTROL_HEIGHT
    }

    fn places(&self, bounds: Rect) -> Places {
        let bottom = Self::buttons_top(bounds) - 12;
        let content = Rect::new(INSET, TOP, bounds.w - 2 * INSET, bottom - TOP);
        let words = Rect::new(content.x, bottom - WORDS_LINES * LINE, content.w, WORDS_LINES * LINE);
        let mut y = content.y;
        let mut fields = Vec::new();
        if self.page == Page::Main {
            let all = [Stop::Whose, Stop::Target, Stop::Every, Stop::Folders];
            let label = all.iter().map(|stop| font::text_width(label_of(*stop))).max().unwrap_or(0) + 16;
            for stop in all.into_iter().filter(|stop| *stop != Stop::Whose || self.has_users()) {
                fields.push((stop, Rect::new(content.x + label, y, (content.w - label).min(400), FIELD)));
                y += FIELD + NEAR;
            }
            y += 2;
        }
        let title = Rect::new(content.x, y, content.w, if self.page == Page::Browse { FIELD } else { LINE });
        let top = title.bottom() + 6;
        let list = Rect::new(content.x, top, content.w, (words.y - 10 - top).max(ROW + 2));
        Places { fields, title, list, words }
    }

    pub fn lines_in_view(&self) -> usize {
        ((self.places(self.bounds()).list.h - 2) / ROW).max(1) as usize
    }

    /// Where a line of the list is, whether it is in view or not.
    pub fn row_rect(&self, bounds: Rect, place: usize) -> Rect {
        let list = self.places(bounds).list;
        let width = list.w - 2 - if self.bar.needed() { theme::SCROLLBAR + 2 } else { 0 };
        Rect::new(list.x + 1, list.y + 1 + (place as i32 - self.above as i32) * ROW, width, ROW)
    }

    /// How many lines the list of the page has.
    pub fn lines(&self) -> usize {
        match self.page {
            Page::Main => self.found.backups.len(),
            Page::Folders => self.folders.len(),
            Page::Browse => self.browse.as_ref().map_or(0, |browse| browse.lines.len()),
            Page::Working => 0,
        }
    }

    /// The marked line of a backup that is looked at.
    pub fn line(&self) -> Option<&Line> {
        self.browse.as_ref().filter(|_| self.page == Page::Browse)?.lines.get(self.mark)
    }

    fn button_rects(&self, bounds: Rect) -> Vec<Rect> {
        let buttons = self.buttons();
        let labels: Vec<&str> = buttons.iter().map(|(_, label, _)| *label).collect();
        widgets::button_rects(&labels, bounds.right() - 14, Self::buttons_top(bounds))
    }

    /// What can have the keyboard, in the order in which Tab goes through it, and where it is.
    pub fn stops(&self, bounds: Rect) -> Vec<(Stop, Rect)> {
        let places = self.places(bounds);
        let mut stops = Vec::new();
        if self.page == Page::Main {
            // For everybody there is nothing to choose but the disk.
            let is_free = self.here.scope != Scope::Everybody;
            stops.extend(places.fields.into_iter().filter(|(stop, _)| is_free || matches!(stop, Stop::Whose | Stop::Target)));
        }
        if self.browse.as_ref().is_some_and(|browse| self.page == Page::Browse && browse.folder != path::ROOT) {
            stops.push((Stop::Up, up_rect(places.title)));
        }
        if self.lines() > 0 {
            stops.push((Stop::List, places.list));
        }
        for (index, (rect, (_, _, can))) in self.button_rects(bounds).into_iter().zip(self.buttons()).enumerate() {
            if can {
                stops.push((Stop::Button(index), rect));
            }
        }
        stops
    }

    /// What a point of the window is on, and for the list which line of it.
    pub fn at(&self, x: i32, y: i32) -> Option<(Stop, usize)> {
        let bounds = self.bounds();
        let (stop, rect) = self.stops(bounds).into_iter().find(|(_, rect)| rect.contains(x, y))?;
        if stop != Stop::List {
            return Some((stop, 0));
        }
        let row = ((y - rect.y - 1).max(0) / ROW) as usize;
        let place = self.above + row;
        (row < self.lines_in_view() && place < self.lines() && !self.bar.contains(x, y)).then_some((stop, place))
    }

    /// The marked line is in view.
    pub fn keep_in_view(&mut self) {
        let (lines, in_view) = (self.lines(), self.lines_in_view());
        self.mark = self.mark.min(lines.saturating_sub(1));
        self.above = self.above.min(self.mark).max((self.mark + 1).saturating_sub(in_view));
    }

    // --- What the test scenarios are told ------------------------------------------------

    pub fn tell(&self) {
        let buttons = self.buttons();
        let buttons = buttons.iter().map(|(_, label, can)| if *can { (*label).into() } else { format!("({label})") });
        let buttons = buttons.collect::<Vec<String>>().join(" | ");
        match self.page {
            Page::Main => {
                let fields = self.places(self.bounds()).fields;
                let fields = fields.iter().map(|(stop, _)| format!("{}: {}", label_of(*stop), self.value_of(*stop)));
                let (last, next) = self.headline();
                let count = self.found.backups.len();
                test_line!("backup", "main: {} / {last} / {next}", fields.collect::<Vec<_>>().join(" / "));
                test_line!("backup", "backups: {count} [{buttons}] {}", self.words());
            }
            Page::Folders => test_line!("backup", "folders: {} [{buttons}]", self.folders.join(" | ")),
            Page::Browse => {
                if let Some(browse) = &self.browse {
                    let titles = browse.lines.iter().map(|line| line.title.as_str());
                    test_line!("backup", "shows {}: {}", browse.folder, titles.collect::<Vec<_>>().join(" | "));
                    self.tell_marked();
                }
            }
            Page::Working => {}
        }
    }

    /// Tells them which line is marked.
    pub fn tell_marked(&self) {
        let marked = match self.page {
            Page::Main => self.backups().nth(self.mark).map(|name| format!("{name}")),
            Page::Folders => self.folders.get(self.mark).cloned(),
            _ => self.line().map(|line| line.title.clone()),
        };
        test_line!("backup", "marked: {}", marked.unwrap_or_else(|| "nothing".into()));
    }

    // --- Words ------------------------------------------------------------------------

    /// What was chosen, in the field for it.
    fn value_of(&self, stop: Stop) -> String {
        let is_everybodys = self.here.scope == Scope::Everybody;
        match stop {
            Stop::Whose if is_everybodys => tr("The files of all users").into(),
            Stop::Whose => tr("My files").into(),
            Stop::Target => match (&self.found.volume, &self.here.choice.target) {
                (Some(volume), _) if volume.path.is_some() => {
                    tf!("{disk}, {size} free", disk = volume.title(), size = sizes::size(volume.free_bytes))
                }
                (Some(volume), _) => volume.title().into(),
                (None, None) => tr("Not chosen yet").into(),
                (None, Some(_)) => self.here.disk(),
            },
            Stop::Every if is_everybodys => tr("Only when an administrator starts it here").into(),
            Stop::Every => how_often(self.here.choice.every).into(),
            Stop::Folders if is_everybodys => tr("All home folders and the common settings").into(),
            _ if self.here.choice.folders.is_empty() => tr("All of my home folder").into(),
            _ => self.here.scope.paths(&self.here.choice.folders).join(", "),
        }
    }

    /// When the last backup was made, and when the next one is.
    fn headline(&self) -> (String, String) {
        let now = files::clock();
        // What is on the disk counts, if it is there: somebody may have deleted one.
        let last = self.found.backups.last().map(|name| name.made).or(self.here.choice.last);
        let last_words = match last {
            Some(_) if self.found.backups.is_empty() && matches!(self.found.state, State::Ready | State::Empty) => {
                tr("There is no backup any more").into()
            }
            Some(last) => tf!("Last backup: {time}", time = words::when(last)),
            None => tr("Nothing has been backed up yet").into(),
        };
        let choice = &self.here.choice;
        let next = match choice.days_to_next(now) {
            _ if self.is_busy => tr("A backup is being made at the moment.").into(),
            _ if choice.target.is_none() => tr("Choose the disk that the backups go to.").into(),
            _ if self.here.scope == Scope::Everybody => tr("The next one is made when you start it.").into(),
            None => tr("The next one is made when you start it.").into(),
            Some(0) if self.found.state == State::Missing => tr("The next one is made as soon as the disk is here.").into(),
            Some(0) => tr("The next one is due.").into(),
            Some(1) => tr("The next one is made tomorrow.").into(),
            Some(days) => tf!("The next one is made in {days} days.", days = days),
        };
        (last_words, next)
    }

    /// What there is to say above the buttons.
    fn words(&self) -> String {
        if !self.said.is_empty() {
            return self.said.clone();
        }
        let disk = self.here.disk();
        match (self.page, &self.found.state) {
            (Page::Folders, _) => {
                tr("The bin, the caches of programs and the system itself are never backed up. Settings and the list of the installed programs always are.").into()
            }
            (Page::Browse, _) => tr("What is restored never takes the place of another file without a question.").into(),
            _ if self.preparing.is_some() => tr("The disk is being made ready...").into(),
            (_, State::NotChosen) if !self.has_looked => tr("Looking at the disks...").into(),
            (_, State::NotChosen) => {
                tr("Every other disk will do, also a stick. Whoever has it can read the backups, unless the disk is encrypted.").into()
            }
            (_, State::Missing) => tf!("The disk {disk} is not here.", disk = disk),
            (_, State::Unusable(_)) if self.found.is_locked() => {
                tf!("The disk {disk} is locked. F5 asks for its password, and so does choosing it anew.", disk = disk)
            }
            (_, State::Unusable(_)) if self.found.is_closed() => {
                tf!("The disk {disk} is closed. F5 opens it, and so does choosing it anew.", disk = disk)
            }
            (_, State::Unusable(why)) => tf!("Nothing can be written to {disk}: {why}.", disk = disk, why = shown(why)),
            (_, State::Failed(error)) => widgets::explain(*error).into(),
            (_, State::Empty) if self.here.choice.last.is_some() => {
                tf!("There are no backups of this computer on {disk} any more. The next one begins anew.", disk = disk)
            }
            (_, State::Strange) => tf!("There are backups on {disk}, but not of this computer as far as is known.", disk = disk),
            (_, State::Empty | State::Ready) => match &self.found.volume {
                Some(volume) if volume.is_root => {
                    tr("The backups are on the same disk as the files. When it breaks, both are gone.").into()
                }
                Some(volume) if volume.is_encrypted => String::new(),
                _ => tf!("Whoever has the disk {disk} can read the backups: they are not encrypted.", disk = disk),
            },
        }
    }

    // --- Drawing ---------------------------------------------------------------------

    pub fn draw(&mut self) {
        let bounds = self.bounds();
        let list = self.places(bounds).list;
        let (lines, in_view) = (self.lines(), self.lines_in_view());
        self.above = self.above.min(lines.saturating_sub(in_view));
        let bar = Rect::new(list.right() - theme::SCROLLBAR - 1, list.y + 1, theme::SCROLLBAR, list.h - 2);
        self.bar.set(bar, lines, in_view, self.above);
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    pub fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        match (self.page, &self.running) {
            (Page::Working, Some((running, doing))) => self.paint_work(&mut painter, bounds, &running.at(), running.is_stopping(), doing),
            _ => self.paint_page(&mut painter, bounds),
        }
        let last = self.buttons().len().saturating_sub(1);
        for (index, (rect, (_, label, can))) in self.button_rects(bounds).into_iter().zip(self.buttons()).enumerate() {
            let look = if index == last && self.page != Page::Working { Look::Primary } else { Look::Plain };
            widgets::button(&mut painter, rect, label, look, self.touch(Stop::Button(index)).disabled(!can));
        }
    }

    fn touch(&self, stop: Stop) -> Touch {
        let hovered = self.hovered.is_some_and(|(over, _)| over == stop);
        Touch::new(hovered, self.pressed == Some(stop)).focused(self.focus == stop)
    }

    fn paint_page(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let places = self.places(bounds);
        let title = places.title;
        match (self.page, &self.browse) {
            (Page::Browse, Some(browse)) => {
                let title_of_all = tf!("Backup of {time}", time = words::backup(&browse.snapshot.name));
                let (count, bytes) = browse.snapshot.size();
                let about = tf!("{count} files, {size}", count = count, size = sizes::size(bytes));
                heading(painter, bounds, &title_of_all, &about);
                let up = up_rect(title);
                widgets::icon_button(painter, up, Icon::Up, self.touch(Stop::Up).disabled(browse.folder == path::ROOT));
                let way = way_to(&browse.folder).join(" > ");
                let x = up.right() + NEAR;
                painter.text_fitted(x, text_y(up), &way, title.right() - x, theme::TEXT, Weight::Regular);
            }
            (Page::Folders, _) => {
                heading(painter, bounds, tr("What is backed up"), tr("These folders, with everything in them"));
                painter.text_fitted(title.x, title.y, tr("Folders"), title.w, theme::TEXT_MUTED, Weight::Regular);
            }
            _ => {
                let (last, next) = self.headline();
                heading(painter, bounds, &last, &next);
                for (stop, rect) in &places.fields {
                    painter.text(title.x, text_y(*rect), label_of(*stop), theme::TEXT_MUTED);
                    let is_fixed = self.here.scope == Scope::Everybody && matches!(stop, Stop::Every | Stop::Folders);
                    self.paint_field(painter, *rect, *stop, is_fixed);
                }
                painter.text_fitted(title.x, title.y, tr("Backups"), title.w, theme::TEXT_MUTED, Weight::Regular);
            }
        }
        self.paint_list(painter, bounds, places.list);
        let color = if self.said.is_empty() { theme::TEXT_MUTED } else { theme::TEXT };
        paragraph(painter, places.words, &self.words(), color);
    }

    /// What was chosen, on something that opens a menu or a page.
    fn paint_field(&self, painter: &mut Painter<'_, '_>, rect: Rect, stop: Stop, is_fixed: bool) {
        let touch = self.touch(stop);
        let value = self.value_of(stop);
        if is_fixed {
            painter.text_fitted(rect.x + NEAR, text_y(rect), &value, rect.w - NEAR, theme::TEXT_MUTED, Weight::Regular);
            return;
        }
        widgets::button(painter, rect, "", Look::Plain, touch);
        let sign = icons::SMALL as i32;
        painter.text_fitted(rect.x + NEAR, text_y(rect), &value, rect.w - sign - 3 * NEAR, theme::TEXT, Weight::Regular);
        let icon = if stop == Stop::Folders { Icon::ChevronRight } else { Icon::ChevronDown };
        painter.icon(icon, icons::SMALL, rect.right() - NEAR - sign, rect.y + (rect.h - sign) / 2, theme::TEXT_MUTED);
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, bounds: Rect, area: Rect) {
        painter.panel(area, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        if self.lines() == 0 {
            let words = match self.page {
                Page::Browse => tr("This folder is empty."),
                Page::Folders => tr("Without any folder it is all of the home folder."),
                _ if !self.has_looked => tr("Looking at the disks..."),
                _ if self.here.choice.last.is_none() => tr("There is no backup yet."),
                _ if self.found.state == State::Missing => tr("The backups are on the disk that is not here."),
                _ if matches!(self.found.state, State::Unusable(_) | State::Failed(_)) => tr("The backups cannot be read at the moment."),
                _ => tr("There is no backup yet."),
            };
            painter.text_fitted(area.x + NEAR, area.y + NEAR, words, area.w - 2 * NEAR, theme::TEXT_MUTED, Weight::Regular);
        }
        for place in (self.above..self.lines()).take(self.lines_in_view()) {
            let row = self.row_rect(bounds, place);
            if place == self.mark {
                painter.round(row, 4, theme::SELECTION);
                if self.focus == Stop::List {
                    painter.stroke(row, 4, theme::ACCENT_MARK);
                }
            } else if self.hovered == Some((Stop::List, place)) {
                painter.round(row, 4, theme::HOVER);
            }
            self.paint_line(painter, row, place);
        }
        self.bar.paint(painter, false);
    }

    fn paint_line(&self, painter: &mut Painter<'_, '_>, row: Rect, place: usize) {
        let sign = icons::SMALL as i32;
        let (x, y) = (row.x + NEAR + sign + NEAR, text_y(row));
        let icon_at = |painter: &mut Painter<'_, '_>, icon| {
            painter.icon(icon, icons::SMALL, row.x + NEAR, row.y + (row.h - sign) / 2, theme::TEXT);
        };
        match self.page {
            Page::Main => {
                if let Some(name) = self.backups().nth(place) {
                    icon_at(painter, icon());
                    painter.text_fitted(x, y, &words::backup(name), row.right() - NEAR - x, theme::TEXT, Weight::Regular);
                }
            }
            Page::Folders => {
                icon_at(painter, Icon::Folder);
                painter.text_fitted(x, y, &way_to(&self.folders[place]).join(" > "), row.right() - NEAR - x, theme::TEXT, Weight::Regular);
            }
            _ => {
                let Some(line) = self.browse.as_ref().and_then(|browse| browse.lines.get(place)) else {
                    return;
                };
                icon_at(painter, match (line.is_folder, line.is_extra) {
                    (true, _) => Icon::Folder,
                    (_, true) if line.path == extras::PROGRAMS => Icon::Package,
                    (_, true) => Icon::Settings,
                    _ if widgets::looks_like_text(&line.title) => Icon::TextFile,
                    _ => Icon::File,
                });
                let time = row.right() - NEAR - TIME;
                let size = time - NEAR - SIZE;
                painter.text_fitted(x, y, &line.title, size - NEAR - x, theme::TEXT, Weight::Regular);
                if let Some(remark) = line.remark {
                    painter.text_fitted(size, y, remark, row.right() - NEAR - size, theme::DANGER, Weight::Regular);
                    return;
                }
                if !line.is_folder && !line.is_extra {
                    let words = sizes::size(line.bytes);
                    painter.text(size + SIZE - font::text_width(&words), y, &words, theme::TEXT_MUTED);
                }
                let changed = sizes::date(line.modified, files::clock());
                painter.text_fitted(time + NEAR, y, &changed, TIME - NEAR, theme::TEXT_MUTED, Weight::Regular);
            }
        }
    }

    fn paint_work(&self, painter: &mut Painter<'_, '_>, bounds: Rect, at: &crate::work::At, is_stopping: bool, doing: &Doing) {
        let (title, about) = match doing {
            Doing::BackingUp => (tr("Backing up"), tf!("To the disk {disk}", disk = self.here.disk())),
            Doing::Checking => (tr("Checking the backups"), tr("Everything is read and compared with its checksum").into()),
            Doing::Deleting => (tr("Deleting a backup"), tr("What other backups need stays").into()),
            Doing::Reading => (tr("Reading the backup"), String::new()),
            Doing::Restoring(name) => (tr("Restoring"), tf!("From the backup of {time}", time = words::backup(name))),
        };
        heading(painter, bounds, title, &about);
        let area = Rect::new(INSET, TOP, bounds.w - 2 * INSET, Self::buttons_top(bounds) - 12 - TOP);
        let bar = Rect::new(area.x, area.y + 8, area.w, 10);
        painter.round(bar, bar.h / 2, theme::DIVIDER);
        let filled = (at.done.min(at.total) as u128 * bar.w as u128).checked_div(at.total as u128).unwrap_or(0) as i32;
        painter.round(Rect::new(bar.x, bar.y, filled.max(bar.h), bar.h), bar.h / 2, theme::ACCENT_MARK);
        let y = bar.bottom() + 12;
        let words = match at.step {
            _ if is_stopping => tr("Stopping...").into(),
            None => tr("Looking for what there is to do...").into(),
            Some(Step::Copy | Step::Restore | Step::Check) => {
                tf!("{done} of {all}", done = sizes::size(at.done.min(at.total)), all = sizes::size(at.total))
            }
        };
        painter.text_fitted(area.x, y, &words, area.w, theme::TEXT, Weight::Regular);
        // The end of a long path says more than its beginning.
        let columns = (area.w / CELL_W as i32).max(4) as usize;
        let skipped = text::width(&at.path).saturating_sub(columns);
        let path: String = if skipped > 0 { "...".chars().chain(text::signs(&at.path).skip(skipped + 3)).collect() } else { at.path.clone() };
        painter.text(area.x, y + LINE, &path, theme::TEXT_MUTED);
        let rest = Rect::new(area.x, y + 3 * LINE + CELL_H as i32 / 2, area.w, area.bottom() - y - 4 * LINE);
        paragraph(painter, rest, tr("You can go on working in other windows meanwhile."), theme::TEXT_MUTED);
    }
}

fn up_rect(title: Rect) -> Rect {
    Rect::new(title.x, title.y, FIELD, FIELD)
}

/// What stands before a field.
fn label_of(stop: Stop) -> &'static str {
    match stop {
        Stop::Whose => tr("Whose"),
        Stop::Target => tr("Disk"),
        Stop::Every => tr("How often"),
        _ => tr("Folders"),
    }
}
