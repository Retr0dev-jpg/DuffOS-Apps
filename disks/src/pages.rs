//! The pages: where each thing on them is, and how they are drawn. The same places say what
//! the mouse is on.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use drives::disks::{connection_of, icon_of, model_of, name_of};
use drives::picture::{self, BESIDE_MARK, Bar, INSET, LINE, TOP};
use duffos_disks::Piece;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H, Weight};
use duffos_sdk::gui::icons;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::{Said, locale, shown, tf, tr};
use duffos_setup::{Division, Owner, Stripe};

use crate::acts::UnderWay;
use crate::form::{self, Form, Place};
use crate::look::Found;
use crate::{App, Page, Stop};

/// Height of a disk in the list, and of a line of the table.
const DISK_ROW: i32 = 46;
const ROW: i32 = 24;
/// Height of the bar with the pieces, and the narrowest piece in it: one that can be clicked.
const BAR: i32 = 30;
const LEAST_PIECE: u32 = 40;
/// Blank space around the list of the disks, and between two things that belong together.
const NEAR: i32 = 6;
/// Height of a format that can be chosen, with the line about it.
const KIND_ROW: i32 = 2 * LINE + 6;
/// Height of the line with the name and of the one with the size.
const FIELD: i32 = theme::CONTROL_HEIGHT;
/// How many lines there are for what is said below the table, and with the state of the marked
/// piece.
const WORDS_LINES: i32 = 3;
const WORDS_LINES_WITH_STATE: i32 = 4;

/// Where the parts of the page with the disks are.
pub struct Places {
    pub disks: Rect,
    /// The right half: the name of the disk and a line about it.
    title: Rect,
    /// The button with the menu for the whole disk.
    pub menu: Rect,
    bar: Rect,
    header: Rect,
    rows: Rect,
    words: Rect,
}

/// Where the parts of the form are.
pub struct FormPlaces {
    kinds: Vec<Rect>,
    name_label: Rect,
    name: Rect,
    size: Option<Rect>,
    /// Where the middle of the button can be that chooses the size.
    pub track: Option<Rect>,
    bar: Option<Rect>,
    words: Rect,
}

/// Width of the columns with a number: that of the partition, with its colour, and a size.
const NUMBER: i32 = BESIDE_MARK + 26;
const SIZE: i32 = 68;

/// The columns of the table: where each begins, and how wide it is.
struct Columns {
    number: (i32, i32),
    name: (i32, i32),
    format: (i32, i32),
    size: (i32, i32),
    free: (i32, i32),
    /// There is one if the table [has the room](Self::have_state) for it.
    state: (i32, i32),
}

impl Columns {
    /// What the numbers leave of a table that is so wide is shared by what is made of words.
    fn words(width: i32) -> i32 {
        (width - 2 * NEAR - NUMBER - 2 * SIZE).max(0)
    }

    /// Whether the state of the volumes has a column in a table that is so wide. In a small
    /// window nobody could read any of the words then, and it is said below the table.
    fn have_state(width: i32) -> bool {
        Self::words(width) >= 280
    }

    fn of(area: Rect, has_state: bool) -> Self {
        let words = Self::words(area.w);
        // In thousandths of it. As wide as the window is at first, "volume of Windows",
        // "BitLocker" and "Can only be read" have room, and in the smallest one "partizione
        // EFI" and "Formato".
        let (name, format) = if has_state { (412, 231) } else { (620, 380) };
        let (name, format) = (words * name / 1000, words * format / 1000);
        let mut x = area.x + NEAR;
        let mut next = |width: i32| {
            let column = (x, width - 10);
            x += width;
            column
        };
        Self {
            number: next(NUMBER),
            name: next(name),
            format: next(format),
            size: next(SIZE),
            free: next(SIZE),
            // Nothing stands behind it that it has to keep away from.
            state: next(words - name - format + 10),
        }
    }
}

/// What the picture needs of a piece.
fn stripe(piece: &Piece) -> Stripe {
    Stripe { number: piece.number, run: piece.run, name: Said::of(&piece.name), owner: piece.owner, is_new: false }
}

/// A line about a disk: how large it is, how it is connected, and how it is divided.
fn about(found: &Found) -> String {
    let table = match found.view().map(|view| view.division) {
        Some(Division::Gpt) => "GPT",
        Some(Division::Mbr) => "MBR",
        _ => "",
    };
    let connection = connection_of(&found.disk);
    let words = [&locale().size(found.disk.sectors * 512), connection.as_str(), table];
    words.into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(", ")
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

    pub fn places(&self, bounds: Rect) -> Places {
        let bottom = Self::buttons_top(bounds) - 12;
        let left = (bounds.w * 3 / 10).clamp(176, 250);
        let disks = Rect::new(bounds.x + NEAR, bounds.y + NEAR, left - 2 * NEAR, bottom - bounds.y - 2 * NEAR);
        let x = bounds.x + left + INSET - 6;
        let width = bounds.right() - 14 - x;
        let button = widgets::button_width(tr("Whole disk"));
        let menu = Rect::new(x + width - button, bounds.y + 14, button, theme::CONTROL_HEIGHT);
        let title = Rect::new(x, bounds.y + 14, width - button - 12, 2 * LINE);
        let bar = Rect::new(x, title.bottom() + 12, width, BAR);
        let header = Rect::new(x, bar.bottom() + 12, width, ROW);
        let lines = if Columns::have_state(width) { WORDS_LINES } else { WORDS_LINES_WITH_STATE };
        let words = Rect::new(x, bottom - lines * LINE, width, lines * LINE);
        let rows = Rect::new(x, header.bottom(), width, (words.y - 8 - header.bottom()).max(ROW));
        Places { disks, title, menu, bar, header, rows, words }
    }

    fn rows_in_view(area: Rect, row: i32) -> usize {
        (area.h / row).max(1) as usize
    }

    /// Where a line of the table is, whether it is in view or not.
    pub fn row_rect(&self, bounds: Rect, place: usize) -> Rect {
        let rows = self.places(bounds).rows;
        Rect::new(rows.x, rows.y + (place as i32 - self.pieces_above as i32) * ROW, rows.w, ROW)
    }

    pub fn form_places(&self, bounds: Rect) -> Option<FormPlaces> {
        let form = self.form.as_ref()?;
        let content = Rect::new(INSET, TOP, bounds.w - 2 * INSET, Self::buttons_top(bounds) - 12 - TOP);
        let mut y = content.y;
        // The disk is shown where there is something to be seen on it: how much of it is taken.
        let bar = form.room.as_ref().map(|_| Rect::new(content.x, y, content.w, BAR));
        if bar.is_some() {
            y += BAR + 14;
        }
        let kinds = (0..form.kinds.len()).map(|place| Rect::new(content.x, y + place as i32 * KIND_ROW, content.w, KIND_ROW - 2));
        let kinds: Vec<Rect> = kinds.collect();
        y += kinds.len() as i32 * KIND_ROW + 6;
        let label = font::text_width(tr("Name")).max(font::text_width(tr("Size"))) + 14;
        let name_label = Rect::new(content.x, y, label, FIELD);
        let name = Rect::new(content.x + label, y, (content.w - label).min(300), FIELD);
        y += FIELD + 8;
        let size = form.room.as_ref().map(|_| Rect::new(content.x, y, content.w, FIELD));
        let track = size.map(|line| {
            let value = font::text_width("999.9 GB") + 20;
            Rect::new(name.x + 8, line.y, (content.w - label - value).clamp(60, 420), line.h)
        });
        if size.is_some() {
            y += FIELD + 8;
        }
        let words = Rect::new(content.x, y, content.w, (content.bottom() - y).max(LINE));
        Some(FormPlaces { kinds, name_label, name, size, track, bar, words })
    }

    /// The buttons at the lower right from left to right, and whether each can be pressed.
    pub fn buttons(&self) -> Vec<(&'static str, bool)> {
        match (self.page, &self.form) {
            (Page::Form, Some(form)) => {
                let can = self.found().is_some_and(|found| form.plan(found).is_ok());
                let label = match form.place {
                    Place::Partition(_) => tr("Format..."),
                    Place::Free(_) => tr("Make it"),
                    Place::Disk => tr("Make it..."),
                };
                Vec::from([(label, can), (tr("Cancel"), true)])
            }
            (Page::Working, _) => {
                let can = self.running.as_ref().is_some_and(|work| work.running.may_stop());
                Vec::from([(tr("Cancel"), can)])
            }
            _ => self.actions().into_iter().map(|(action, can)| (action.label(), can)).collect(),
        }
    }

    fn button_rects(&self, bounds: Rect) -> Vec<Rect> {
        let buttons = self.buttons();
        let labels: Vec<&str> = buttons.iter().map(|(label, _)| *label).collect();
        widgets::button_rects(&labels, bounds.right() - 14, Self::buttons_top(bounds))
    }

    /// What can have the keyboard, in the order in which Tab goes through it, and where it is.
    pub fn stops(&self, bounds: Rect) -> Vec<(Stop, Rect)> {
        let mut stops = Vec::new();
        match self.page {
            Page::Disks if self.found().is_some() => {
                let places = self.places(bounds);
                let pieces = Rect::new(places.rows.x, places.bar.y, places.rows.w, places.rows.bottom() - places.bar.y);
                stops.extend([(Stop::Disks, places.disks), (Stop::Menu, places.menu), (Stop::Pieces, pieces)]);
            }
            Page::Form => {
                if let (Some(places), Some(form)) = (self.form_places(bounds), &self.form) {
                    let (first, last) = (places.kinds[0], places.kinds[places.kinds.len() - 1]);
                    stops.push((Stop::Kinds, Rect::new(first.x, first.y, first.w, last.bottom() - first.y)));
                    if form.chosen().is_some() {
                        stops.push((Stop::Name, places.name));
                    }
                    if let Some(track) = places.track.filter(|_| form.room.as_ref().is_some_and(|room| !room.is_fixed())) {
                        // The button reaches over both ends of the line.
                        stops.push((Stop::Size, track.inset(-8)));
                    }
                }
            }
            _ => {}
        }
        for (index, (rect, (_, can))) in self.button_rects(bounds).into_iter().zip(self.buttons()).enumerate() {
            if can {
                stops.push((Stop::Button(index), rect));
            }
        }
        stops
    }

    /// What a point of the window is on, and for a list which entry of it.
    pub fn at(&self, x: i32, y: i32) -> Option<(Stop, usize)> {
        let bounds = self.bounds();
        // What lies on something else comes first.
        let (stop, rect) = self.stops(bounds).into_iter().rev().find(|(_, rect)| rect.contains(x, y))?;
        let place = match stop {
            Stop::Disks => {
                let place = self.disks_above + ((y - rect.y) / DISK_ROW) as usize;
                (place < self.disks.len()).then_some(place)?
            }
            Stop::Pieces => self.piece_at(&self.places(bounds), x, y)?,
            Stop::Kinds => self.form_places(bounds)?.kinds.iter().position(|kind| kind.contains(x, y))?,
            _ => 0,
        };
        Some((stop, place))
    }

    fn piece_at(&self, places: &Places, x: i32, y: i32) -> Option<usize> {
        if places.bar.contains(x, y) {
            let stripes: Vec<Stripe> = self.pieces().iter().map(stripe).collect();
            let bar = Bar { stripes: &stripes, least: LEAST_PIECE, room: None, chosen: None };
            return bar.places(places.bar).iter().position(|piece| piece.contains(x, y));
        }
        let row = places.rows.contains(x, y).then(|| ((y - places.rows.y) / ROW) as usize)?;
        let place = self.pieces_above + row;
        (row < Self::rows_in_view(places.rows, ROW) && place < self.pieces().len()).then_some(place)
    }

    /// The chosen disk and the marked piece are in view.
    pub fn keep_in_view(&mut self) {
        let places = self.places(self.bounds());
        let keep = |above: usize, chosen: usize, in_view: usize| above.min(chosen).max((chosen + 1).saturating_sub(in_view));
        self.disks_above = keep(self.disks_above, self.disk, Self::rows_in_view(places.disks, DISK_ROW));
        self.pieces_above = keep(self.pieces_above, self.piece, Self::rows_in_view(places.rows, ROW));
    }

    // --- Drawing ---------------------------------------------------------------------

    pub fn draw(&mut self) {
        let bounds = self.bounds();
        let places = self.places(bounds);
        let (disks, pieces) = (self.disks.len(), self.pieces().len());
        let place = |bar: &mut widgets::Scrollbar, above: &mut usize, area: Rect, row: i32, all: usize| {
            let in_view = Self::rows_in_view(area, row);
            *above = (*above).min(all.saturating_sub(in_view));
            let rect = Rect::new(area.right() - theme::SCROLLBAR, area.y, theme::SCROLLBAR, area.h);
            bar.set(rect, all, in_view, *above);
        };
        place(&mut self.disks_bar, &mut self.disks_above, places.disks, DISK_ROW, disks);
        place(&mut self.pieces_bar, &mut self.pieces_above, places.rows, ROW, pieces);
        if let Some(name) = self.form_places(bounds).map(|places| places.name)
            && let Some(form) = &mut self.form
        {
            form.name.place(name);
        }
        self.window.set_title(tr("Disks"));
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    pub fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        match (self.page, &self.form, &self.running) {
            (Page::Form, Some(form), _) => self.paint_form(&mut painter, bounds, form),
            (Page::Working, _, Some(UnderWay { running, doing, disk, .. })) => {
                picture::heading(&mut painter, bounds, icon_of(disk), tr(doing.heading), &name_of(disk));
                let content = Rect::new(INSET, TOP, bounds.w - 2 * INSET, Self::buttons_top(bounds) - 12 - TOP);
                running.paint(&mut painter, content, self.was_warned);
            }
            _ => self.paint_disks(&mut painter, bounds),
        }
        for (index, (rect, (label, can))) in self.button_rects(bounds).into_iter().zip(self.buttons()).enumerate() {
            let look = if index == 0 && self.page == Page::Form { Look::Primary } else { Look::Plain };
            widgets::button(&mut painter, rect, label, look, self.touch(Stop::Button(index)).disabled(!can));
        }
    }

    fn touch(&self, stop: Stop) -> Touch {
        let hovered = self.hovered.is_some_and(|(over, _)| over == stop);
        Touch::new(hovered, self.pressed == Some(stop)).focused(self.focus == stop)
    }

    fn about_chosen(&self) -> String {
        self.found().map(|found| name_of(&found.disk)).unwrap_or_default()
    }

    fn paint_heading(&self, painter: &mut Painter<'_, '_>, bounds: Rect, heading: &str, about: String) {
        if let Some(found) = self.found() {
            picture::heading(painter, bounds, icon_of(&found.disk), heading, &about);
        }
    }

    fn paint_disks(&self, painter: &mut Painter<'_, '_>, bounds: Rect) {
        let places = self.places(bounds);
        painter.fill(Rect::new(places.disks.right() + NEAR, bounds.y, 1, places.disks.h + 2 * NEAR), theme::DIVIDER);
        painter.fill(Rect::new(bounds.x, places.disks.bottom() + NEAR, bounds.w, 1), theme::DIVIDER);
        let Some(found) = self.found() else {
            let words = if self.has_looked { tr("There is no disk in this computer.") } else { tr("Looking at the disks...") };
            picture::paragraph(painter, Rect::new(places.title.x, places.title.y, places.words.w, 3 * LINE), words, theme::TEXT_MUTED);
            return;
        };
        self.paint_list(painter, places.disks);

        let title = places.title;
        painter.text_fitted(title.x, title.y, model_of(&found.disk), title.w, theme::TEXT, Weight::Bold);
        painter.text_fitted(title.x, title.y + LINE, &about(found), title.w, theme::TEXT_MUTED, Weight::Regular);
        widgets::button(painter, places.menu, tr("Whole disk"), Look::Plain, self.touch(Stop::Menu));

        let stripes: Vec<Stripe> = found.pieces.iter().map(stripe).collect();
        let bar = Bar { stripes: &stripes, least: LEAST_PIECE, room: None, chosen: Some(self.piece) };
        bar.paint(painter, places.bar);
        self.paint_table(painter, &places);
        let mut words = places.words;
        if !Columns::have_state(places.rows.w)
            && let Some(state) = self.marked().and_then(|piece| piece.state.as_ref())
        {
            let line = format!("{}: {}", tr("State"), shown(state));
            painter.text_fitted(words.x, words.y, &line, words.w, theme::TEXT, Weight::Regular);
            words = Rect::new(words.x, words.y + LINE, words.w, words.h - LINE);
        }
        picture::paragraph(painter, words, &self.words(), theme::TEXT_MUTED);
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, area: Rect) {
        let rows = Self::rows_in_view(area, DISK_ROW);
        let width = area.w - if self.disks_bar.needed() { theme::SCROLLBAR + 4 } else { 0 };
        for (place, found) in self.disks.iter().enumerate().skip(self.disks_above).take(rows) {
            let rect = Rect::new(area.x, area.y + (place - self.disks_above) as i32 * DISK_ROW, width, DISK_ROW - 2);
            self.paint_entry(painter, rect, place == self.disk, Stop::Disks, place);
            let (x, y) = (rect.x + NEAR, rect.y + (rect.h - icons::HUGE as i32) / 2);
            painter.icon(icon_of(&found.disk), icons::HUGE, x, y, theme::TEXT);
            let left = x + icons::HUGE as i32 + 8;
            let room = rect.right() - NEAR - left;
            painter.text_fitted(left, rect.y + 4, model_of(&found.disk), room, theme::TEXT, Weight::Regular);
            let size = locale().size(found.disk.sectors * 512);
            painter.text_fitted(left, rect.y + 5 + LINE, &size, room, theme::TEXT_MUTED, Weight::Regular);
        }
        self.disks_bar.paint(painter, false);
    }

    /// The ground of an entry of a list: whether it is chosen, has the keyboard, or is under
    /// the pointer.
    fn paint_entry(&self, painter: &mut Painter<'_, '_>, rect: Rect, is_chosen: bool, list: Stop, place: usize) {
        if is_chosen {
            painter.round(rect, theme::RADIUS_CONTROL, theme::SELECTION);
            if self.focus == list {
                painter.stroke(rect, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
            }
        } else if self.hovered == Some((list, place)) {
            painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER);
        }
    }

    fn paint_table(&self, painter: &mut Painter<'_, '_>, places: &Places) {
        let is_long = self.pieces_bar.needed();
        let width = places.rows.w - if is_long { theme::SCROLLBAR + 4 } else { 0 };
        let has_state = Columns::have_state(places.rows.w);
        let columns = Columns::of(Rect::new(places.rows.x, places.rows.y, width, places.rows.h), has_state);
        // Numbers are read from the right.
        let right = |painter: &mut Painter<'_, '_>, (x, room): (i32, i32), y: i32, text: &str, color| {
            painter.text(x + room - font::text_width(text), y, text, color);
        };
        let header = places.header;
        let y = text_y(header);
        let headings = [(columns.name, tr("Name")), (columns.format, tr("Format")), (columns.state, tr("State"))];
        for ((x, room), words) in headings.into_iter().take(if has_state { 3 } else { 2 }) {
            painter.text_fitted(x, y, words, room, theme::TEXT_MUTED, Weight::Regular);
        }
        right(painter, columns.size, y, tr("Size|column"), theme::TEXT_MUTED);
        right(painter, columns.free, y, tr("Free|column"), theme::TEXT_MUTED);
        painter.fill(Rect::new(header.x, header.bottom() - 1, header.w, 1), theme::DIVIDER);

        let rows = Self::rows_in_view(places.rows, ROW);
        for (place, piece) in self.pieces().iter().enumerate().skip(self.pieces_above).take(rows) {
            let row = Rect::new(places.rows.x, places.rows.y + (place - self.pieces_above) as i32 * ROW, width, ROW);
            self.paint_entry(painter, row, place == self.piece, Stop::Pieces, place);
            let y = text_y(row);
            let words = picture::mark(painter, columns.number.0, y, piece.owner);
            // A disk without a table is one volume, and has no number.
            if let Some(number) = piece.number.filter(|&number| number != 0) {
                painter.text(words, y, &number.to_string(), theme::TEXT);
            }
            let said = |words: &Option<Said>| words.as_ref().map_or(String::new(), |words| shown(words).to_string());
            let is_free = piece.owner == Owner::Nobody;
            let color = if is_free { theme::TEXT_MUTED } else { theme::TEXT };
            let ((name, name_room), (format, format_room)) = (columns.name, columns.format);
            painter.text_fitted(name, y, &shown(&piece.name).to_string(), name_room, color, Weight::Regular);
            painter.text_fitted(format, y, &said(&piece.format), format_room, theme::TEXT, Weight::Regular);
            right(painter, columns.size, y, &locale().size(piece.run.bytes()), color);
            if let Some(bytes) = piece.free_bytes {
                right(painter, columns.free, y, &locale().size(bytes), theme::TEXT);
            }
            if has_state {
                let (state, room) = columns.state;
                painter.text_fitted(state, y, &said(&piece.state), room, theme::TEXT_MUTED, Weight::Regular);
            }
        }
        self.pieces_bar.paint(painter, false);
    }

    fn paint_form(&self, painter: &mut Painter<'_, '_>, bounds: Rect, form: &Form) {
        let (Some(places), Some(found)) = (self.form_places(bounds), self.found()) else {
            return;
        };
        let disk = self.about_chosen();
        let (heading, about) = match form.place {
            Place::Partition(number) => {
                (tr("Format a partition"), tf!("Partition {number} of {disk}", number = number, disk = disk))
            }
            Place::Free(_) => (tr("New partition"), disk),
            Place::Disk => (tr("New partition table"), disk),
        };
        self.paint_heading(painter, bounds, heading, about);
        if let Some(rect) = places.bar {
            let stripes: Vec<Stripe> = found.pieces.iter().map(stripe).collect();
            let room = form.room.as_ref().map(|room| (room, Owner::Other));
            Bar { stripes: &stripes, least: LEAST_PIECE, room, chosen: None }.paint(painter, rect);
        }
        for (place, (&kind, &rect)) in form.kinds.iter().zip(&places.kinds).enumerate() {
            let is_chosen = place == form.kind;
            let hovered = self.hovered == Some((Stop::Kinds, place));
            if is_chosen {
                painter.round(rect, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if hovered {
                painter.round(rect, theme::RADIUS_CONTROL, theme::HOVER);
            }
            let (title, about) = form::about(kind);
            let line = Rect::new(rect.x + NEAR, rect.y + 2, widgets::TICK_BOX, LINE);
            let touch = Touch::new(hovered, false).focused(is_chosen && self.focus == Stop::Kinds);
            widgets::option_ring(painter, line, rect.right() - NEAR, title, is_chosen, touch);
            let x = line.right() + 9;
            let y = line.bottom() + 1;
            painter.text_fitted(x, y, about, rect.right() - NEAR - x, theme::TEXT_MUTED, Weight::Regular);
        }
        if form.chosen().is_some() {
            painter.text(places.name_label.x, text_y(places.name_label), tr("Name"), theme::TEXT);
            form.name.paint(painter);
        }
        if let (Some(line), Some(track), Some(room)) = (places.size, places.track, &form.room) {
            painter.text(line.x, text_y(line), tr("Size"), theme::TEXT);
            if !room.is_fixed() {
                picture::slider(painter, track, room, self.focus == Stop::Size);
            }
            let y = track.y + (track.h - CELL_H as i32) / 2;
            painter.bold(track.right() + 20, y, &locale().size(room.run().bytes()), theme::TEXT);
        }
        if let Err(why) = form.plan(found) {
            picture::paragraph(painter, places.words, &shown(&why).to_string(), theme::DANGER);
        }
    }
}
