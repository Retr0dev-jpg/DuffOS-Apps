//! The page "Language" of Settings: the languages the system has texts in.
//!
//! English is in the programs themselves; every other language is a folder of
//! `/System/Languages`, and calls itself what its file `language.txt` says. A
//! click puts a language to use everywhere at once, in this window as well.
//! Where the keyboard that goes with it is another one than that in use, the
//! page asks whether to take it too, in the new language already.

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
use duffos_sdk::gui::widgets::Dialog;
use duffos_sdk::lang::{ENGLISH, Locale, Moment, files as texts, shown, t, tf, tr};
use duffos_sdk::registry::system::{self as stored, Settings};
use duffos_sdk::{appearance, fs, time};

use crate::layouts;
use crate::list::{List, Marks, Spot};
use crate::page::{self, Press, activates};

/// The picture of the page: a globe, in lines.
const ICON: &str = "tint ring 32 32 25 5, line 9 32 55 32 4, line 32 9 23 20 4, line 23 20 21 32 4, \
                    line 21 32 23 44 4, line 23 44 32 55 4, line 32 9 41 20 4, line 41 20 43 32 4, \
                    line 43 32 41 44 4, line 41 44 32 55 4";
/// Width of the list, as that of the sizes of the screen has it.
const LIST_WIDTH: i32 = 300;
/// The fewest rows the list has, also where there are fewer languages.
const FEWEST_ROWS: usize = 4;
/// What stands below the list: a heading and two lines.
const LINE: i32 = 20;
const BELOW: i32 = 12 + 3 * LINE;
/// A number and a size to show how a language writes them.
const A_NUMBER: u64 = 1_234_567;
const A_SIZE: u64 = 2_621_440;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The list of the languages.
    Languages,
    /// A row of it, under the pointer, or its scroll bar.
    Language(Spot),
}

type Place<'a> = page::Place<'a, Part>;

/// A language there are texts in.
struct Offered {
    language: stored::Language,
    locale: Locale,
}

impl Offered {
    /// What the language calls itself. A file that lacks the name has the
    /// English one, and there the tag says more.
    fn name(&self) -> &str {
        let nameless = self.language != stored::Language::ENGLISH && self.locale.name() == ENGLISH.name();
        if nameless { self.language.tag() } else { self.locale.name() }
    }
}

pub struct Language {
    offered: Vec<Offered>,
    list: List,
}

/// The languages there are texts in: English, and the folders that have a file
/// with the name of a language in them, in the order of these names.
fn all() -> Vec<Offered> {
    let entries = fs::list(texts::FOLDER).unwrap_or_default();
    let mut others: Vec<Offered> = entries
        .iter()
        .filter(|entry| entry.is_folder)
        .filter_map(|entry| {
            let language = stored::Language::parse(&entry.name).filter(|language| *language != stored::Language::ENGLISH)?;
            let text = fs::read_to_string(&texts::path(language.tag(), texts::LANGUAGE)).ok()?;
            let (locale, _) = Locale::parse(&text);
            Some(Offered { language, locale })
        })
        .collect();
    others.sort_by(|one, other| one.name().cmp(other.name()));
    let english = Offered {
        language: stored::Language::ENGLISH,
        locale: ENGLISH.clone(),
    };
    let mut offered = vec![english];
    offered.extend(others);
    offered
}

impl Language {
    /// The row of the language that is set, if there are texts in it.
    fn chosen_row(&self, settings: &Settings) -> Option<usize> {
        self.offered.iter().position(|offered| offered.language == settings.language)
    }

    fn list_rect(&self, area: Rect) -> Rect {
        let wanted = List::height_of(self.offered.len().max(FEWEST_ROWS));
        let height = wanted.min(area.h - BELOW).max(List::height_of(1));
        Rect::new(area.x, area.y, area.w.min(LIST_WIDTH), height)
    }

    fn take(&mut self, place: &mut Place<'_>, row: usize) {
        let Some(offered) = self.offered.get(row) else {
            return;
        };
        let (language, layout) = (offered.language, String::from(offered.locale.layout()));
        self.list.cursor = row;
        self.list.show_cursor();
        if language == place.settings().language {
            return;
        }
        place.change(self, |settings| settings.language = language);
        // The window would hear of it as an event, and by then the question
        // has been asked.
        appearance::refresh();
        place.redraw();
        let in_use = layouts::chosen();
        if place.settings().language == language && layouts::exists(&layout) && in_use.first() != Some(&layout) {
            self.offer_layout(place, &layout);
        }
    }

    /// Asks whether the keyboard is to go with the language.
    fn offer_layout(&mut self, place: &mut Place<'_>, layout: &str) {
        let question = tf!("Use the {layout} keyboard too?", layout = layouts::name(layout));
        let answers = [tr("Use it"), tr("Leave it as it is")];
        if place.tell(self, Dialog::confirm(tr("Keyboard"), &question, &answers)) != 0 {
            return;
        }
        if let Err(error) = layouts::put_to_use(layout) {
            let text = tf!("The setting could not be changed: {error}.", error = shown(&error));
            place.tell(self, Dialog::message(tr("Keyboard"), &text).warning());
        }
    }
}

impl page::Page for Language {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        // The folders are looked at when the user comes to the page.
        Self {
            offered: Vec::new(),
            list: List::new(),
        }
    }

    fn title(&self) -> &'static str {
        t!("Language")
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::TextFile)
    }

    fn about(&self) -> &'static str {
        t!("The language of the system and its programs.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.offered = all();
        self.list.cursor = self.chosen_row(place.settings()).unwrap_or(0);
        self.list.show_cursor();
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        vec![Part::Languages]
    }

    fn part_at(&self, _: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        self.list.at(x, y).map(Part::Language)
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        self.list.arrange(self.list_rect(place.area()), self.offered.len());
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let chosen = self.chosen_row(place.settings());
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Languages),
            over: place.over(|part| match part {
                Part::Language(spot) => Some(spot),
                Part::Languages => None,
            }),
            chosen,
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            let offered = &self.offered[row];
            let language = offered.language;
            let tag_x = area.right() - font::text_width(language.tag());
            let weight = if Some(row) == chosen { font::Weight::Bold } else { font::Weight::Regular };
            painter.text_fitted(area.x, text_y(area), offered.name(), tag_x - 12 - area.x, theme::TEXT, weight);
            painter.text(tag_x, text_y(area), language.tag(), theme::TEXT_MUTED);
        });

        // How the language the keyboard is on writes a date and numbers.
        let area = place.area();
        let y = self.list.rect().bottom() + 12;
        let mut line = |index: i32, text: &str, color| {
            painter.text_fitted(area.x, y + index * LINE, text, area.w, color, font::Weight::Regular);
        };
        if chosen.is_none() {
            let tag = place.settings().language;
            line(0, &tf!("{tag} is set, but there are no texts for it.", tag = tag.tag()), theme::TEXT);
        } else {
            line(0, tr("Dates, times and numbers look like this:"), theme::TEXT_MUTED);
        }
        let Some(Offered { locale, .. }) = self.offered.get(self.list.cursor) else {
            return;
        };
        if let Some(now) = time::now() {
            let now = moment(&now);
            line(1, &format!("{}, {}", locale.date_with_weekday(&now), locale.time(&now)), theme::TEXT);
        }
        line(2, &format!("{}   {}", locale.grouped(A_NUMBER), locale.size(A_SIZE)), theme::TEXT);
    }

    fn told(&self, place: &Place<'_>) -> String {
        let offered: Vec<&str> = self.offered.iter().map(|offered| offered.language.tag()).collect();
        format!(
            "Language: {} of {}, on {}, keyboard on {}",
            place.settings().language.tag(),
            offered.join(" "),
            offered.get(self.list.cursor).unwrap_or(&"none"),
            place.keyboard_told()
        )
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        if part == Part::Languages {
            self.take(place, self.list.cursor);
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        if self.list.key(&key) {
            place.redraw();
        } else if activates(&key) {
            self.act(place, part);
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Language(Spot::Row(row)) => {
                place.focus_on(Part::Languages);
                self.take(place, row);
            }
            Part::Language(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Languages => {}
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

/// A date and a time as the languages write them.
pub fn moment(time: &time::DateTime) -> Moment {
    Moment {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
    }
}
