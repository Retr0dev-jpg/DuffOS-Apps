//! The page "Keyboard" of Settings: whether the menus name the keys that do
//! the same as their items.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::registry::system::Settings;

use crate::page::{self, Press};
use crate::switch::{self, Switch, yes_no};

/// The picture of the page: a board with a row of keys and the long key
/// below them, in lines.
const ICON: &str = "tint outline 4 14 56 36 6 5, block 13 23 7 6 2, block 24 23 7 6 2, block 34 23 7 6 2, \
                    block 45 23 7 6 2, line 21 39 43 39 5";

const SWITCHES: [Switch; 1] = [
    // The keys beside the items of a menu: one setting for the menus of
    // the system and of every program.
    Switch {
        name: "ShortcutHints",
        label: "Shortcuts beside the items of a menu",
        hint: "Ctrl+V beside Paste, in every program.",
        is_on: |settings| settings.shortcut_hints,
        set: |settings, on| settings.shortcut_hints = on,
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch(Switch),
}

type Place<'a> = page::Place<'a, Part>;

pub struct Keyboard;

impl page::Page for Keyboard {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Keyboard
    }

    fn title(&self) -> &'static str {
        "Keyboard"
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Terminal)
    }

    fn about(&self) -> &'static str {
        "The keys, and what the menus say about them."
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
            "Keyboard: shortcuts in menus {}, keyboard on {}",
            yes_no(place.settings().shortcut_hints),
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
