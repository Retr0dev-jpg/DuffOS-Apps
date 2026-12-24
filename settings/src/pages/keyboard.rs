//! The page "Keyboard" of Settings: whether the menus name the keys that do
//! the same as their items, and the layouts of the keyboard.
//!
//! The layouts the user has chosen are a list. The one at its top is in use,
//! and with System+Space it changes places with the second one; the others
//! wait for "Up". The field below them is for trying what a layout does.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::layout::{Choice, Layout, MOST};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Chooser, Look, TextField};
use duffos_sdk::lang::{t, tr};
use duffos_sdk::registry::system::Settings;

use crate::frame::stored_settings;
use crate::layouts;
use crate::list::{List, Marks, ROW, Spot};
use crate::page::{self, Press, activates};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

/// The picture of the page: a board with a row of keys and the long key
/// below them, in lines.
const ICON: &str = "tint outline 4 14 56 36 6 5, block 13 23 7 6 2, block 24 23 7 6 2, block 34 23 7 6 2, \
                    block 45 23 7 6 2, line 21 39 43 39 5";
/// Height of the heading above the list of layouts.
const HEADING: i32 = 24;
/// Room between the list, the buttons and the field.
const GAP: i32 = 10;
/// How often the page looks at the layouts: System+Space changes them while
/// it shows.
const REFRESH_MS: u64 = 1000;
/// Room between two buttons.
const BUTTON_GAP: i32 = 8;

const SWITCHES: [Switch; 1] = [
    // The keys beside the items of a menu: one setting for the menus of
    // the system and of every program.
    Switch {
        name: "ShortcutHints",
        label: t!("Shortcuts beside the items of a menu"),
        hint: t!("Ctrl+V beside Paste, in every program."),
        is_on: |settings| settings.shortcut_hints,
        set: |settings, on| settings.shortcut_hints = on,
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch(Switch),
    /// The list of the layouts.
    Layouts,
    /// A row of it, under the pointer, or its scroll bar.
    Layout(Spot),
    Add,
    Remove,
    Up,
    /// The field to try the keys in.
    Try,
}

type Place<'a> = page::Place<'a, Part>;

/// The buttons below the list, from the left to the right.
const BUTTONS: [(Part, &str); 3] = [(Part::Add, t!("Add...")), (Part::Remove, t!("Remove")), (Part::Up, t!("Up"))];

pub struct Keyboard {
    /// The layouts the user has chosen; the first is in use.
    layouts: Vec<&'static Layout>,
    list: List,
    attempt: TextField,
}

/// The field to try the keys in, with nothing in it.
fn empty_field() -> TextField {
    TextField::new(tr("Try it here"))
}

impl Keyboard {
    // --- Layout ---------------------------------------------------------------

    fn list_rect(area: Rect) -> Rect {
        let above = SWITCH_ROW + HEADING;
        let below = 2 * (GAP + theme::CONTROL_HEIGHT);
        // Whole rows, and no more than there can be layouts.
        let rows = ((area.h - above - below - 2) / ROW).clamp(1, MOST as i32);
        Rect::new(area.x, area.y + above, area.w, List::height_of(rows as usize))
    }

    /// The buttons, at the right end of the row below the list.
    fn button_rects(area: Rect) -> [Rect; BUTTONS.len()] {
        let y = Self::list_rect(area).bottom() + GAP;
        let mut right = area.right();
        let mut rects = BUTTONS.map(|(_, label)| Rect::new(0, y, widgets::button_width(tr(label)), theme::CONTROL_HEIGHT));
        for rect in rects.iter_mut().rev() {
            rect.x = right - rect.w;
            right = rect.x - BUTTON_GAP;
        }
        rects
    }

    fn field_rect(area: Rect) -> Rect {
        let y = Self::list_rect(area).bottom() + 2 * GAP + theme::CONTROL_HEIGHT;
        Rect::new(area.x, y, area.w, theme::CONTROL_HEIGHT)
    }

    // --- What can be done -------------------------------------------------------

    /// Whether a button can be used now.
    fn can(&self, button: Part) -> bool {
        match button {
            Part::Add => self.layouts.len() < MOST && !layouts::beside(&self.layouts).is_empty(),
            Part::Remove => self.layouts.len() > 1,
            Part::Up => self.list.cursor > 0,
            _ => false,
        }
    }

    /// Keeps the layouts as they are in the list now, and marks one of them.
    fn keep(&mut self, place: &mut Place<'_>, wanted: &[&'static Layout], cursor: usize) {
        if let Some(choice) = Choice::of(wanted.iter().copied()) {
            place.change(self, |settings| settings.keyboard = choice);
        }
        self.layouts = layouts::chosen(place.settings());
        self.list.cursor = cursor.min(self.layouts.len() - 1);
        self.list.show_cursor();
        place.redraw();
    }

    /// Asks which layout is to come to the others. It is put at the end: the
    /// one in use stays the one in use.
    fn add(&mut self, place: &mut Place<'_>) {
        let offered = layouts::beside(&self.layouts);
        let choices = offered.iter().map(|layout| widgets::Choice {
            icon: self.picture(),
            label: String::from(layouts::name(layout)),
        });
        let text = tr("Which layout is to be added? System+Space changes between the first two.");
        let chooser = Chooser::new(tr("Keyboard"), text, choices.collect()).accept(tr("Add"));
        let Some(added) = place.choose(self, chooser) else {
            return;
        };
        // System+Space may have changed them while the question was there.
        let mut wanted = layouts::chosen(&stored_settings());
        if !wanted.contains(&offered[added]) {
            wanted.push(offered[added]);
        }
        self.keep(place, &wanted, wanted.len() - 1);
    }

    fn remove(&mut self, place: &mut Place<'_>) {
        let mut wanted = self.layouts.clone();
        wanted.remove(self.list.cursor);
        self.keep(place, &wanted, self.list.cursor);
    }

    fn move_up(&mut self, place: &mut Place<'_>) {
        let at = self.list.cursor;
        let mut wanted = self.layouts.clone();
        wanted.swap(at, at - 1);
        self.keep(place, &wanted, at - 1);
    }

    fn picture(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Terminal)
    }
}

impl page::Page for Keyboard {
    type Part = Part;

    fn new(settings: &Settings) -> Self {
        Self {
            layouts: layouts::chosen(settings),
            list: List::new(),
            attempt: empty_field(),
        }
    }

    fn title(&self) -> &'static str {
        t!("Keyboard")
    }

    fn icon(&self) -> Icon {
        self.picture()
    }

    fn about(&self) -> &'static str {
        t!("The keys, and what the menus say about them.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.attempt = empty_field();
        self.read(place);
        self.list.cursor = 0;
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.tick(place) {
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        let layouts = layouts::chosen(&stored_settings());
        if layouts == self.layouts {
            return false;
        }
        // The mark stays with its layout, wherever that is now: the buttons are
        // for the one that the user has marked.
        let marked = self.layouts.get(self.list.cursor);
        let row = marked.and_then(|marked| layouts.iter().position(|layout| layout == marked));
        self.list.cursor = row.unwrap_or(self.list.cursor).min(layouts.len() - 1);
        self.layouts = layouts;
        true
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let mut stops = SWITCHES.map(Part::Switch).to_vec();
        stops.push(Part::Layouts);
        stops.extend(BUTTONS.into_iter().map(|(button, _)| button).filter(|&button| self.can(button)));
        stops.push(Part::Try);
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let area = place.area();
        if let Some(switch) = switch::at(&SWITCHES, area, x, y) {
            return Some(Part::Switch(switch));
        }
        if let Some(spot) = self.list.at(x, y) {
            return Some(Part::Layout(spot));
        }
        if self.attempt.contains(x, y) {
            return Some(Part::Try);
        }
        let mut buttons = BUTTONS.into_iter().zip(Self::button_rects(area));
        buttons.find(|((button, _), rect)| rect.contains(x, y) && self.can(*button)).map(|((button, _), _)| button)
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        let area = place.area();
        self.list.arrange(Self::list_rect(area), self.layouts.len());
        self.attempt.place(Self::field_rect(area));
        self.attempt.set_focused(place.keyboard_on() == Some(Part::Try));
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        switch::paint(painter, &SWITCHES, area, place.settings(), |switch| place.touch(Part::Switch(switch)));

        let list = self.list.rect();
        let heading = painter.bold(area.x, list.y - HEADING + 2, tr("Layouts"), theme::TEXT_MUTED);
        if self.layouts.len() > 1 {
            let words = tr("System+Space: the second one");
            let x = area.right() - font::text_width(words);
            if x > heading + 12 {
                painter.text(x, list.y - HEADING + 2, words, theme::TEXT_MUTED);
            }
        }
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Layouts),
            over: place.over(|part| match part {
                Part::Layout(spot) => Some(spot),
                _ => None,
            }),
            chosen: Some(0),
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            // The one the buttons are for shows also while the keyboard is
            // somewhere else.
            let weight = if row == self.list.cursor { font::Weight::Bold } else { font::Weight::Regular };
            let note = if row == 0 { tr("in use") } else { "" };
            let note_x = area.right() - font::text_width(note);
            painter.text_fitted(area.x, text_y(area), layouts::name(self.layouts[row]), note_x - 12 - area.x, theme::TEXT, weight);
            painter.text(note_x, text_y(area), note, theme::TEXT_MUTED);
        });

        for ((button, label), rect) in BUTTONS.into_iter().zip(Self::button_rects(area)) {
            widgets::button(painter, rect, tr(label), Look::Plain, place.touch(button).disabled(!self.can(button)));
        }
        self.attempt.paint(painter);
    }

    fn told(&self, place: &Place<'_>) -> String {
        let ids: Vec<&str> = self.layouts.iter().map(|layout| layout.id).collect();
        let mut told = format!(
            "Keyboard: shortcuts in menus {}, keyboard on {}; layouts {}, marked {}",
            yes_no(place.settings().shortcut_hints),
            place.keyboard_told(),
            ids.join(" "),
            ids.get(self.list.cursor).unwrap_or(&"nothing"),
        );
        if place.focus() == Some(Part::Try) {
            told.push_str(&format!("; tried \"{}\"", self.attempt.text()));
        }
        told
    }

    fn is_button(&self, part: Part) -> bool {
        matches!(part, Part::Add | Part::Remove | Part::Up)
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        // The rows that a click or a key goes by are those that were drawn, and
        // there may be fewer layouts by now: they can be changed elsewhere.
        self.list.cursor = self.list.cursor.min(self.layouts.len() - 1);
        match part {
            Part::Switch(switch) => switch::flip(switch, self, place),
            Part::Add if self.can(part) => self.add(place),
            Part::Remove if self.can(part) => self.remove(place),
            Part::Up if self.can(part) => self.move_up(place),
            _ => {}
        }
        // What the keyboard was on may not be of use any more.
        if self.is_button(part) && !self.can(part) {
            place.focus_on(Part::Layouts);
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match part {
            Part::Layouts if self.list.key(&key) => place.redraw(),
            Part::Layouts if key.key == Key::Delete => self.act(place, Part::Remove),
            // The field is there for whatever types something.
            Part::Try if !matches!(key.key, Key::Up | Key::Down | Key::Escape | Key::Enter) => {
                let _ = self.attempt.key(&key);
                place.redraw();
            }
            Part::Try => {}
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Switch(switch) => {
                place.focus_on(part);
                switch::flip(switch, self, place);
            }
            Part::Layout(Spot::Row(row)) => {
                place.focus_on(Part::Layouts);
                self.list.cursor = row;
            }
            Part::Layout(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Try => {
                place.focus_on(part);
                self.attempt.press(press.x, press.clicks, press.shift);
            }
            _ => place.focus_on(part),
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        let selecting = self.attempt.is_selecting();
        if selecting {
            self.attempt.drag(x);
        }
        let moves = selecting || self.list.drag(x, y);
        if moves {
            place.redraw();
        }
        moves
    }

    fn release(&mut self) {
        self.list.release();
        self.attempt.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        if self.list.wheel(x, y, rows) {
            place.redraw();
        }
    }
}
