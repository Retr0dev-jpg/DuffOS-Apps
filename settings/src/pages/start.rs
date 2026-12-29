//! The page "Start" of Settings: how this system was started, and what its next start
//! does.
//!
//! What is chosen here is no setting: it is for one start, and then it is gone. So it is
//! not in the registry. The system writes it down where whoever starts it next finds it,
//! and is asked for it here.
//!
//! The list has what this computer can do. What it cannot do has its reason below; that there
//! is no version before this one is none, since most computers have none. If the system leaves the
//! firmware alone, because two starts ended with it, that is said there, and a button has it
//! tried again.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::boot::{self, Info, NextStart};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look};
use duffos_sdk::lang::{Word, shown, t, tf, tr};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::{Error, disk, rights, system, test_line};

use crate::list::{List, Marks, ROW, Spot};
use crate::page::{self, Press, activates};

/// How often the page looks: the version before is known a moment after the start only, and
/// the Command Prompt can ask for something as well.
const LOOK_MS: u64 = 1000;
/// Width of the list at most.
const LIST_WIDTH: i32 = 380;
/// Rows that show in any case. In a window that is lower than that a text has to go.
const LEAST_ROWS: i32 = 3;
/// Height of a line of text, with the room below it, and the room between two parts.
const LINE: i32 = 20;
const GAP: i32 = 10;
const TITLE: &str = t!("Start");
/// The button that restarts the system.
const RESTART: &str = t!("Restart now");
/// The button that has the firmware asked again.
const AGAIN: &str = t!("Try the firmware again");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The list of what the next start can do.
    Next,
    /// A row of it, under the pointer, or its scroll bar; row 0 is "As usual".
    Row(Spot),
    Restart,
    /// Only there if the firmware is left alone.
    Again,
}

type Place<'a> = page::Place<'a, Part>;

pub struct Start {
    /// `None` if the system does not say.
    info: Option<Info>,
    /// What the disk calls itself that the system was started from.
    disk: Option<String>,
    list: List,
}

/// What a row is called, in English.
fn name(next: Option<NextStart>) -> &'static str {
    match next {
        None => t!("As usual"),
        Some(NextStart::Safe) => t!("Safe mode"),
        Some(NextStart::Recovery) => t!("Recovery"),
        Some(NextStart::Choices) => t!("Show the choices"),
        Some(NextStart::Previous) => t!("The version before"),
        Some(NextStart::Firmware) => t!("The settings of the computer"),
        Some(NextStart::Check) => t!("Check the disk"),
    }
}

/// What it does, in English.
fn about(next: Option<NextStart>) -> &'static str {
    match next {
        None => t!("The next start is one like any other."),
        Some(NextStart::Safe) => t!("Only what is needed to put something right is started."),
        Some(NextStart::Recovery) => t!("DuffOS is put right before it is used again."),
        Some(NextStart::Choices) => t!("The computer shows what it can start and waits half a minute for you."),
        Some(NextStart::Previous) => t!("It runs once. The version that is used every day stays the same."),
        Some(NextStart::Firmware) => t!("The computer shows its own settings before it starts anything."),
        Some(NextStart::Check) => t!("The disk is checked and repaired. If it is full, damaged files may be deleted for that."),
    }
}

impl Start {
    // --- What there is --------------------------------------------------------

    /// Asks the system again. Says whether something has changed.
    fn look(&mut self) -> bool {
        let info = boot::info().ok();
        let is_news = info != self.info;
        self.info = info;
        is_news
    }

    /// What the next start was asked for.
    fn next(&self) -> Option<NextStart> {
        self.info.as_ref().and_then(|info| info.next)
    }

    fn offers(&self) -> &[NextStart] {
        self.info.as_ref().map_or(&[], |info| &info.offers)
    }

    /// Number of rows: "As usual", and what can be asked for.
    fn rows(&self) -> usize {
        self.offers().len() + 1
    }

    fn of_row(&self, row: usize) -> Option<NextStart> {
        row.checked_sub(1).and_then(|index| self.offers().get(index).copied())
    }

    fn chosen_row(&self) -> usize {
        let next = self.next();
        self.offers().iter().position(|&offer| Some(offer) == next).map_or(0, |index| index + 1)
    }

    /// What this system was started from, and how.
    fn origin(&self) -> String {
        let Some(info) = &self.info else {
            return String::new();
        };
        let from = match &self.disk {
            _ if info.live => tr("This system was started from a live medium.").into(),
            Some(disk) if info.manager => tf!("The boot manager has started this system from {disk}.", disk = disk),
            Some(disk) => tf!("This system was started from {disk}, without the boot manager.", disk = disk),
            None => tr("What this system was started from is not known.").into(),
        };
        if info.safe { format!("{from} {}", tr("This is safe mode.")) } else { from }
    }

    /// Why something is not in the list, in English.
    fn missing(&self) -> Option<&'static str> {
        let info = self.info.as_ref()?;
        let has = |next| info.offers.contains(&next);
        if info.firmware_left_alone {
            Some(t!("Two starts ended while the firmware of this computer was at work, so DuffOS leaves it alone."))
        } else if !has(NextStart::Safe) {
            Some(if info.live {
                t!("What runs from a live medium keeps nothing for the next start.")
            } else {
                t!("The disk it was started from is not there, so nothing can be kept for the next start.")
            })
        } else if !has(NextStart::Firmware) {
            Some(t!("This computer cannot be asked to show its settings."))
        } else if !info.manager {
            Some(t!("Only the boot manager can go back to another version."))
        } else {
            None
        }
    }

    /// Whether the system leaves the firmware alone, because two starts ended with it.
    fn is_firmware_left_alone(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.firmware_left_alone)
    }

    // --- Layout -------------------------------------------------------------

    /// The texts around the list, each in lines that fit.
    fn texts(&self, area: Rect) -> [Vec<String>; 3] {
        let wrapped = |text: &str| widgets::wrap(text, area.w as usize / font::CELL_W);
        let origin = wrapped(&self.origin());
        // It has the room of the longest one, so that nothing moves when another row is chosen.
        let most = (0..self.rows()).map(|row| wrapped(tr(about(self.of_row(row)))).len()).max().unwrap_or(0);
        let mut about = wrapped(tr(about(self.next())));
        about.resize(most, String::new());
        let missing = self.missing().map_or(Vec::new(), |words| wrapped(tr(words)));
        // Where there is no room for all of them, the one goes that says least about what can
        // be done here.
        let height = |texts: &[&Vec<String>]| texts.iter().map(|text| text.len() as i32 * LINE + GAP).sum::<i32>();
        let room = Self::restart_rect(area).y - area.y - (LEAST_ROWS.min(self.rows() as i32) * ROW + 2) - GAP;
        if height(&[&origin, &about, &missing]) <= room {
            [origin, about, missing]
        } else {
            [Vec::new(), about, missing]
        }
    }

    fn list_rect(&self, area: Rect) -> Rect {
        let [origin, about, missing] = self.texts(area).map(|text| text.len() as i32 * LINE);
        let gaps = [origin, missing].into_iter().filter(|&height| height > 0).count() as i32 * GAP;
        let top = area.y + if origin > 0 { origin + GAP } else { 0 };
        let room = Self::restart_rect(area).y - area.y - origin - about - missing - gaps - 2 * GAP;
        let height = (self.rows() as i32 * ROW + 2).min(room).max(ROW + 2);
        Rect::new(area.x, top, area.w.min(LIST_WIDTH), height)
    }

    fn restart_rect(area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width(tr(RESTART)),
            theme::CONTROL_HEIGHT,
        )
    }

    /// Beside the other one.
    fn again_rect(area: Rect) -> Rect {
        let beside = Self::restart_rect(area);
        Rect { x: beside.right() + GAP, w: widgets::button_width(tr(AGAIN)), ..beside }
    }

    // --- What can be done -----------------------------------------------------

    fn choose(&mut self, place: &mut Place<'_>, row: usize) {
        if row >= self.rows() {
            return;
        }
        self.list.cursor = row;
        self.list.show_cursor();
        place.redraw();
        let next = self.of_row(row);
        if next == self.next() {
            return;
        }
        // It is for whoever starts the computer next.
        let failure = match rights::as_administrator(&Word(t!("Say what the next start of the computer does"))) {
            Ok(()) => boot::set_next_start(next).err().map(|failure| format!("{}", shown(&failure))),
            // Whoever has said no knows why nothing happens.
            Err(Error::Cancelled) => {
                test_line!("settings", "no administrator has allowed it");
                None
            }
            Err(error) => Some(format!("{}", shown(&error))),
        };
        self.look();
        if let Some(why) = failure {
            let text = tf!("The next start cannot be asked for that: {why}.", why = why);
            place.tell(self, Dialog::message(tr(TITLE), &text).warning());
        }
    }
}

impl Start {
    /// The firmware was updated perhaps, or it was the power both times.
    fn try_the_firmware_again(&mut self, place: &mut Place<'_>) {
        let text = tr(
            "If the computer stands still when the firmware is asked for something again, switch it off and on. DuffOS leaves the firmware alone once more when that has happened twice.",
        );
        if place.tell(self, Dialog::confirm(tr(AGAIN), text, &[tr("Try again"), tr("Cancel")])) != 0 {
            return;
        }
        let failure = match rights::as_administrator(&Word(t!("Have DuffOS use the firmware of the computer again"))) {
            Ok(()) => boot::try_the_firmware_again().err().map(|failure| format!("{}", shown(&failure))),
            // Whoever has said no knows why nothing happens.
            Err(Error::Cancelled) => {
                test_line!("settings", "no administrator has allowed it");
                None
            }
            Err(error) => Some(format!("{}", shown(&error))),
        };
        self.look();
        place.redraw();
        if let Some(why) = failure {
            let text = tf!("The firmware stays alone: {why}.", why = why);
            place.tell(self, Dialog::message(tr(AGAIN), &text).warning());
        } else if !self.is_firmware_left_alone() {
            // The button has gone.
            place.focus_on(Part::Next);
        }
    }
}

impl page::Page for Start {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        let disks = disk::list().unwrap_or_default();
        let mut this = Self {
            info: None,
            disk: disks.into_iter().find(|disk| disk.started_from).map(|disk| disk.name),
            list: List::new(),
        };
        this.look();
        this.list.cursor = this.chosen_row();
        this
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn icon(&self) -> Icon {
        Icon::Restart
    }

    fn about(&self) -> &'static str {
        t!("What the next start does, just once.")
    }

    fn enter(&mut self, _: &mut Place<'_>) {
        self.look();
        self.list.cursor = self.chosen_row();
        self.list.show_cursor();
    }

    fn every_ms(&self) -> Option<u64> {
        Some(LOOK_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        let marked = self.of_row(self.list.cursor);
        let is_news = self.look();
        // One row more must not take the keyboard to another one.
        if self.of_row(self.list.cursor) != marked {
            self.list.cursor = self.offers().iter().position(|&next| Some(next) == marked).map_or(0, |index| index + 1);
        }
        is_news
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let mut stops = vec![Part::Next, Part::Restart];
        if self.is_firmware_left_alone() {
            stops.push(Part::Again);
        }
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if let Some(spot) = self.list.at(x, y) {
            return Some(Part::Row(spot));
        }
        if self.is_firmware_left_alone() && Self::again_rect(place.area()).contains(x, y) {
            return Some(Part::Again);
        }
        Self::restart_rect(place.area()).contains(x, y).then_some(Part::Restart)
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        self.list.arrange(self.list_rect(place.area()), self.rows());
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let chosen = self.chosen_row();
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Next),
            over: place.over(|part| match part {
                Part::Row(spot) => Some(spot),
                _ => None,
            }),
            chosen: Some(chosen),
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            let next = self.of_row(row);
            if row == chosen {
                painter.bold(area.x, text_y(area), tr(name(next)), theme::TEXT);
            } else {
                painter.text(area.x, text_y(area), tr(name(next)), theme::TEXT);
            }
            let version = self.info.as_ref().and_then(|info| info.before.as_deref()).filter(|_| next == Some(NextStart::Previous));
            let note = version.unwrap_or_default();
            painter.text(area.right() - font::text_width(note), text_y(area), note, theme::TEXT_MUTED);
        });

        let list = self.list.rect();
        let [origin, about, missing] = self.texts(area);
        let mut y = area.y;
        for line in &origin {
            painter.text(area.x, y, line, theme::TEXT_MUTED);
            y += LINE;
        }
        y = list.bottom() + GAP;
        for line in &about {
            painter.text(area.x, y, line, theme::TEXT);
            y += LINE;
        }
        y += GAP;
        for line in &missing {
            painter.text(area.x, y, line, theme::TEXT_MUTED);
            y += LINE;
        }

        let look = if self.next().is_some() { Look::Primary } else { Look::Plain };
        widgets::button(painter, Self::restart_rect(area), tr(RESTART), look, place.touch(Part::Restart));
        if self.is_firmware_left_alone() {
            widgets::button(painter, Self::again_rect(area), tr(AGAIN), Look::Plain, place.touch(Part::Again));
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let word = |next: Option<NextStart>| next.map_or("usual", NextStart::word);
        let mut told = String::from("Start: ");
        match &self.info {
            None => told.push_str("not known"),
            Some(info) => {
                let how = if info.manager { "by the boot manager" } else { "without the boot manager" };
                told.push_str(&format!("{how}, offers usual"));
                for next in &info.offers {
                    told.push_str(&format!(" {}", next.word()));
                }
                if let Some(before) = &info.before {
                    told.push_str(&format!(", version before {before}"));
                }
                if info.firmware_left_alone {
                    told.push_str(", firmware left alone");
                }
            }
        }
        told.push_str(&format!(
            "; next {}, on {}, keyboard on {}",
            word(self.next()),
            word(self.of_row(self.list.cursor)),
            place.keyboard_told()
        ));
        told
    }

    fn is_button(&self, part: Part) -> bool {
        matches!(part, Part::Restart | Part::Again)
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Next => self.choose(place, self.list.cursor),
            // The programs are told to end, as with "Restart" of the Menu; this one hears of
            // it like the others.
            Part::Restart => {
                let _ = system::restart();
            }
            Part::Again => self.try_the_firmware_again(place),
            Part::Row(_) => {}
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        if part == Part::Next && self.list.key(&key) {
            place.redraw();
        } else if activates(&key) {
            self.act(place, part);
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Row(Spot::Row(row)) => {
                place.focus_on(Part::Next);
                self.choose(place, row);
            }
            Part::Row(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Next | Part::Restart | Part::Again => place.focus_on(part),
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        let moves = self.list.drag(x, y);
        if moves {
            place.redraw();
        }
        moves
    }

    fn release(&mut self) {
        self.list.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        if self.list.wheel(x, y, rows) {
            place.redraw();
        }
    }
}
