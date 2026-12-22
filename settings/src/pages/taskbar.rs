//! The page "Taskbar" of Settings: its two switches.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::registry::system::Settings;

use crate::page::{self, Press};
use crate::switch::{self, Switch, yes_no};

const SWITCHES: [Switch; 2] = [
    Switch {
        name: "GroupWindows",
        label: "One button for all windows of a program",
        hint: "A click on the button shows its windows.",
        is_on: |settings| settings.group_windows,
        set: |settings, on| settings.group_windows = on,
    },
    Switch {
        name: "ShowDate",
        label: "Date beside the clock",
        hint: "Without it the taskbar shows the time alone.",
        is_on: |settings| settings.show_date,
        set: |settings, on| settings.show_date = on,
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch(Switch),
}

type Place<'a> = page::Place<'a, Part>;

pub struct Taskbar;

impl page::Page for Taskbar {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Taskbar
    }

    fn title(&self) -> &'static str {
        "Taskbar"
    }

    fn icon(&self) -> Icon {
        Icon::Taskbar
    }

    fn about(&self) -> &'static str {
        "The bar at the bottom of the screen."
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        SWITCHES.map(Part::Switch).to_vec()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        switch::at(&SWITCHES, place.area(), x, y).map(Part::Switch)
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        switch::paint(painter, &SWITCHES, place.area(), place.settings(), |switch| place.touch(Part::Switch(switch)));
    }

    fn told(&self, place: &Place<'_>) -> String {
        format!(
            "Taskbar: group windows {}, date {}, keyboard on {}",
            yes_no(place.settings().group_windows),
            yes_no(place.settings().show_date),
            place.keyboard_told()
        )
    }

    fn act(&mut self, place: &mut Place<'_>, Part::Switch(switch): Part) {
        switch::flip(switch, self, place);
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        place.focus_on(part);
        self.act(place, part);
    }
}
