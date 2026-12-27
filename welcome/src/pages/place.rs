//! The page about the place: which one the clock goes by, and what it shows then.
//!
//! The place is written down when the user leaves the page, by any of the buttons: on a
//! computer with accounts an administrator is asked for it, and nobody wants to be asked
//! at every row that he goes by.

use alloc::format;
use alloc::string::String;

use choices::list::{List, Marks, ROW, Spot};
use choices::zones;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{CELL_H, Weight};
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::lang::{Moment, Word, locale, t, tr};
use duffos_sdk::net::{self, Clock};
use duffos_sdk::registry::network;
use duffos_sdk::time::{self, Date, TimeZone};

use crate::guide::{Guide, stored_network};
use crate::page::{Page, Press, Way};

/// Height of the digits of the clock, one that the font has, and the room above them.
const CLOCK: i32 = 32;
const GAP: i32 = 14;
/// How often the page looks at the clock.
const REFRESH_MS: u64 = 1000;

pub struct Place {
    list: List,
    /// The zone that the registry has. It can be one without a row, if the settings came
    /// along from a system before: `+01:00`.
    stored: TimeZone,
    /// The user has gone to a row.
    is_picked: bool,
    /// What the clock will show, if that is known.
    clock: Option<Date>,
    /// The time comes from the network, and follows the zone.
    is_from_network: bool,
}

/// A date for the texts of a language.
fn moment(date: &Date) -> Moment {
    Moment { year: date.year, month: date.month, day: date.day, hour: date.hour, minute: date.minute }
}

impl Place {
    pub fn new() -> Self {
        Self { list: List::new(), stored: TimeZone::Automatic, is_picked: false, clock: None, is_from_network: false }
    }

    /// The zone the clock goes by when the user has left the page.
    fn wanted(&self) -> TimeZone {
        if self.is_picked { zones::at(self.list.cursor) } else { self.stored }
    }

    /// Looks what the clock will show. Where nobody but the computer itself knows the time, it
    /// goes on as it is, wherever it stands.
    fn look(&mut self) {
        let shown = || {
            let time::DateTime { year, month, day, hour, minute, second, .. } = time::now()?;
            Some(Date { year, month, day, hour, minute, second })
        };
        self.is_from_network = matches!(net::status().clock, Clock::Set { .. });
        let wanted = self.wanted();
        self.clock = if !self.is_from_network || wanted == self.stored {
            shown()
        } else {
            // What the computer's own clock shows is not known here.
            let there = |utc: i64| Some(utc + wanted.zone_at(utc)?.seconds());
            time::utc().and_then(|utc| there(utc as i64)).and_then(Date::from_seconds)
        };
    }

    /// What there is to say about the zone.
    fn remark(&self) -> String {
        if !self.is_from_network {
            return String::from(tr("The clock will show this. It can be set in Settings."));
        }
        match self.wanted() {
            TimeZone::Place(place) => time::about_summer_time(place),
            _ => String::from(tr("It goes by the computer's clock, in summer too.")),
        }
    }
}

impl Page for Place {
    fn name(&self) -> &'static str {
        "place"
    }

    fn heading(&self) -> &'static str {
        tr("Where are you?")
    }

    fn about(&self) -> &'static str {
        tr("The clock goes by the place, in summer too.")
    }

    fn enter(&mut self, _: &mut Guide) {
        self.stored = stored_network().zone;
        self.is_picked = false;
        self.list.cursor = zones::row_of(self.stored).unwrap_or(0);
        self.look();
    }

    fn stops(&self) -> usize {
        1
    }

    fn stop_told(&self, _: usize) -> &'static str {
        "the places"
    }

    fn arrange(&mut self, area: Rect, _: Option<usize>) {
        let rows = (area.h - GAP - CLOCK - 2) / ROW;
        let height = List::height_of(rows.max(1) as usize);
        self.list.arrange(Rect::new(area.x, area.y, area.w, height), zones::ROWS);
        self.list.show_cursor();
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, _: &Guide, pointer: Option<(i32, i32)>, focus: Option<usize>) {
        let chosen = zones::row_of(self.wanted());
        let marks = Marks { focused: focus.is_some(), over: pointer.and_then(|(x, y)| self.list.at(x, y)), chosen };
        self.list.paint(painter, &marks, |painter, row, area| zones::paint(painter, row, area, chosen == Some(row)));

        let (area, y) = (self.list.rect(), self.list.rect().bottom() + GAP);
        let mut x = area.x;
        let mut line = |x: i32, index: i32, text: &str, color| {
            painter.text_fitted(x, y - 1 + index * (CELL_H as i32 + 2), text, area.right() - x, color, Weight::Regular);
        };
        if let Some(clock) = &self.clock {
            let (time, date) = (locale().time(&moment(clock)), locale().date_with_weekday(&moment(clock)));
            // A character is half as wide as it is high.
            x += time.chars().count() as i32 * CLOCK / 2 + 16;
            line(x, 0, &date, theme::TEXT);
            line(x, 1, &self.remark(), theme::TEXT_MUTED);
            painter.tall_text(area.x, y, &time, CLOCK as usize, theme::TEXT);
        } else {
            line(x, 0, &self.remark(), theme::TEXT_MUTED);
        }
    }

    fn over(&self, x: i32, y: i32) -> Option<usize> {
        self.list.at(x, y).map(Spot::number)
    }

    fn list(&mut self) -> Option<&mut List> {
        Some(&mut self.list)
    }

    fn key(&mut self, _: &mut Guide, _: usize, key: &KeyEvent) -> bool {
        let moves = self.list.key(key);
        if moves {
            self.is_picked = true;
            self.look();
        }
        moves
    }

    fn press(&mut self, _: &mut Guide, press: Press) -> Option<usize> {
        if self.list.press(press.x, press.y)?.is_some() {
            self.is_picked = true;
            self.look();
        }
        Some(0)
    }

    fn keep(&mut self, guide: &mut Guide, _: Way) -> bool {
        let wanted = self.wanted();
        if wanted == self.stored || guide.change_computer(&Word(t!("Change the time zone")), network::zone_value(wanted)) {
            return true;
        }
        // The list shows what holds again, and with that the user can go on.
        self.stored = stored_network().zone;
        self.is_picked = false;
        self.list.cursor = zones::row_of(self.stored).unwrap_or(0);
        self.look();
        false
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self) {
        self.look();
    }

    fn told(&self, _: &Guide) -> String {
        let clock = self.clock.map_or(String::from("not known"), |clock| {
            let Date { year, month, day, hour, minute, .. } = clock;
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
        });
        format!("{}, clock {clock}", self.wanted())
    }
}
