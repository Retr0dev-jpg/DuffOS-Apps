//! The page about the keyboard: which layout it has, and a field to try it.

use alloc::format;
use alloc::string::String;

use choices::list::{List, Marks, ROW, Spot};
use choices::store;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::Weight;
use duffos_sdk::gui::keyboard::layout::{ALL, Choice};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::TextField;
use duffos_sdk::lang::tr;
use duffos_sdk::registry::system::layout_title;

use crate::guide::Guide;
use crate::page::{Page, Press};

/// Width of the list and of the field.
const WIDTH: i32 = 360;
/// Room between the two.
const GAP: i32 = 12;
/// How often the page looks at the layouts: System+Space changes them while it shows.
const REFRESH_MS: u64 = 1000;

/// What the keyboard can go to.
const LAYOUTS: usize = 0;
const TRY: usize = 1;

pub struct Keyboard {
    /// The layouts as they were when the page came into view. Each one the user goes to
    /// takes the place of the first of these, so that what he only passed by is not among
    /// them afterwards.
    before: Choice,
    list: List,
    attempt: TextField,
}

impl Keyboard {
    pub fn new() -> Self {
        Self { before: Choice::DEFAULT, list: List::new(), attempt: TextField::new("") }
    }

    /// Goes to the row of the layout in use.
    fn follow(&mut self, choice: Choice) {
        self.before = choice;
        self.list.cursor = ALL.iter().position(|layout| layout == choice.layout).unwrap_or(0);
    }

    fn take(&mut self, guide: &mut Guide) {
        let choice = self.before.with(&ALL[self.list.cursor]);
        if store::settings().keyboard != choice {
            guide.change(|settings| settings.keyboard = choice);
        }
    }
}

impl Page for Keyboard {
    fn name(&self) -> &'static str {
        "keyboard"
    }

    fn heading(&self) -> &'static str {
        tr("Which keyboard do you have?")
    }

    fn about(&self) -> &'static str {
        tr("The field below the list shows what the keys type.")
    }

    fn enter(&mut self, guide: &mut Guide) {
        self.attempt.set_text("");
        self.follow(store::settings().keyboard);
        // Whoever has chosen a language most likely has the keyboard that goes with it.
        if let Some(layout) = guide.layout.take() {
            self.list.cursor = ALL.iter().position(|other| other == layout).unwrap_or(self.list.cursor);
            self.take(guide);
        }
    }

    fn stops(&self) -> usize {
        2
    }

    fn stop_told(&self, stop: usize) -> &'static str {
        if stop == TRY { "the field" } else { "the layouts" }
    }

    fn arrange(&mut self, area: Rect, focus: Option<usize>) {
        let width = area.w.min(WIDTH);
        // Whole rows, as many as there is room for above the field.
        let rows = ((area.h - GAP - theme::CONTROL_HEIGHT - 2) / ROW).max(1) as usize;
        let height = List::height_of(rows.min(ALL.len()));
        self.list.arrange(Rect::new(area.x, area.y, width, height), ALL.len());
        self.list.show_cursor();
        self.attempt.place(Rect::new(area.x, area.y + height + GAP, width, theme::CONTROL_HEIGHT));
        self.attempt.set_hint(tr("Try it here"));
        self.attempt.set_focused(focus == Some(TRY));
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, _: &Guide, pointer: Option<(i32, i32)>, focus: Option<usize>) {
        let marks = Marks {
            focused: focus == Some(LAYOUTS),
            over: pointer.and_then(|(x, y)| self.list.at(x, y)),
            chosen: Some(self.list.cursor),
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            let weight = if row == self.list.cursor { Weight::Bold } else { Weight::Regular };
            painter.text_fitted(area.x, text_y(area), tr(layout_title(&ALL[row])), area.w, theme::TEXT, weight);
        });
        self.attempt.paint(painter);
    }

    fn over(&self, x: i32, y: i32) -> Option<usize> {
        self.list.at(x, y).map(Spot::number)
    }

    fn list(&mut self) -> Option<&mut List> {
        Some(&mut self.list)
    }

    fn field(&mut self) -> Option<&mut TextField> {
        Some(&mut self.attempt)
    }

    fn key(&mut self, guide: &mut Guide, stop: usize, key: &KeyEvent) -> bool {
        if stop == LAYOUTS {
            let moves = self.list.key(key);
            if moves {
                self.take(guide);
            }
            return moves;
        }
        // The field is there for whatever types something.
        let types = !matches!(key.key, Key::Enter | Key::Up | Key::Down);
        if types {
            let _ = self.attempt.key(key);
        }
        types
    }

    fn press(&mut self, guide: &mut Guide, press: Press) -> Option<usize> {
        if self.attempt.contains(press.x, press.y) {
            self.attempt.press(press.x, press.clicks, press.shift);
            return Some(TRY);
        }
        if self.list.press(press.x, press.y)?.is_some() {
            self.take(guide);
        }
        Some(LAYOUTS)
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self) {
        let choice = store::settings().keyboard;
        if *choice.layout != ALL[self.list.cursor] {
            self.follow(choice);
        }
    }

    fn told(&self, _: &Guide) -> String {
        format!("{}, tried \"{}\"", ALL[self.list.cursor].id, self.attempt.text())
    }
}
