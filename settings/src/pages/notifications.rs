//! The page "Notifications" of Settings: whether what happens is told at the
//! edge of the screen, or only kept in the list above the clock.
//!
//! The list has the same switch under the same name. It is about not being
//! disturbed, so it is on where the notices do not come on the screen.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets;
use duffos_sdk::lang::{t, tr};
use duffos_sdk::registry::system::Settings;

use crate::page::{self, Press};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

const SWITCHES: [Switch; 1] = [Switch {
    name: "DoNotDisturb",
    label: t!("Do not disturb"),
    hint: t!("They only go to the list above the clock."),
    is_on: |settings| !settings.show_notices,
    set: |settings, on| settings.show_notices = !on,
}];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch(Switch),
}

type Place<'a> = page::Place<'a, Part>;

pub struct Notifications;

impl page::Page for Notifications {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Notifications
    }

    fn title(&self) -> &'static str {
        t!("Notifications")
    }

    fn icon(&self) -> Icon {
        Icon::Bell
    }

    fn about(&self) -> &'static str {
        t!("What the system and the programs tell you.")
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        SWITCHES.map(Part::Switch).to_vec()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        switch::at(&SWITCHES, place.area(), x, y).map(Part::Switch)
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        switch::paint(painter, &SWITCHES, area, place.settings(), |switch| place.touch(Part::Switch(switch)));
        let words = tr("A click on the clock or System+N opens the list. It has the last fifty, until the computer is switched off.");
        let columns = area.w as usize / font::CELL_W;
        for (line, words) in widgets::wrap(words, columns).iter().enumerate() {
            painter.text(area.x, area.y + SWITCH_ROW + 8 + line as i32 * 20, words, theme::TEXT_MUTED);
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        format!("Notifications: do not disturb {}, keyboard on {}", yes_no(!place.settings().show_notices), place.keyboard_told())
    }

    fn act(&mut self, place: &mut Place<'_>, Part::Switch(switch): Part) {
        switch::flip(switch, self, place);
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        place.focus_on(part);
        self.act(place, part);
    }
}
