//! The page "System" of Settings: what the system does by itself.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::lang::t;
use duffos_sdk::registry::system::Settings;

use crate::page::{self, Press};
use crate::switch::{self, Switch, yes_no};

const SWITCHES: [Switch; 1] = [Switch {
    name: "OpenDisks",
    label: t!("Open disks that are plugged in"),
    hint: t!("Nothing on them is started by itself."),
    is_on: |settings| settings.open_removable_disks,
    set: |settings, on| settings.open_removable_disks = on,
}];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch(Switch),
}

type Place<'a> = page::Place<'a, Part>;

pub struct System;

impl page::Page for System {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        System
    }

    fn title(&self) -> &'static str {
        t!("System")
    }

    fn icon(&self) -> Icon {
        Icon::Settings
    }

    fn about(&self) -> &'static str {
        t!("What the system does by itself.")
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
        format!("System: open disks {}, keyboard on {}", yes_no(place.settings().open_removable_disks), place.keyboard_told())
    }

    fn act(&mut self, place: &mut Place<'_>, Part::Switch(switch): Part) {
        switch::flip(switch, self, place);
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        place.focus_on(part);
        self.act(place, part);
    }
}
