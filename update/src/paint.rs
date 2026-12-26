//! What the window looks like: the names of its two pages at the top, and below them what
//! the page has: the lines about the versions, or the list of programs with the box to search
//! in it; what there is to say; and the buttons at the bottom.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::{locale, tf, tr};
use duffos_sdk::programs;

use super::app::{Act, App, Fact, Panel, Tab};
use super::programs::{Line, Place, Standing};

/// Blank space around everything.
const INSET: i32 = 20;
/// Height of the name of the page with its picture, and the blank space below it.
const HEAD: i32 = icons::HUGE as i32;
const HEAD_GAP: i32 = 16;
/// Height of a line about the versions, and of one about an update.
const ROW: i32 = 26;
const FACT: i32 = 21;
/// Height of a line of text.
const LINE: i32 = 20;
/// Blank space between what a line is about and what it says.
const NAMES_GAP: i32 = 2 * CELL_W as i32;
/// Room for this many lines about the versions is always there, so that what is below them
/// does not jump when they come.
const ROWS_AT_LEAST: i32 = 2;
/// Blank space above and below the line between the two parts, and above the buttons.
const GAP: i32 = 12;
const BAR: i32 = 8;
const SMALL: i32 = icons::SMALL as i32;
const CELL_HEIGHT: i32 = CELL_H as i32;
/// Blank space between the names of the pages, and how far around a name the mouse finds it.
const TAB_GAP: i32 = 28;
const TAB_ROUND: i32 = 6;
/// The line under the name of the page that shows.
const TAB_LINE: i32 = 2;
/// Height of a program in the list, with its name above and what it is about below.
const PROGRAM: i32 = 41;
/// Blank space inside the frame of the list, and at the sides of a program in it.
const FRAME: i32 = 2;
const SIDE: i32 = 8;
/// How much further down the page of the programs begins than the lines about the versions.
const BELOW: i32 = 10;
const LARGE: i32 = icons::LARGE as i32;

/// How many characters fit into so much room.
fn cells(width: i32) -> usize {
    (width / CELL_W as i32).max(1) as usize
}

/// Where everything is.
struct Layout {
    /// The first of the lines about the versions.
    rows: Rect,
    /// The list of programs, and the box above it.
    list: Rect,
    field: Rect,
    /// What there is to say.
    panel: Rect,
    /// The box to tick is one of them.
    buttons: Vec<(Act, Rect)>,
}

/// Where the names of the pages are.
fn tabs() -> [(Tab, Rect); 2] {
    let mut x = INSET + HEAD + GAP;
    Tab::ALL.map(|tab| {
        let name = Rect::new(x, INSET - 2, font::text_width(tr(tab.label())), CELL_HEIGHT);
        x = name.right() + TAB_GAP;
        (tab, name)
    })
}

impl App {
    fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let rows = Rect::new(INSET, INSET + HEAD + HEAD_GAP, width - 2 * INSET, ROW);
        let line = height - INSET - theme::CONTROL_HEIGHT;
        let acts = self.acts();
        let mut buttons = Vec::new();

        let mut top = rows.y + BELOW;
        if self.tab == Tab::Updates {
            let lines = self.rows();
            for (index, act) in lines.iter().enumerate().filter_map(|(index, row)| Some((index, row.act?))) {
                // It is beside the line, a little higher than that is.
                let width = widgets::button_width(tr(act.label()));
                let y = rows.y + index as i32 * ROW + (ROW - theme::CONTROL_HEIGHT) / 2;
                buttons.push((act, Rect::new(rows.right() - width, y, width, theme::CONTROL_HEIGHT)));
            }
            top = rows.y + (lines.len() as i32).max(ROWS_AT_LEAST) * ROW + 2 * GAP;
        }
        let mut bottom = line - GAP;
        if let Some(act) = acts.tick {
            bottom -= widgets::TICK_LINE;
            let words = font::text_width(tr(act.label())) + widgets::TICK_LINE + 8;
            buttons.push((act, Rect::new(INSET, bottom, words.min(rows.w), widgets::TICK_LINE)));
            bottom -= GAP / 2;
        }
        let panel = Rect::new(INSET, top, rows.w, (bottom - top).max(0));
        if let Some(act) = acts.left {
            buttons.push((act, Rect::new(INSET, line, widgets::button_width(tr(act.label())), theme::CONTROL_HEIGHT)));
        }
        let labels: Vec<&str> = acts.right.iter().map(|act| tr(act.label())).collect();
        buttons.extend(acts.right.iter().copied().zip(widgets::button_rects(&labels, rows.right(), line)));

        let field = Rect::new(INSET, rows.y + BELOW, rows.w, theme::CONTROL_HEIGHT);
        let top = field.bottom() + SIDE;
        let list = Rect::new(INSET, top, rows.w, (line - GAP - top).max(0));
        Layout { rows, list, field, panel, buttons }
    }

    /// The button at this place.
    pub fn act_at(&self, x: i32, y: i32) -> Option<Act> {
        self.layout().buttons.iter().find(|(_, rect)| rect.contains(x, y)).map(|(act, _)| *act)
    }

    /// The page whose name is at this place.
    pub fn tab_at(&self, x: i32, y: i32) -> Option<Tab> {
        tabs().into_iter().find(|(_, name)| name.inset(-TAB_ROUND).contains(x, y)).map(|(tab, _)| tab)
    }

    /// How many programs of the list are in view.
    pub fn visible_rows(&self) -> usize {
        ((self.layout().list.h - 2 * FRAME) / PROGRAM).max(0) as usize
    }

    /// The row of the list at this place, if there is a program in it.
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let list = self.layout().list;
        if self.tab != Tab::Programs || !self.has_list() || !list.contains(x, y) || self.programs.bar.contains(x, y) {
            return None;
        }
        let row = usize::try_from((y - list.y - FRAME) / PROGRAM).ok()?;
        (row < self.visible_rows() && self.programs.line(self.programs.top + row).is_some()).then_some(self.programs.top + row)
    }

    /// Puts the box and the scroll bar where they are now, and the list where it can be.
    pub fn arrange(&mut self) {
        let Layout { list, field, .. } = self.layout();
        let (all, visible) = (self.programs.shown.len(), self.visible_rows());
        self.programs.top = self.programs.top.min(all.saturating_sub(visible));
        self.programs.field.place(field);
        let inside = list.inset(FRAME);
        let bar = Rect::new(inside.right() - theme::SCROLLBAR, inside.y, theme::SCROLLBAR, inside.h);
        self.programs.bar.set(bar, all, visible, self.programs.top);
    }

    pub fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let layout = self.layout();
        self.paint_head(&mut painter, layout.rows.right());
        match self.tab {
            Tab::Updates => {
                self.paint_rows(&mut painter, &layout);
                paint_panel(&mut painter, layout.panel, &self.panel_of_updates());
            }
            Tab::Programs if self.has_list() => self.paint_list(&mut painter, &layout),
            Tab::Programs => paint_panel(&mut painter, layout.panel, &self.panel_of_programs()),
        }

        let first = self.acts().right.first().copied();
        let has_buttons = self.tab == Tab::Updates || !self.has_list() || self.programs.place == Place::Buttons;
        for (act, rect) in layout.buttons {
            let touch = Touch::new(self.hover == Some(act), self.pressed == Some(act))
                .focused(has_buttons && self.focus == act)
                .disabled(self.is_stopping());
            if act == Act::Daily {
                let (words, is_over, has_keys) = (tr(act.label()), self.hover == Some(act), self.focus == act);
                widgets::tick_box(&mut painter, rect, rect.right(), words, self.daily, is_over, has_keys);
                continue;
            }
            // Where there is nothing else to be done, taking a file is what one has come for.
            let is_first = first.map_or(act == Act::FromFile, |first| act == first);
            let look = if is_first && !matches!(act, Act::Cancel | Act::Check) { Look::Primary } else { Look::Plain };
            widgets::button(&mut painter, rect, tr(act.label()), look, touch);
        }
        if self.takes == Some(true) {
            painter.stroke(bounds.inset(3), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
    }

    /// The picture of the program, the names of the pages, and what the one that shows is
    /// about.
    fn paint_head(&self, painter: &mut Painter<'_, '_>, right: i32) {
        let icon = Icon::from_description(programs::UPDATE_ICON).unwrap_or(Icon::Info);
        painter.icon(icon, icons::HUGE, INSET, INSET, theme::TEXT);
        for (tab, name) in tabs() {
            if tab == self.tab {
                painter.bold(name.x, name.y, tr(tab.label()), theme::TEXT);
                painter.fill(Rect::new(name.x, name.bottom() + 1, name.w, TAB_LINE), theme::ACCENT_MARK);
            } else {
                let color = if self.hover_tab == Some(tab) { theme::TEXT } else { theme::TEXT_MUTED };
                painter.text(name.x, name.y, tr(tab.label()), color);
            }
        }
        let x = INSET + HEAD + GAP;
        painter.text_fitted(x, INSET + LINE + 5, self.tab.about(), right - x, theme::TEXT_MUTED, Weight::Regular);
    }

    /// The lines about the versions.
    fn paint_rows(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        let (area, lines) = (layout.rows, self.rows());
        // What the lines say does not move when the second one gets another name.
        let names = lines.iter().map(|row| row.name).chain([tr("Version before")]);
        let names = names.map(font::text_width).max().unwrap_or(0) + NAMES_GAP;
        for (index, row) in lines.iter().enumerate() {
            let y = area.y + index as i32 * ROW + (ROW - CELL_HEIGHT) / 2;
            painter.text(area.x, y, row.name, theme::TEXT_MUTED);
            let beside = layout.buttons.iter().find(|(act, _)| Some(*act) == row.act);
            let end = beside.map_or(area.right(), |(_, rect)| rect.x - GAP);
            painter.text_fitted(area.x + names, y, &row.value, end - area.x - names, theme::TEXT, Weight::Regular);
        }
        painter.fill(Rect::new(area.x, layout.panel.y - GAP, area.w, 1), theme::DIVIDER);
    }

    /// The box, the programs, and why nothing can be done with them, if that is so.
    fn paint_list(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        self.programs.field.paint(painter);
        let area = layout.list;
        let has_keyboard = self.programs.place == Place::List;
        let frame = if has_keyboard { theme::ACCENT_MARK } else { theme::BORDER };
        painter.panel(area, theme::RADIUS_CONTROL, theme::SURFACE, frame);
        if self.programs.shown.is_empty() {
            let why = match self.programs.field.is_empty() {
                true => tr("There are no programs in the catalogue yet."),
                false => tr("No program has that in its name or in what it is about."),
            };
            let room = area.w - 2 * GAP;
            painter.text_fitted(area.x + GAP, area.y + GAP, why, room, theme::TEXT_MUTED, Weight::Regular);
        }
        let inside = area.inset(FRAME);
        let width = inside.w - if self.programs.bar.needed() { theme::SCROLLBAR } else { 0 };
        for index in 0..self.visible_rows() {
            let row = self.programs.top + index;
            let Some(line) = self.programs.line(row) else { break };
            let place = Rect::new(inside.x, inside.y + index as i32 * PROGRAM, width, PROGRAM);
            if row == self.programs.cursor {
                painter.round(place, theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.programs.hover == Some(row) {
                painter.round(place, theme::RADIUS_CONTROL, theme::HOVER);
            }
            paint_program(painter, place, line);
        }
        self.programs.bar.paint(painter, false);
        if let Some(why) = self.why_nothing_can_be_begun() {
            let y = area.bottom() + GAP + (theme::CONTROL_HEIGHT - CELL_HEIGHT) / 2;
            painter.text_fitted(area.x, y, why, area.w, theme::TEXT_MUTED, Weight::Regular);
        }
    }
}

/// A program: its picture, its name with the version and how it stands, and what it is about.
fn paint_program(painter: &mut Painter<'_, '_>, place: Rect, line: &Line) {
    painter.icon(line.icon, icons::LARGE, place.x + SIDE, place.y + (place.h - LARGE) / 2, theme::TEXT);
    let x = place.x + SIDE + LARGE + GAP;
    let right = place.right() - GAP;
    let about = match line.standing {
        Standing::Gone => tr("It is not in the catalogue, so nobody can say whether there is a newer version."),
        _ => &line.about,
    };
    let lines = if about.is_empty() { 1 } else { 2 };
    let y = place.y + (place.h - lines * CELL_HEIGHT) / 2;
    let (standing, color) = match &line.standing {
        Standing::New(bytes) => (locale().size(*bytes), theme::TEXT_MUTED),
        Standing::Installed => (tr("installed").into(), theme::TEXT_MUTED),
        Standing::Newer(version) => (tf!("{version} available", version = version), theme::TEXT),
        Standing::Gone => (tr("installed").into(), theme::TEXT_MUTED),
    };
    let standing_x = right - font::text_width(&standing);
    if matches!(line.standing, Standing::Newer(_)) {
        painter.bold(standing_x, y, &standing, color);
    } else {
        painter.text(standing_x, y, &standing, color);
    }
    let room = standing_x - GAP - x;
    let name_end = painter.text_fitted(x, y, &line.name, room, theme::TEXT, Weight::Bold);
    let version_x = name_end + CELL_W as i32;
    let room = standing_x - GAP - version_x;
    if room >= font::text_width(&line.version) {
        painter.text(version_x, y, &line.version, theme::TEXT_MUTED);
    }
    painter.text_fitted(x, y + CELL_HEIGHT, about, right - x, theme::TEXT_MUTED, Weight::Regular);
}

fn paint_panel(painter: &mut Painter<'_, '_>, area: Rect, panel: &Panel) {
    let mut y = area.y;
    if !panel.heading.is_empty() {
        let mut x = area.x;
        if panel.is_warning {
            painter.icon(Icon::Warning, icons::SMALL, x, y + (CELL_HEIGHT - SMALL) / 2, theme::ACCENT);
            x += SMALL + 8;
        }
        painter.text_fitted(x, y, &panel.heading, area.right() - x, theme::TEXT, Weight::Bold);
        y += LINE + 6;
    }
    if let Some((done, all)) = panel.bar {
        let bar = Rect::new(area.x, y + 6, area.w, BAR);
        painter.round(bar, BAR / 2, theme::DIVIDER);
        let filled = (bar.w as u64 * done.min(all)).checked_div(all).unwrap_or(0) as i32;
        if filled > 0 {
            painter.round(Rect::new(bar.x, bar.y, filled.max(BAR), bar.h), BAR / 2, theme::ACCENT_MARK);
        }
        y = bar.bottom() + 10;
    }
    if !panel.status.is_empty() {
        painter.text_fitted(area.x, y, &panel.status, area.w, theme::TEXT_MUTED, Weight::Regular);
        y += LINE;
    }
    if !panel.facts.is_empty() {
        let names = panel.facts.iter().map(|fact| font::text_width(fact.name)).max().unwrap_or(0) + NAMES_GAP;
        for Fact { name, value, is_sure } in &panel.facts {
            painter.text(area.x, y, name, theme::TEXT_MUTED);
            let mut x = area.x + names;
            if *is_sure {
                painter.icon(Icon::Shield, icons::SMALL, x, y + (CELL_HEIGHT - SMALL) / 2, theme::TEXT);
                x += SMALL + 4;
            }
            painter.text_fitted(x, y, value, area.right() - x, theme::TEXT, Weight::Regular);
            y += FACT;
        }
        y += 6;
    }
    if !panel.text.is_empty() {
        let mut x = area.x;
        if panel.text_warns {
            painter.icon(Icon::Warning, icons::SMALL, x, y + (CELL_HEIGHT - SMALL) / 2, theme::ACCENT);
            x += SMALL + 8;
        }
        let room = ((area.bottom() - y) / LINE).max(1) as usize;
        for line in lines(&panel.text, cells(area.right() - x), room) {
            painter.text(x, y, &line, theme::TEXT);
            y += LINE;
        }
    }
}

/// A text in lines of so many characters. What does not fit into so many lines ends in dots.
fn lines(text: &str, columns: usize, room: usize) -> Vec<String> {
    let mut lines = widgets::wrap(text, columns);
    if lines.len() > room {
        lines.truncate(room);
        if let Some(last) = lines.last_mut() {
            let kept: String = last.chars().take(columns.saturating_sub(3)).collect();
            *last = alloc::format!("{}...", kept.trim_end());
        }
    }
    lines
}
