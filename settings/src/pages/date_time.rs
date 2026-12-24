//! The page "Date and time" of Settings: whether the clock goes by the time
//! from the network, the clock itself, and the zone it stands in.
//!
//! While the network says what time it is, the page shows it. Without that it
//! has five fields, and "Set" writes what they hold into the clock of the
//! computer. The fields go with the clock until one of them is changed, and
//! the line below them says the date in words, so that nobody takes the day
//! for the month.
//!
//! The zone is one of a list. "Automatic" is the one the computer's own clock
//! is ahead of universal time by. There are no rules for summer time yet: who
//! lives where the clocks are changed takes the next zone for the summer, and
//! the page says so where a zone of the list is chosen.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look, TextField};
use duffos_sdk::lang::{Word, locale, shown, t, tf, tr};
use duffos_sdk::net::{self, ZONES, Zone};
use duffos_sdk::registry::Value;
use duffos_sdk::registry::network::{self as stored, Network};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::time::{self, Date, DateTime};
use duffos_sdk::{Error, rights};

use super::language::moment;
use super::network::{TIME_WISH, stored_network, time_words_of, write};
use crate::list::{List, Marks, ROW, Spot};
use crate::page::{self, Press, activates};
use crate::switch::{self, SWITCH_ROW, yes_no};

/// The picture of the page: a clock, in lines.
const ICON: &str = "tint ring 32 32 25 5, line 32 17 32 33 5, line 32 33 43 39 5";
/// How often the page looks at the clock.
const REFRESH_MS: u64 = 1000;
/// Height of the row with the fields, and of the clock with the line below.
const FIELD_ROW: i32 = theme::CONTROL_HEIGHT + 8;
const CLOCK: i32 = FIELD_ROW + 16 + 14;
/// Height of the heading above the list of zones, and of the line below it.
const HEADING: i32 = 22;
const REMARK: i32 = 8 + 16;
/// Width of a field for two digits and of the one for the year.
const TWO_DIGITS: i32 = 40;
const YEAR: i32 = 56;
/// Room for the sign between two fields, and between the date and the time.
const SIGN: i32 = 8;
const BETWEEN: i32 = 10;
/// The button that sets the clock.
const SET: &str = t!("Set|value");
/// What the first row of the zones is called.
const AUTOMATIC: &str = t!("Automatic|zone");
/// The years the clock can be set to.
const YEARS: (u16, u16) = (2000, 2099);

/// What the keyboard can be on, and the pointer over, on this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The switch: the clock goes by the time from the network.
    FromNetwork,
    Day,
    Month,
    Year,
    Hour,
    Minute,
    /// The button that sets the clock.
    Set,
    /// The list of the zones.
    Zones,
    /// A row of it, under the pointer, or its scroll bar; row 0 is
    /// "Automatic".
    Zone(Spot),
}

type Place<'a> = page::Place<'a, Part>;

/// The fields, in the order of Tab.
const FIELDS: [Part; 5] = [Part::Day, Part::Month, Part::Year, Part::Hour, Part::Minute];

pub struct DateAndTime {
    /// What the registry has about the time and the network.
    stored: Network,
    /// Where the time comes from, in the words of the page "Network".
    source: String,
    /// What the clock showed when it was last looked at.
    now: Option<DateTime>,
    /// The fields, in the order of [`FIELDS`].
    fields: [TextField; FIELDS.len()],
    /// The user has changed one of them: they do not go with the clock now.
    touched: bool,
    /// The clock was set just now.
    set: bool,
    zones: List,
}

/// The row of a zone in the list; `None` for one that is not offered.
fn row_of(zone: Option<Zone>) -> Option<usize> {
    match zone {
        None => Some(0),
        Some(zone) => ZONES.iter().position(|(other, _)| *other == zone).map(|index| index + 1),
    }
}

/// The date and the time of day without the seconds, which nobody sees.
fn to_the_minute(time: Option<DateTime>) -> Option<DateTime> {
    time.map(|time| DateTime { second: 0, ..time })
}

/// `2026-12-23 14:05`, for the automated tests.
fn told_time(time: &DateTime) -> String {
    format!("{:04}-{:02}-{:02} {:02}:{:02}", time.year, time.month, time.day, time.hour, time.minute)
}

impl DateAndTime {
    fn by_hand(&self) -> bool {
        !self.stored.time_from_network
    }

    /// Looks at the clock and at what the registry has. Says whether what the
    /// page shows is different now.
    fn look(&mut self) -> bool {
        let stored = stored_network();
        let source = time_words_of(&stored, &net::status());
        let now = to_the_minute(time::now());
        let changed = stored != self.stored || source != self.source || now != self.now;
        // That it was set is said until the clock goes on.
        self.set &= now == self.now;
        (self.stored, self.source, self.now) = (stored, source, now);
        if changed && !self.touched {
            self.fill();
        }
        changed
    }

    // --- The fields -----------------------------------------------------------

    /// Puts what the clock shows into the fields. In the one that has the
    /// keyboard all of it is selected again: the clock goes on while the user
    /// thinks, and what is typed then is to replace the number and not to come
    /// behind it, where there is no room.
    fn fill(&mut self) {
        let Some(now) = self.now else {
            return;
        };
        let two = |number: u8| format!("{number:02}");
        let texts = [two(now.day), two(now.month), format!("{:04}", now.year), two(now.hour), two(now.minute)];
        for (field, text) in self.fields.iter_mut().zip(texts) {
            field.set_text(&text);
            if field.is_focused() {
                field.select_all();
            }
        }
    }

    /// The number in a field, as far as there is one in it.
    fn number(&self, field: Part) -> Option<u16> {
        self.field(field)?.text().parse().ok()
    }

    /// The date and the time in the fields, if there is such a date and the
    /// clock can be set to it.
    fn wanted(&self) -> Option<DateTime> {
        let small = |field: Part| self.number(field).and_then(|number| u8::try_from(number).ok());
        let date = Date {
            year: self.number(Part::Year)?,
            month: small(Part::Month)?,
            day: small(Part::Day)?,
            hour: small(Part::Hour)?,
            minute: small(Part::Minute)?,
            second: 0,
        };
        let kept = date.is_valid() && (YEARS.0..=YEARS.1).contains(&date.year);
        kept.then_some(DateTime {
            year: date.year,
            month: date.month,
            day: date.day,
            hour: date.hour,
            minute: date.minute,
            second: date.second,
            valid: 1,
        })
    }

    fn field(&self, part: Part) -> Option<&TextField> {
        let place = FIELDS.iter().position(|field| *field == part)?;
        self.fields.get(place)
    }

    fn field_mut(&mut self, part: Part) -> Option<&mut TextField> {
        let place = FIELDS.iter().position(|field| *field == part)?;
        self.fields.get_mut(place)
    }

    /// Tells the fields which of them has the keyboard. All that is in one the
    /// keyboard comes to is selected, so that typing replaces it, and nothing is
    /// in one that it leaves.
    fn set_focus(&mut self, focus: Option<Part>, select: bool) {
        for (part, field) in FIELDS.into_iter().zip(&mut self.fields) {
            let focused = focus == Some(part);
            if focused && select && !field.is_focused() {
                field.select_all();
            } else if !focused && field.is_focused() {
                let text = field.text();
                field.set_text(&text);
            }
            field.set_focused(focused);
        }
    }

    /// One more or one less in a field; behind the last number comes the first.
    fn step(&mut self, part: Part, up: bool) {
        let (first, last) = match part {
            Part::Day => (1, 31),
            Part::Month => (1, 12),
            Part::Year => YEARS,
            Part::Hour => (0, 23),
            _ => (0, 59),
        };
        let digits = if part == Part::Year { 4 } else { 2 };
        let number = self.number(part);
        if let Some(field) = self.field_mut(part) {
            let next = match number {
                Some(number) if up && number < last => number.saturating_add(1).max(first),
                Some(number) if !up && number > first => (number - 1).min(last),
                _ if up => first,
                _ => last,
            };
            field.set_text(&format!("{next:0digits$}"));
            field.select_all();
        }
    }

    /// A key in a field: only digits come in, and no more than it has room for.
    fn type_into(&mut self, part: Part, key: &KeyEvent) {
        let most = if part == Part::Year { 4 } else { 2 };
        let Some(field) = self.field_mut(part) else {
            return;
        };
        let before = field.text();
        let _ = field.key(key);
        let after = field.text();
        if after.chars().count() > most || !after.chars().all(|ch| ch.is_ascii_digit()) {
            field.set_text(&before);
            return;
        }
        if after != before {
            self.touched = true;
            self.set = false;
        }
    }

    // --- Layout -----------------------------------------------------------------

    /// The top of the clock, below the switch.
    fn clock_top(area: Rect) -> i32 {
        area.y + SWITCH_ROW
    }

    fn zones_rect(area: Rect) -> Rect {
        let above = SWITCH_ROW + CLOCK + HEADING;
        // Whole rows, as many as there is room for.
        let rows = (area.h - above - REMARK - 2) / ROW;
        Rect::new(area.x, area.y + above, area.w, List::height_of(rows.max(1) as usize))
    }

    fn rect_of(area: Rect, part: Part) -> Rect {
        let y = Self::clock_top(area);
        let field = |x: i32, w: i32| Rect::new(area.x + x, y, w, theme::CONTROL_HEIGHT);
        let year_end = 2 * (TWO_DIGITS + SIGN) + YEAR;
        match part {
            Part::FromNetwork => switch::row(area, 0),
            Part::Day => field(0, TWO_DIGITS),
            Part::Month => field(TWO_DIGITS + SIGN, TWO_DIGITS),
            Part::Year => field(2 * (TWO_DIGITS + SIGN), YEAR),
            Part::Hour => field(year_end + BETWEEN, TWO_DIGITS),
            Part::Minute => field(year_end + BETWEEN + TWO_DIGITS + SIGN, TWO_DIGITS),
            Part::Set => {
                let width = widgets::button_width(tr(SET));
                Rect::new(Self::rect_of(area, Part::Minute).right() + 8, y, width, theme::CONTROL_HEIGHT)
            }
            Part::Zones | Part::Zone(_) => Self::zones_rect(area),
        }
    }

    // --- What can be done -------------------------------------------------------

    fn flip(&mut self, place: &mut Place<'_>) {
        self.keep(place, TIME_WISH, stored::time_value(self.by_hand()));
        self.touched = false;
        self.set = false;
        self.fill();
    }

    /// Writes a value to the registry, and says so if it cannot be kept. `wish` is what an
    /// administrator is asked for; if he does not allow it, that is all there is to it.
    fn keep(&mut self, place: &mut Place<'_>, wish: Word, value: (&'static str, Value)) {
        let kept = write(&wish, &[value]);
        self.look();
        place.redraw();
        match kept {
            Ok(()) | Err(Error::Cancelled) => {}
            Err(error) => {
                let text = tf!("The setting could not be changed: {error}.", error = shown(&error));
                place.tell(self, Dialog::message(tr("Date and time"), &text).warning());
            }
        }
    }

    /// Sets the clock to what the fields say, if there is such a date.
    fn set_clock(&mut self, place: &mut Place<'_>) {
        let Some(wanted) = self.wanted().filter(|_| self.touched) else {
            return;
        };
        match rights::with_administrator(&Word(t!("Set the clock")), || time::set(&wanted)) {
            Ok(()) => {
                self.touched = false;
                self.look();
                self.fill();
                self.set = true;
            }
            Err(Error::Cancelled) => {}
            Err(error) => {
                let text = tf!("The clock could not be set: {error}.", error = shown(&error));
                place.tell(self, Dialog::message(tr("Date and time"), &text).warning());
            }
        }
        place.redraw();
    }

    fn choose_zone(&mut self, place: &mut Place<'_>, row: usize) {
        self.zones.cursor = row;
        self.zones.show_cursor();
        let zone = row.checked_sub(1).and_then(|index| ZONES.get(index)).map(|(zone, _)| *zone);
        if zone != self.stored.zone {
            self.keep(place, Word(t!("Change the time zone")), stored::zone_value(zone));
        }
    }

    // --- Painting -----------------------------------------------------------------

    /// The clock: what the network says, or the fields and the date in words.
    fn paint_clock(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let words = |time: &DateTime| locale().date_with_weekday(&moment(time));
        let second = Self::clock_top(area) + FIELD_ROW;
        let mut below = |text: &str, color| painter.text_fitted(area.x, second, text, area.w, color, font::Weight::Regular);
        if self.by_hand() {
            match self.wanted() {
                _ if self.set => below(tr("The clock was set."), theme::TEXT),
                Some(wanted) => below(&words(&wanted), theme::TEXT_MUTED),
                None => below(tr("There is no such date or time."), theme::DANGER),
            };
            for field in &self.fields {
                field.paint(painter);
            }
            for (part, sign) in [(Part::Day, "/"), (Part::Month, "/"), (Part::Hour, ":")] {
                let field = Self::rect_of(area, part);
                painter.text(field.right() + (SIGN - font::CELL_W as i32) / 2, text_y(field), sign, theme::TEXT_MUTED);
            }
            let touch = place.touch(Part::Set).disabled(!self.can_set());
            widgets::button(painter, Self::rect_of(area, Part::Set), tr(SET), Look::Plain, touch);
        } else {
            below(tr("Switch it off to set the clock by hand."), theme::TEXT_MUTED);
            let row = Self::rect_of(area, Part::Day);
            let text = match &self.now {
                Some(now) => format!("{}, {}", words(now), locale().time(&moment(now))),
                None => String::from(tr("The clock of the computer cannot be read.")),
            };
            painter.text_fitted(area.x, text_y(row), &text, area.w, theme::TEXT, font::Weight::Bold);
        }
    }

    /// Whether "Set" would do something.
    fn can_set(&self) -> bool {
        self.by_hand() && self.touched && self.wanted().is_some()
    }
}

impl page::Page for DateAndTime {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        let mut this = Self {
            stored: stored_network(),
            source: String::new(),
            now: None,
            fields: FIELDS.map(|_| TextField::new("")),
            touched: false,
            set: false,
            zones: List::new(),
        };
        this.look();
        this
    }

    fn title(&self) -> &'static str {
        t!("Date and time")
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Info)
    }

    fn about(&self) -> &'static str {
        t!("The clock, and the zone it stands in.")
    }

    fn enter(&mut self, _: &mut Place<'_>) {
        (self.touched, self.set) = (false, false);
        self.look();
        self.fill();
        self.zones.cursor = row_of(self.stored.zone).unwrap_or(0);
        self.zones.show_cursor();
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.look() {
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        self.look()
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let mut stops = vec![Part::FromNetwork];
        if self.by_hand() {
            stops.extend(FIELDS);
            if self.can_set() {
                stops.push(Part::Set);
            }
        }
        stops.push(Part::Zones);
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if let Some(spot) = self.zones.at(x, y) {
            return Some(Part::Zone(spot));
        }
        let mut others = self.stops(place).into_iter().filter(|&part| part != Part::Zones);
        others.find(|&part| Self::rect_of(place.area(), part).contains(x, y))
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        let area = place.area();
        self.zones.arrange(Self::zones_rect(area), ZONES.len() + 1);
        for (part, field) in FIELDS.into_iter().zip(&mut self.fields) {
            field.place(Self::rect_of(area, part));
        }
        self.set_focus(place.keyboard_on(), false);
    }

    fn come_to(&mut self, part: Part) {
        self.set_focus(Some(part), true);
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let row = Self::rect_of(area, Part::FromNetwork);
        let label = tr("Time from the network");
        switch::paint_row(painter, row, label, &self.source, !self.by_hand(), place.touch(Part::FromNetwork));
        self.paint_clock(painter, place);

        let list = self.zones.rect();
        painter.bold(area.x, list.y - HEADING + 1, tr("Time zone"), theme::TEXT_MUTED);
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Zones),
            over: place.over(|part| match part {
                Part::Zone(spot) => Some(spot),
                _ => None,
            }),
            chosen: row_of(self.stored.zone),
        };
        self.zones.paint(painter, &marks, |painter, row, area| {
            let weight = if marks.chosen == Some(row) { font::Weight::Bold } else { font::Weight::Regular };
            let (name, places) = match row.checked_sub(1).and_then(|index| ZONES.get(index)) {
                None => (String::from(tr(AUTOMATIC)), tr("that of the computer's own clock")),
                Some((zone, places)) => (format!("{zone}"), tr(places)),
            };
            painter.text_fitted(area.x, text_y(area), &name, area.w, theme::TEXT, weight);
            // The places begin in one column.
            let x = area.x + font::text_width(tr(AUTOMATIC)).max(font::text_width("+00:00")) + 16;
            painter.text_fitted(x, text_y(area), places, area.right() - x, theme::TEXT_MUTED, font::Weight::Regular);
        });

        let remark = match (row_of(self.stored.zone), self.stored.zone) {
            (None, Some(zone)) => tf!("{zone} is set, which is not in this list.", zone = zone),
            _ if self.by_hand() => String::from(tr("The clock stays as it is: set it above.")),
            (_, None) => String::from(tr("It goes by the computer's clock, in summer too.")),
            _ => String::from(tr("DuffOS knows no summer time: add an hour in summer.")),
        };
        let y = list.bottom() + 8;
        painter.text_fitted(area.x, y, &remark, area.w, theme::TEXT_MUTED, font::Weight::Regular);
    }

    fn told(&self, place: &Place<'_>) -> String {
        let zone = self.stored.zone.map_or(String::from("automatic"), |zone| format!("{zone}"));
        let mut told = format!("Date and time: from the network {}, ", yes_no(!self.by_hand()));
        if self.by_hand() {
            told.push_str(&match self.wanted() {
                Some(wanted) => format!("the fields say {}", told_time(&wanted)),
                None => String::from("the fields say no date"),
            });
            told.push_str(if self.set { ", set" } else { "" });
        } else {
            told.push_str(&self.now.as_ref().map_or(String::from("no clock"), |now| format!("it is {}", told_time(now))));
        }
        told.push_str(&format!(", zone {zone}, keyboard on {}", place.keyboard_told()));
        told
    }

    fn is_button(&self, part: Part) -> bool {
        part == Part::Set
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::FromNetwork => self.flip(place),
            Part::Zones => self.choose_zone(place, self.zones.cursor),
            Part::Zone(_) => {}
            _ => {
                self.set_clock(place);
                // The button is of no use once the clock is set.
                if part == Part::Set && !self.can_set() {
                    place.focus_on(Part::Day);
                    self.set_focus(Some(Part::Day), true);
                }
            }
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match (key.key, FIELDS.contains(&part)) {
            (Key::Enter, true) => self.act(place, part),
            (Key::Up | Key::Down, true) => {
                self.step(part, key.key == Key::Up);
                (self.touched, self.set) = (true, false);
                place.redraw();
            }
            (Key::Escape, true) => {
                (self.touched, self.set) = (false, false);
                self.fill();
                place.redraw();
            }
            (_, true) => {
                self.type_into(part, &key);
                place.redraw();
            }
            _ if part == Part::Zones && self.zones.key(&key) => place.redraw(),
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Zone(Spot::Row(row)) => {
                place.focus_on(Part::Zones);
                self.choose_zone(place, row);
            }
            Part::Zone(Spot::Bar) => self.zones.press_bar(press.x, press.y),
            Part::FromNetwork => {
                place.focus_on(part);
                self.act(place, part);
            }
            _ => {
                place.focus_on(part);
                // The first click selects the number, for typing another one.
                match self.field_mut(part) {
                    Some(field) if field.is_focused() => field.press(press.x, press.clicks, press.shift),
                    _ => self.set_focus(Some(part), true),
                }
            }
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        let mut moves = self.zones.drag(x, y);
        for field in self.fields.iter_mut().filter(|field| field.is_selecting()) {
            field.drag(x);
            moves = true;
        }
        if moves {
            place.redraw();
        }
        moves
    }

    fn release(&mut self) {
        self.zones.release();
        for field in &mut self.fields {
            field.release();
        }
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        if self.zones.wheel(x, y, rows) {
            place.redraw();
        }
    }
}
