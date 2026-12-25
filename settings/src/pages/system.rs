//! The page "System" of Settings: what the system does by itself.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look};
use duffos_sdk::lang::{t, tf, tr, tr_name};
use duffos_sdk::programs;
use duffos_sdk::registry::system::Settings;

use crate::page::{self, Press};
use crate::switch::{self, Switch, yes_no};

const SWITCHES: [Switch; 1] = [Switch {
    name: "OpenDisks",
    label: t!("Open disks that are plugged in"),
    hint: t!("Nothing on them starts by itself."),
    is_on: |settings| settings.open_removable_disks,
    set: |settings, on| settings.open_removable_disks = on,
}];

/// The button that starts the program Disks.
const MANAGE: &str = t!("Manage disks...");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch(Switch),
    Disks,
}

type Place<'a> = page::Place<'a, Part>;

pub struct System;

/// Where the button is: below the switches, which are about disks.
fn manage_rect(area: Rect) -> Rect {
    let last = switch::row(area, SWITCHES.len() - 1);
    Rect::new(area.x, last.bottom() + 10, widgets::button_width(tr(MANAGE)), theme::CONTROL_HEIGHT)
}

/// Starts the program Disks. If it has its window already, that comes to the front.
fn manage_disks(page: &mut System, place: &mut Place<'_>) {
    let Some(program) = programs::file_of(programs::DISKS) else {
        return;
    };
    if let Err((name, why)) = files::launch(&program, None) {
        let name = tr_name(&name);
        let text = tf!("{name} was not started: {why}.", name = name, why = why);
        place.tell(page, Dialog::message(&tf!("{name} could not be started", name = name), &text).warning());
    }
}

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
        SWITCHES.map(Part::Switch).into_iter().chain([Part::Disks]).collect()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let area = place.area();
        let button = manage_rect(area).contains(x, y).then_some(Part::Disks);
        button.or_else(|| switch::at(&SWITCHES, area, x, y).map(Part::Switch))
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        switch::paint(painter, &SWITCHES, place.area(), place.settings(), |switch| place.touch(Part::Switch(switch)));
        widgets::button(painter, manage_rect(place.area()), tr(MANAGE), Look::Plain, place.touch(Part::Disks));
    }

    fn told(&self, place: &Place<'_>) -> String {
        format!("System: open disks {}, keyboard on {}", yes_no(place.settings().open_removable_disks), place.keyboard_told())
    }

    fn is_button(&self, part: Part) -> bool {
        part == Part::Disks
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Switch(switch) => switch::flip(switch, self, place),
            Part::Disks => manage_disks(self, place),
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        place.focus_on(part);
        // A button waits until it is let go.
        if !self.is_button(part) {
            self.act(place, part);
        }
    }
}
