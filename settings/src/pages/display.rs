//! The page "Display" of Settings: the size of the screen.
//!
//! Only the firmware can change that size, so the one that is chosen is
//! used from the next start; the page says so and offers to restart.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look};
use duffos_sdk::lang::{t, tf, tr};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::system::{self, Size};

use crate::list::{List, Marks, ROW, Spot};
use crate::page::{self, Press, activates};

/// Width of the list of screen sizes.
const SIZES_WIDTH: i32 = 300;
/// The button that restarts the system.
const RESTART: &str = t!("Restart now");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The list of sizes.
    Sizes,
    /// A row of it, under the pointer, or its scroll bar; row 0 is
    /// "Automatic".
    Size(Spot),
    Restart,
}

type Place<'a> = page::Place<'a, Part>;

pub struct Display {
    /// The sizes the firmware offers, which do not change while the system
    /// runs, and neither does the size the screen has.
    sizes: Vec<Size>,
    current: Option<Size>,
    list: List,
}

impl Display {
    // --- What the screen can be ---------------------------------------------

    /// Number of rows in the list of sizes: "Automatic" and the sizes.
    fn size_rows(&self) -> usize {
        self.sizes.len() + 1
    }

    /// The size a row of the list stands for; `None` for "Automatic".
    fn size_of_row(&self, row: usize) -> Option<Size> {
        row.checked_sub(1).and_then(|index| self.sizes.get(index).copied())
    }

    /// The row of the size that is set. A size that the firmware does not
    /// offer has no row.
    fn chosen_row(&self, settings: &Settings) -> Option<usize> {
        match settings.screen {
            None => Some(0),
            Some(size) => self.sizes.iter().position(|other| *other == size).map(|index| index + 1),
        }
    }

    /// The size the screen will have after the next start, with the
    /// settings as they are. The kernel says which: it is the rule the boot
    /// follows.
    fn next_size(settings: &Settings) -> Option<Size> {
        system::screen_after_restart(settings.screen)
    }

    /// Whether a restart would change the size of the screen.
    fn restart_pending(&self, settings: &Settings) -> bool {
        let next = Self::next_size(settings);
        next.is_some() && next != self.current
    }

    // --- Layout -------------------------------------------------------------

    /// The list of sizes, with its line around it.
    fn sizes_rect(area: Rect) -> Rect {
        // Below it: two lines of explanation and the button to restart.
        let below = 2 * 20 + 12 + theme::CONTROL_HEIGHT + 12;
        Rect::new(area.x, area.y, area.w.min(SIZES_WIDTH), (area.h - below).max(ROW + 2))
    }

    fn restart_rect(area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width(tr(RESTART)),
            theme::CONTROL_HEIGHT,
        )
    }

    // --- What can be done -----------------------------------------------------

    fn choose_size(&mut self, place: &mut Place<'_>, row: usize) {
        if row >= self.size_rows() {
            return;
        }
        self.list.cursor = row;
        self.list.show_cursor();
        let size = self.size_of_row(row);
        place.change(self, |settings| settings.screen = size);
    }

    fn restart(&mut self, place: &Place<'_>) {
        if self.restart_pending(place.settings()) {
            // The programs are told to end, as with "Restart" of the Menu;
            // this one hears of it like the others.
            let _ = system::restart();
        }
    }
}

impl page::Page for Display {
    type Part = Part;

    fn new(settings: &Settings) -> Self {
        let mut this = Self {
            sizes: system::screen_sizes(),
            current: system::info().screen,
            list: List::new(),
        };
        // A size that is not offered has no row to begin from.
        this.list.cursor = this.chosen_row(settings).unwrap_or(usize::MAX);
        this
    }

    fn title(&self) -> &'static str {
        t!("Display")
    }

    fn icon(&self) -> Icon {
        Icon::Computer
    }

    fn about(&self) -> &'static str {
        t!("The size of the screen, in pixels.")
    }

    fn stops(&self, place: &Place<'_>) -> Vec<Part> {
        let mut stops = vec![Part::Sizes];
        if self.restart_pending(place.settings()) {
            stops.push(Part::Restart);
        }
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let on_list = self.list.at(x, y).map(Part::Size);
        on_list.or_else(|| Self::restart_rect(place.area()).contains(x, y).then_some(Part::Restart))
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        self.list.arrange(Self::sizes_rect(place.area()), self.size_rows());
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let settings = place.settings();
        let chosen = self.chosen_row(settings);
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Sizes),
            over: place.over(|part| match part {
                Part::Size(spot) => Some(spot),
                _ => None,
            }),
            chosen,
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            let size = self.size_of_row(row);
            let name = size.map_or(String::from(tr("Automatic")), |size| format!("{size}"));
            if Some(row) == chosen {
                painter.bold(area.x, text_y(area), &name, theme::TEXT);
            } else {
                painter.text(area.x, text_y(area), &name, theme::TEXT);
            }
            let note = match size {
                None => tr("the system chooses"),
                Some(size) if Some(size) == self.current => tr("in use"),
                Some(_) => "",
            };
            painter.text(area.right() - font::text_width(note), text_y(area), note, theme::TEXT_MUTED);
        });

        let list = self.list.rect();
        let mut y = list.bottom() + 12;
        let now = match self.current {
            Some(size) => tf!("The screen is {size} now.", size = size),
            None => String::from(tr("There is no screen.")),
        };
        painter.text(list.x, y, &now, theme::TEXT);
        y += 20;
        let pending = self.restart_pending(settings);
        let next = match (pending, Self::next_size(settings), settings.screen) {
            (true, Some(size), _) => tf!("It will be {size} after a restart.", size = size),
            (_, _, Some(set)) if chosen.is_none() => tf!("{size} is set, but it is not offered here.", size = set),
            _ => String::from(tr("Another size is used from the next start.")),
        };
        painter.text(list.x, y, &next, if pending { theme::TEXT } else { theme::TEXT_MUTED });

        let look = if pending { Look::Primary } else { Look::Plain };
        let touch = place.touch(Part::Restart).disabled(!pending);
        widgets::button(painter, Self::restart_rect(place.area()), tr(RESTART), look, touch);
    }

    fn told(&self, place: &Place<'_>) -> String {
        let settings = place.settings();
        let name = |size: Option<Size>| size.map_or(String::from("automatic"), |size| format!("{size}"));
        format!(
            "Display: screen size {}, now {}, after a restart {}, on row {} of {}, keyboard on {}",
            name(settings.screen),
            name(self.current),
            name(Self::next_size(settings)),
            name(self.size_of_row(self.list.cursor)),
            self.size_rows(),
            place.keyboard_told()
        )
    }

    fn is_button(&self, part: Part) -> bool {
        part == Part::Restart
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Sizes => self.choose_size(place, self.list.cursor),
            Part::Restart => self.restart(place),
            Part::Size(_) => {}
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        if part == Part::Sizes && self.list.key(&key) {
            place.redraw();
        } else if activates(&key) {
            self.act(place, part);
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Size(Spot::Row(row)) => {
                place.focus_on(Part::Sizes);
                self.choose_size(place, row);
            }
            Part::Size(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Restart => {
                if self.restart_pending(place.settings()) {
                    place.focus_on(Part::Restart);
                }
            }
            Part::Sizes => {}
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
