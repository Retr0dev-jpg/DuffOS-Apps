//! Where everything is on the page "Firewall", and how it looks.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::firewall::Here;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::{shown, t, tf, tr, tr_name};
use duffos_sdk::net::words::Amount;
use duffos_sdk::permissions::{Stand, Whose, Word};
use duffos_sdk::servers::{About, Mode, Program};
use duffos_sdk::users;

use super::{Firewall, HIGH_ROW, Part, Place, Row, TALL_ROW, View, Wide, words};
use crate::list::{Marks, Spot};

/// Height of the two rows above the lists, for the mode and for the network, and the room between them.
const TOP_ROW: i32 = 38;
const TOP_GAP: i32 = 6;
/// Where the names of the lists are, and the list below them.
const VIEWS_TOP: i32 = 2 * (TOP_ROW + TOP_GAP) + 8;
const LIST_TOP: i32 = VIEWS_TOP + 28;
/// Room between two of these names, and the line below the one that shows.
const VIEW_GAP: i32 = 22;
const VIEW_LINE: i32 = 2;
/// Height of what stands above everything else of a program, and of one of its wide switches.
const HEAD: i32 = 44;
const WIDE_ROW: i32 = 28;
/// Room between two things, and between a text and what stands at the right of it.
const GAP: i32 = 10;
const TEXT_GAP: i32 = 12;
/// Where the text begins behind a picture.
const BESIDE_ICON: i32 = icons::SMALL as i32 + 8;
/// Height of the button in a row, and the room between that and the switch before it.
const ROW_BUTTON: i32 = 28;
const SWITCH_GAP: i32 = 8;

const CHANGE: &str = t!("Change");
const CLEAR: &str = t!("Clear");
const END: &str = t!("End|connection");
const ALLOW: &str = t!("Allow");
const BLOCK: &str = t!("Block");
const ALLOWED_NOW: &str = t!("allowed now");
const FOR_EVERYBODY: &str = t!("For everybody on this computer");

/// The switch at the right end of something.
fn knob(row: Rect) -> Rect {
    let (width, height) = widgets::SWITCH_SIZE;
    Rect::new(row.right() - width, row.y + (row.h - height) / 2, width, height)
}

/// Paints two lines of text with a picture before them, and what is above the one line that there may be.
fn paint_lines(painter: &mut Painter<'_, '_>, row: Rect, icon: Icon, lines: [&str; 2], right: i32) {
    let side = icons::SMALL as i32;
    painter.icon(icon, icons::SMALL, row.x - BESIDE_ICON, row.y + (row.h - side) / 2, theme::TEXT);
    let room = right - TEXT_GAP - row.x;
    let top = row.y + (row.h - 34) / 2;
    painter.text_fitted(row.x, top, lines[0], room, theme::TEXT, Weight::Regular);
    painter.text_fitted(row.x, top + 18, lines[1], room, theme::TEXT_MUTED, Weight::Regular);
}

/// The same with an address that needs the whole width of the row, over what stands at its right, and what does not fit there
/// in the next line.
fn paint_high(painter: &mut Painter<'_, '_>, row: Rect, icon: Icon, lines: [&str; 2], right: i32) {
    let side = icons::SMALL as i32;
    painter.icon(icon, icons::SMALL, row.x - BESIDE_ICON, row.y + (row.h - side) / 2, theme::TEXT);
    let (first, rest) = words::broken(lines[0], letters_in(row.w));
    let mut y = row.y + 5;
    painter.text(row.x, y, first, theme::TEXT);
    for (line, color) in [(rest, theme::TEXT), (lines[1], theme::TEXT_MUTED)] {
        if !line.is_empty() {
            y += 18;
            painter.text_fitted(row.x, y, line, right - TEXT_GAP - row.x, color, Weight::Regular);
        }
    }
}

/// How many letters fit side by side.
fn letters_in(room: i32) -> usize {
    (room / CELL_W as i32).max(8) as usize
}

/// The name of a server in one line. Of a long one its end is seen: that says whose it is.
fn fitted(text: &str, room: i32) -> String {
    widgets::shortened(text, letters_in(room))
}

impl Firewall {
    // --- Layout -------------------------------------------------------------

    /// The line of the box for everybody.
    fn everybody_line(area: Rect) -> Rect {
        let width = (widgets::TICK_BOX + 8 + font::text_width(tr(FOR_EVERYBODY))).min(area.w);
        Rect::new(area.x, area.bottom() - widgets::TICK_LINE, width, widgets::TICK_LINE)
    }

    /// The line with the field for a server and its two buttons.
    fn server_line(area: Rect) -> Rect {
        let bottom = if users::has_accounts() { Self::everybody_line(area).y - GAP } else { area.bottom() };
        Rect::new(area.x, bottom - theme::CONTROL_HEIGHT, area.w, theme::CONTROL_HEIGHT)
    }

    fn server_buttons(area: Rect) -> [Rect; 2] {
        let line = Self::server_line(area);
        let width = |label| widgets::button_width(tr(label));
        let block = Rect::new(line.right() - width(BLOCK), line.y, width(BLOCK), line.h);
        [Rect::new(block.x - 8 - width(ALLOW), line.y, width(ALLOW), line.h), block]
    }

    pub(super) fn field_rect(area: Rect) -> Rect {
        let line = Self::server_line(area);
        Rect::new(line.x, line.y, Self::server_buttons(area)[0].x - 8 - line.x, line.h)
    }

    pub(super) fn list_rect(&self, area: Rect) -> Rect {
        let (top, bottom) = match self.inside {
            // So that four rows fit at the size the window opens with, and three on the smallest screen.
            Some(_) => (area.y + HEAD + 2 * WIDE_ROW + 2, Self::server_line(area).y - GAP + 4),
            None => (area.y + LIST_TOP, area.bottom()),
        };
        Rect::new(area.x, top, area.w, (bottom - top).max(TALL_ROW + 2))
    }

    /// The row about the mode, and the one about the network.
    fn top_row(area: Rect, index: i32) -> Rect {
        Rect::new(area.x, area.y + index * (TOP_ROW + TOP_GAP), area.w, TOP_ROW)
    }

    fn wide_row(area: Rect, wide: Wide) -> Rect {
        let index = if wide == Wide::Internet { 0 } else { 1 };
        Rect::new(area.x, area.y + HEAD + index * WIDE_ROW, area.w, WIDE_ROW)
    }

    /// The names of the lists, each as wide as its name.
    fn views(area: Rect) -> [(View, Rect); 3] {
        let mut x = area.x;
        View::ALL.map(|view| {
            let name = Rect::new(x, area.y + VIEWS_TOP, font::text_width(tr(view.title())), CELL_H as i32);
            x = name.right() + VIEW_GAP;
            (view, name)
        })
    }

    /// Everything but the list that can be used, each with its place.
    pub(super) fn controls(&self, area: Rect) -> Vec<(Part, Rect)> {
        let mut controls = Vec::new();
        if self.inside.is_some() {
            let side = theme::CONTROL_HEIGHT;
            controls.push((Part::Back, Rect::new(area.x, area.y, side, side)));
            controls.extend(Wide::ALL.map(|wide| (Part::Wide(wide), Self::wide_row(area, wide))));
            controls.push((Part::Server, Self::field_rect(area)));
            let [allow, block] = Self::server_buttons(area);
            controls.extend([(Part::Allow, allow), (Part::Block, block)]);
            if users::has_accounts() {
                controls.push((Part::Everybody, Self::everybody_line(area)));
            }
            return controls;
        }
        let mode = Self::top_row(area, 0);
        let width = widgets::button_width(tr(CHANGE));
        let button = Rect::new(mode.right() - width, mode.y + (mode.h - theme::CONTROL_HEIGHT) / 2, width, theme::CONTROL_HEIGHT);
        controls.push((Part::Mode, button));
        if self.now.network().is_some_and(|here| here.place.is_some()) {
            controls.push((Part::Home, Self::top_row(area, 1)));
        }
        // A name can be pressed a little beside it as well.
        controls.extend(Self::views(area).map(|(view, name)| (Part::View(view), name.inset(-5))));
        if self.view == View::KeptOut && !self.now.kept_out.is_empty() {
            let width = widgets::button_width(tr(CLEAR));
            let y = area.y + VIEWS_TOP + (CELL_H as i32 - ROW_BUTTON) / 2 - 1;
            controls.push((Part::Clear, Rect::new(area.right() - width, y, width, ROW_BUTTON)));
        }
        controls
    }

    /// The button in a row, if it has one.
    pub(super) fn button_in(&self, row: usize) -> Option<Rect> {
        let inside = self.list.inside(row);
        let width = match (&self.inside, self.view) {
            (Some(_), _) => {
                let (program, rules) = (self.chosen()?, self.rules());
                self.can_remove(program, rules.get(row)?).then_some(ROW_BUTTON)?
            }
            (None, View::Programs) => return None,
            (None, View::Connections) => widgets::button_width(tr(END)),
            (None, View::KeptOut) => {
                (!self.is_let_through(self.now.kept_out.get(row)?)).then(|| widgets::button_width(tr(ALLOW)))?
            }
        };
        Some(Self::at_the_right(inside, width, self.is_high(row)))
    }

    /// Where something as high as a button stands in a row: below an address that has the first line for itself.
    fn at_the_right(row: Rect, width: i32, is_high: bool) -> Rect {
        let y = if is_high { row.bottom() - ROW_BUTTON - 4 } else { row.y + (row.h - ROW_BUTTON) / 2 };
        Rect::new(row.right() - width, y, width, ROW_BUTTON)
    }

    /// What stands in each row, where that is an address of sixteen bytes and nothing else says who that is.
    fn long_names(&self) -> Vec<Option<String>> {
        match (&self.inside, self.view) {
            (Some(_), _) => self.rules().into_iter().map(words::long_subject).collect(),
            (None, View::Programs) => Vec::new(),
            (None, View::Connections) => {
                let connections = self.now.connections.iter();
                connections.map(|one| (one.open.is_none() && words::is_long(&one.to)).then(|| words::of_connection(one))).collect()
            }
            (None, View::KeptOut) => {
                self.now.kept_out.iter().map(|kept| words::is_long(&kept.to).then(|| words::of_kept_out(kept))).collect()
            }
        }
    }

    /// Whether the address in this row has the first line for itself.
    fn is_high(&self, row: usize) -> bool {
        self.high.get(row).is_some_and(|is_high| *is_high)
    }

    /// Finds out which addresses do not fit beside what stands at the right of them, and makes room for them. Every row is as high as
    /// those then.
    pub(super) fn make_room(&mut self) {
        self.high.clear();
        let names = self.long_names();
        // Beside the widest thing. The bar may only come with the higher rows.
        let at_the_right = match (&self.inside, self.view) {
            (Some(_), _) => ROW_BUTTON + SWITCH_GAP + widgets::SWITCH_SIZE.0,
            (None, View::Connections) => widgets::button_width(tr(END)),
            (None, _) => widgets::button_width(tr(ALLOW)).max(font::text_width(tr(ALLOWED_NOW))),
        };
        let letters = letters_in(self.list.narrowest() - at_the_right - TEXT_GAP);
        self.high = names.iter().map(|name| name.as_ref().is_some_and(|name| name.chars().count() > letters)).collect();
        self.list.set_row(if self.high.contains(&true) { HIGH_ROW } else { TALL_ROW });
    }

    // --- Painting ---------------------------------------------------------------

    fn paint_mode(&self, painter: &mut Painter<'_, '_>, area: Rect, right: i32) {
        let row = Self::top_row(area, 0);
        let icon = if self.now.mode == Mode::Blocked { Icon::NetworkBlocked } else { Icon::Firewall };
        let (title, about) = words::of_mode(self.now.mode);
        let row = Rect::new(row.x + BESIDE_ICON, row.y, row.w - BESIDE_ICON, row.h);
        paint_lines(painter, row, icon, [tr(title), tr(about)], right);
    }

    fn paint_network(&self, painter: &mut Painter<'_, '_>, area: Rect, touch: Touch) {
        let row = Self::top_row(area, 1);
        let texts = Rect::new(row.x + BESIDE_ICON, row.y, row.w - BESIDE_ICON, row.h);
        let Some(here) = self.now.network() else {
            let lines = [tr("The computer is in no network."), tr("Here it is said whether one is at home.")];
            paint_lines(painter, texts, Icon::NetworkNone, lines, row.right());
            return;
        };
        let Here { place: Some(_), is_home, .. } = here else {
            let title = tf!("Public network ({addresses})", addresses = words::addresses(here));
            paint_lines(painter, texts, Icon::Network, [&title, words::of_network(here)], row.right());
            return;
        };
        let knob = knob(row);
        widgets::switch(painter, knob, *is_home, touch);
        let title = tf!("Home network ({addresses})", addresses = words::addresses(here));
        paint_lines(painter, texts, Icon::Home, [&title, words::of_network(here)], knob.x);
    }

    fn paint_views(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        for (view, name) in Self::views(place.area()) {
            if view == self.view {
                painter.bold(name.x, name.y, tr(view.title()), theme::TEXT);
                painter.fill(Rect::new(name.x, name.bottom() + 3, name.w, VIEW_LINE), theme::ACCENT_MARK);
                if place.keyboard_on() == Some(Part::Views) {
                    painter.stroke(name.inset(-6), theme::RADIUS_CONTROL, theme::ACCENT_MARK);
                }
            } else {
                let color = if place.is_over(Part::View(view)) { theme::TEXT } else { theme::TEXT_MUTED };
                painter.text(name.x, name.y, tr(view.title()), color);
            }
        }
    }

    fn icon_of_program(program: &Program) -> Icon {
        if program.version.is_some() { Icon::Package } else { Icon::Program }
    }

    /// What there is to say of a program besides its rules.
    fn about_program(program: &Program) -> String {
        if matches!(program.stand(Word::Network), Stand::No | Stand::NoForAll) {
            return String::from(tr("It may not use the network at all."));
        }
        match &program.traffic {
            Some(traffic) if traffic.has_rules_for_now => String::from(tr("Some answers hold until it ends.")),
            Some(traffic) => {
                let (sent, received) = (Amount(traffic.sent), Amount(traffic.received));
                tf!("Sent {sent}, received {received}", sent = shown(&sent), received = shown(&received))
            }
            None => String::from(tr("It has not used the network yet.")),
        }
    }

    fn paint_program(painter: &mut Painter<'_, '_>, row: Rect, program: &Program) {
        let side = icons::SMALL as i32;
        let arrow = row.right() - side;
        painter.icon(Icon::ChevronRight, icons::SMALL, arrow, row.y + (row.h - side) / 2, theme::TEXT_MUTED);
        let count = [Whose::User, Whose::Computer].map(|whose| program.rules_of(whose).all().len()).into_iter().sum();
        let count = match count {
            0 => String::new(),
            1 => String::from(tr("1 rule")),
            count => tf!("{count} rules", count = count),
        };
        let count_x = arrow - 8 - font::text_width(&count);
        painter.text(count_x, text_y(row), &count, theme::TEXT_MUTED);
        let lines = [tr_name(&program.name), &Self::about_program(program)];
        paint_lines(painter, row, Self::icon_of_program(program), lines, count_x);
    }

    fn paint_rule(&self, painter: &mut Painter<'_, '_>, index: usize, row: Rect, about: &About, touch: [Touch; 2]) {
        let Some(program) = self.chosen() else {
            return;
        };
        let stand = self.stand(program, about);
        let (button, is_high) = (self.button_in(index), self.is_high(index));
        let place = Self::at_the_right(row, ROW_BUTTON, is_high);
        if let Some(button) = button {
            widgets::icon_button(painter, button, Icon::Close, touch[1]);
        }
        let knob = knob(Rect::new(row.x, place.y, place.x - SWITCH_GAP - row.x, place.h));
        let is_fixed = stand == Stand::NoForAll;
        widgets::switch(painter, knob, stand == Stand::Yes, if is_fixed { Touch::default() } else { touch[0] });
        // One of an administrator, among those of the user.
        let is_of_others = !self.for_everybody && button.is_none();
        let icon = if is_of_others { Icon::Users } else { words::icon_of(about) };
        let room = knob.x - TEXT_GAP - row.x;
        let (subject, rule) = (words::subject(about), words::of_rule(about, stand, letters_in(room)));
        if is_high {
            paint_high(painter, row, icon, [&subject, &rule], knob.x);
        } else {
            paint_lines(painter, row, icon, [&fitted(&subject, room), &rule], knob.x);
        }
    }

    /// Paints what is about one of the wide switches.
    fn paint_wide(&self, painter: &mut Painter<'_, '_>, row: Rect, wide: Wide, program: &Program, touch: Touch) {
        let about = wide.about();
        let stand = self.stand(program, &about);
        let may_unsaid = program.comes_with_the_system;
        let knob = knob(row);
        let is_fixed = stand == Stand::NoForAll;
        let is_on = stand == Stand::Yes || stand == Stand::Open && may_unsaid;
        widgets::switch(painter, knob, is_on, if is_fixed { Touch::default() } else { touch });
        let side = icons::SMALL as i32;
        painter.icon(words::icon_of(&about), icons::SMALL, row.x + 6, row.y + (row.h - side) / 2, theme::TEXT);
        let how = match stand {
            Stand::Yes => tr("allowed"),
            Stand::No => tr("blocked"),
            Stand::NoForAll => tr("blocked for everybody"),
            Stand::Open if self.for_everybody => tr("each user decides"),
            Stand::Open if may_unsaid => tr("allowed"),
            Stand::Open if self.now.mode == Mode::Allowed => tr("only what is below"),
            Stand::Open => tr("you are asked"),
        };
        let x = row.x + 6 + BESIDE_ICON;
        let end = painter.text(x, text_y(row), &words::subject(&about), theme::TEXT);
        let how_x = (knob.x - TEXT_GAP - font::text_width(how)).max(end + TEXT_GAP);
        painter.text_fitted(how_x, text_y(row), how, knob.x - TEXT_GAP - how_x, theme::TEXT_MUTED, Weight::Regular);
    }

    /// The name of the program that the page is about, and its wide switches.
    fn paint_head(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let Some(program) = self.chosen() else {
            return;
        };
        let area = place.area();
        let x = area.x + theme::CONTROL_HEIGHT + GAP;
        painter.icon(Self::icon_of_program(program), icons::SMALL, x, area.y + 6, theme::TEXT);
        let x = x + BESIDE_ICON;
        painter.text_fitted(x, area.y, tr_name(&program.name), area.right() - x, theme::TEXT, Weight::Bold);
        let about = Self::about_program(program);
        painter.text_fitted(x, area.y + 18, &about, area.right() - x, theme::TEXT_MUTED, Weight::Regular);
        for wide in Wide::ALL {
            self.paint_wide(painter, Self::wide_row(area, wide), wide, program, place.touch(Part::Wide(wide)));
        }
    }

    /// What stands in a list without rows.
    fn nothing(&self) -> &'static str {
        match (&self.inside, self.view) {
            (Some(_), _) => tr("There is no rule yet. Servers that you say yes or no to are listed here."),
            (None, View::Programs) => tr("No program uses the network."),
            (None, View::Connections) => tr("No program has a connection."),
            (None, View::KeptOut) => tr("Nothing was kept out."),
        }
    }

    pub(super) fn paint_all(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        if self.inside.is_some() {
            self.paint_head(painter, place);
        } else {
            self.paint_network(painter, area, place.touch(Part::Home));
            self.paint_views(painter, place);
        }
        let over = place.over(|part| match part {
            Part::InList(spot) => Some(spot),
            Part::InRow(row) => Some(Spot::Row(row)),
            _ => None,
        });
        let marks = Marks { focused: place.keyboard_on() == Some(Part::List), over, chosen: None };
        let rules = self.rules();
        self.list.paint(painter, &marks, |painter, index, row| {
            let button = self.button_in(index);
            let touch = place.touch(Part::InRow(index));
            let room = button.map_or(row.right(), |button| button.x) - TEXT_GAP - row.x;
            match (&self.inside, self.view) {
                (Some(_), _) => {
                    let on_switch = Touch::new(place.is_over(Part::InList(Spot::Row(index))), false);
                    self.paint_rule(painter, index, row, rules[index], [on_switch, touch]);
                }
                (None, View::Programs) => Self::paint_program(painter, row, &self.all()[index]),
                (None, View::Connections) => {
                    let connection = &self.now.connections[index];
                    let to = words::of_connection(connection);
                    let icon = words::icon(connection.has_come_in || connection.open.is_some(), connection.to.is_local);
                    let about = words::about_connection(connection, self.now.is_home());
                    if self.is_high(index) {
                        paint_high(painter, row, icon, [&to, &about], row.x + room + TEXT_GAP);
                    } else {
                        paint_lines(painter, row, icon, [&fitted(&to, room), &about], row.x + room + TEXT_GAP);
                    }
                    if let Some(button) = button {
                        widgets::button(painter, button, tr(END), Look::Plain, touch);
                    }
                }
                (None, View::KeptOut) => {
                    let kept = &self.now.kept_out[index];
                    let is_allowed = tr(ALLOWED_NOW);
                    let room = if button.is_some() { room } else { room - font::text_width(is_allowed) };
                    let (what, about) = (words::of_kept_out(kept), words::about_kept_out(kept));
                    let icon = words::icon(kept.has_come_in, kept.to.is_local);
                    let is_high = self.is_high(index);
                    if is_high {
                        paint_high(painter, row, icon, [&what, &about], row.x + room + TEXT_GAP);
                    } else {
                        paint_lines(painter, row, icon, [&fitted(&what, room), &about], row.x + room + TEXT_GAP);
                    }
                    match button {
                        Some(button) => widgets::button(painter, button, tr(ALLOW), Look::Plain, touch),
                        None => {
                            let place = Self::at_the_right(row, font::text_width(is_allowed), is_high);
                            painter.text(place.x, text_y(place), is_allowed, theme::TEXT_MUTED);
                        }
                    }
                }
            }
        });
        if self.count() == 0 {
            let list = self.list.rect();
            let columns = ((list.w - 24) / CELL_W as i32).max(1) as usize;
            for (line, words) in (0..).zip(widgets::wrap(self.nothing(), columns)) {
                painter.text(list.x + 12, list.y + 12 + line * 20, &words, theme::TEXT_MUTED);
            }
        }
        for (part, rect) in self.controls(area) {
            let touch = place.touch(part);
            match part {
                Part::Back => widgets::icon_button(painter, rect, Icon::Back, touch),
                Part::Mode => {
                    self.paint_mode(painter, area, rect.x);
                    widgets::button(painter, rect, tr(CHANGE), Look::Plain, touch);
                }
                Part::Clear => widgets::button(painter, rect, tr(CLEAR), Look::Plain, touch),
                Part::Server => self.server.paint(painter),
                Part::Allow => widgets::button(painter, rect, tr(ALLOW), Look::Plain, touch),
                Part::Block => widgets::button(painter, rect, tr(BLOCK), Look::Plain, touch),
                Part::Everybody => {
                    let words = tr(FOR_EVERYBODY);
                    widgets::tick_box(painter, rect, rect.right(), words, self.for_everybody, touch.hovered, touch.focused);
                }
                Part::List | Part::InList(_) | Part::InRow(_) | Part::Views | Part::View(_) | Part::Home | Part::Wide(_) => {}
            }
        }
    }

    // --- For the automated tests --------------------------------------------------

    /// A row in a few words.
    pub(super) fn row_told(&self, row: &Row) -> String {
        match row {
            Row::Program(place) => {
                let program = self.all().iter().find(|program| program.place == *place);
                program.map_or_else(String::new, |program| program.name.clone())
            }
            Row::Connection(number) => {
                let connection = self.now.connections.iter().find(|connection| connection.number == *number);
                connection.map_or_else(String::new, |connection| {
                    let other = connection.to.shown().unwrap_or_else(|| alloc::format!("port {}", connection.local_port));
                    let way = match (connection.open, connection.has_come_in) {
                        (Some(_), _) => "at",
                        (None, true) => "from",
                        (None, false) => "to",
                    };
                    alloc::format!("{} {way} {other}", connection.name)
                })
            }
            Row::KeptOut { rules, to, has_come_in, .. } => {
                let kept = self.now.kept_out.iter().find(|kept| super::row_of(kept) == *row);
                let name = kept.map_or(rules.as_str(), |kept| &kept.name);
                let times = kept.map_or(0, |kept| kept.times);
                let state = if kept.is_some_and(|kept| self.is_let_through(kept)) { " (allowed now)" } else { "" };
                let way = if *has_come_in { "from" } else { "to" };
                alloc::format!("{name} {way} {} x{times}{state}", to.shown().unwrap_or_default())
            }
            Row::Rule(about) => {
                let stand = self.chosen().map_or(Stand::Open, |program| self.stand(program, about));
                let whose = if self.chosen().is_some_and(|program| self.can_remove(program, about)) { "" } else { " (of an administrator)" };
                let rule = alloc::format!("{}", duffos_sdk::servers::Rule { allows: true, about: about.clone() });
                alloc::format!("{} {}{whose}", rule.trim_start_matches("allow "), super::stand_told(stand))
            }
        }
    }
}
