//! The page "Taskbar" of Settings: its two switches, and one for what the
//! windows do at the edges of the screen.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::lang::{t, tr};
use duffos_sdk::registry::system::Settings;

use crate::page::{self, Press};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

/// Height of the heading above the switch for the windows.
const HEADING: i32 = 26;

const SWITCHES: [Switch; 2] = [
    Switch {
        name: "GroupWindows",
        label: t!("One button for all windows of a program"),
        hint: t!("A click on the button shows its windows."),
        is_on: |settings| settings.group_windows,
        set: |settings, on| settings.group_windows = on,
    },
    Switch {
        name: "ShowDate",
        label: t!("Date beside the clock"),
        hint: t!("Without it the taskbar shows the time alone."),
        is_on: |settings| settings.show_date,
        set: |settings, on| settings.show_date = on,
    },
];

const WINDOWS: [Switch; 1] = [Switch {
    name: "SnapWindows",
    label: t!("Windows snap to the edges of the screen"),
    hint: t!("Dragged there, they fill a half or more."),
    is_on: |settings| settings.snap_windows,
    set: |settings, on| settings.snap_windows = on,
}];

/// The part of the page that has the switch for the windows.
fn windows_area(area: Rect) -> Rect {
    let above = SWITCHES.len() as i32 * SWITCH_ROW + HEADING;
    Rect::new(area.x, area.y + above, area.w, area.h - above)
}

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
        t!("Taskbar")
    }

    fn icon(&self) -> Icon {
        Icon::Taskbar
    }

    fn about(&self) -> &'static str {
        t!("The bar at the bottom of the screen.")
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        SWITCHES.into_iter().chain(WINDOWS).map(Part::Switch).collect()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let area = place.area();
        let found = switch::at(&SWITCHES, area, x, y).or_else(|| switch::at(&WINDOWS, windows_area(area), x, y));
        found.map(Part::Switch)
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let (area, below) = (place.area(), windows_area(place.area()));
        let touch = |switch| place.touch(Part::Switch(switch));
        switch::paint(painter, &SWITCHES, area, place.settings(), touch);
        painter.bold(area.x, below.y - HEADING + 4, tr("Windows"), theme::TEXT_MUTED);
        switch::paint(painter, &WINDOWS, below, place.settings(), touch);
    }

    fn told(&self, place: &Place<'_>) -> String {
        format!(
            "Taskbar: group windows {}, date {}, keyboard on {}; windows snap {}",
            yes_no(place.settings().group_windows),
            yes_no(place.settings().show_date),
            place.keyboard_told(),
            yes_no(place.settings().snap_windows)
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
