//! The first page: the language. The window speaks it as soon as it is chosen.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use choices::languages::Offered;
use choices::list::{List, Marks, Spot};
use choices::store;
use duffos_sdk::appearance;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::keyboard::layout;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::lang::tr;

use crate::guide::Guide;
use crate::page::{Page, Press};

/// Width of the list: a language has a short name.
const WIDTH: i32 = 360;

pub struct Language {
    offered: Vec<Offered>,
    list: List,
}

impl Language {
    pub fn new(offered: Vec<Offered>) -> Self {
        Self { offered, list: List::new() }
    }

    /// The row of the language that is in use.
    fn chosen(&self) -> usize {
        let language = store::settings().language;
        self.offered.iter().position(|offered| offered.language == language).unwrap_or(0)
    }

    fn take(&mut self, guide: &mut Guide, row: usize) {
        let Some(offered) = self.offered.get(row) else {
            return;
        };
        let language = offered.language;
        if store::settings().language == language {
            return;
        }
        guide.layout = layout::by_id(offered.locale.layout());
        guide.change(|settings| settings.language = language);
        // The window would hear of it as an event. It is to speak the language at once.
        appearance::refresh();
    }
}

impl Page for Language {
    fn name(&self) -> &'static str {
        "language"
    }

    fn heading(&self) -> &'static str {
        tr("Welcome to DuffOS")
    }

    fn about(&self) -> &'static str {
        tr("Which language is DuffOS to speak?")
    }

    fn enter(&mut self, _: &mut Guide) {
        self.list.cursor = self.chosen();
    }

    fn stops(&self) -> usize {
        1
    }

    fn stop_told(&self, _: usize) -> &'static str {
        "the languages"
    }

    fn arrange(&mut self, area: Rect, _: Option<usize>) {
        let height = List::height_of(self.offered.len()).min(area.h);
        self.list.arrange(Rect::new(area.x, area.y, area.w.min(WIDTH), height), self.offered.len());
        self.list.show_cursor();
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, _: &Guide, pointer: Option<(i32, i32)>, focus: Option<usize>) {
        let marks = Marks {
            focused: focus.is_some(),
            over: pointer.and_then(|(x, y)| self.list.at(x, y)),
            chosen: Some(self.list.cursor),
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            self.offered[row].paint(painter, area, row == self.list.cursor);
        });
    }

    fn over(&self, x: i32, y: i32) -> Option<usize> {
        self.list.at(x, y).map(Spot::number)
    }

    fn list(&mut self) -> Option<&mut List> {
        Some(&mut self.list)
    }

    fn key(&mut self, guide: &mut Guide, _: usize, key: &KeyEvent) -> bool {
        let moves = self.list.key(key);
        if moves {
            self.take(guide, self.list.cursor);
        }
        moves
    }

    fn press(&mut self, guide: &mut Guide, press: Press) -> Option<usize> {
        if let Some(row) = self.list.press(press.x, press.y)? {
            self.take(guide, row);
        }
        Some(0)
    }

    fn told(&self, _: &Guide) -> String {
        let tags: Vec<&str> = self.offered.iter().map(|offered| offered.language.tag()).collect();
        format!("{} of {}", tags.get(self.list.cursor).unwrap_or(&"none"), tags.join(" "))
    }
}
