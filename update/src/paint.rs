//! What the page looks like: its name, the lines about the versions, and below them what
//! there is to say, with the buttons at the bottom.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{self, CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::tr;
use duffos_sdk::programs;

use super::updates::{Act, Fact, Page, Panel};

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

/// How many characters fit into so much room.
fn cells(width: i32) -> usize {
    (width / CELL_W as i32).max(1) as usize
}

/// Where everything is.
struct Layout {
    /// The first of the lines about the versions.
    rows: Rect,
    /// What there is to say.
    panel: Rect,
    buttons: Vec<(Act, Rect)>,
}

impl Page {
    fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let rows = Rect::new(INSET, INSET + HEAD + HEAD_GAP, width - 2 * INSET, ROW);
        let count = (self.rows().len() as i32).max(ROWS_AT_LEAST);
        let top = rows.y + count * ROW + 2 * GAP;
        let line = height - INSET - theme::CONTROL_HEIGHT;
        let panel = Rect::new(INSET, top, rows.w, (line - GAP - top).max(0));

        let acts = self.acts();
        let mut buttons = Vec::new();
        if let Some(act) = acts.row {
            // It is beside the second line, a little higher than that is.
            let width = widgets::button_width(tr(act.label()));
            let y = rows.y + ROW + (ROW - theme::CONTROL_HEIGHT) / 2;
            buttons.push((act, Rect::new(rows.right() - width, y, width, theme::CONTROL_HEIGHT)));
        }
        if let Some(act) = acts.left {
            buttons.push((act, Rect::new(INSET, line, widgets::button_width(tr(act.label())), theme::CONTROL_HEIGHT)));
        }
        let labels: Vec<&str> = acts.right.iter().map(|act| tr(act.label())).collect();
        buttons.extend(acts.right.iter().copied().zip(widgets::button_rects(&labels, rows.right(), line)));
        Layout { rows, panel, buttons }
    }

    /// The button at this place.
    pub fn act_at(&self, x: i32, y: i32) -> Option<Act> {
        self.layout().buttons.iter().find(|(_, rect)| rect.contains(x, y)).map(|(act, _)| *act)
    }

    pub fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let Layout { rows, panel, buttons } = self.layout();

        let icon = Icon::from_description(programs::UPDATE_ICON).unwrap_or(Icon::Info);
        painter.icon(icon, icons::HUGE, INSET, INSET, theme::TEXT);
        let x = INSET + HEAD + GAP;
        let room = rows.right() - x;
        painter.text_fitted(x, INSET - 2, tr("Updates"), room, theme::TEXT, Weight::Bold);
        let about = tr("New versions of DuffOS, and the way back");
        painter.text_fitted(x, INSET + LINE - 2, about, room, theme::TEXT_MUTED, Weight::Regular);

        let lines = self.rows();
        // What the lines say does not move when the second one gets another name.
        let names = lines.iter().map(|(name, _)| *name).chain([tr("Version before")]);
        let names = names.map(font::text_width).max().unwrap_or(0) + NAMES_GAP;
        for (index, (name, value)) in lines.iter().enumerate() {
            let y = rows.y + index as i32 * ROW + (ROW - CELL_HEIGHT) / 2;
            painter.text(rows.x, y, name, theme::TEXT_MUTED);
            let beside = buttons.first().filter(|(_, rect)| index == 1 && rect.y < panel.y);
            let end = beside.map_or(rows.right(), |(_, rect)| rect.x - GAP);
            painter.text_fitted(rows.x + names, y, value, end - rows.x - names, theme::TEXT, Weight::Regular);
        }
        painter.fill(Rect::new(rows.x, panel.y - GAP, rows.w, 1), theme::DIVIDER);

        paint_panel(&mut painter, panel, &self.panel());

        let first = self.acts().right.first().copied();
        for (act, rect) in buttons {
            // Where there is nothing else to be done, taking a file is what one has come for.
            let is_first = first.map_or(act == Act::FromFile, |first| act == first);
            let look = if is_first && act != Act::Cancel { Look::Primary } else { Look::Plain };
            let touch = Touch::new(self.hover == Some(act), self.pressed == Some(act))
                .focused(self.focus == act)
                .disabled(self.is_stopping());
            widgets::button(&mut painter, rect, tr(act.label()), look, touch);
        }
        if self.takes == Some(true) {
            painter.stroke(bounds.inset(3), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
    }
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
