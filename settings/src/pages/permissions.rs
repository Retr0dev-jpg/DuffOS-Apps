//! The page "Permissions" of Settings: what the programs may do that are not of the system.
//!
//! It shows the same thing from two sides. One is a list of the programs: those that were installed, and
//! any other one that the user has answered about, with a switch for each permission that the chosen one asks
//! for. The other is a list of the permissions, with a switch for each program that asks for the chosen one.
//! A program that is running loses what is switched off at once.
//!
//! A page of its own, and not a part of "Apps": most of what is said here is about programs that were never
//! installed, and who can use the network is no question about one of them.
//!
//! On a computer with accounts everybody switches for himself. With the box below the list ticked it is for everybody
//! who uses the computer, and an administrator is asked for. A no for everybody nobody can switch on for himself.
//!
//! How the answers are kept is in `duffos_sdk::permissions`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look, Touch};
use duffos_sdk::lang::{Name, said, shown, t, tf, tr, tr_name};
use duffos_sdk::permissions::{self, Program, Programs, Stand, WORDS, Whose, Word};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::{Error, rights, test_line, users};

use crate::list::{List, Marks, Spot};
use crate::page::{self, Page, Press, activates};

/// Height of a row, which has two lines of text.
const TALL_ROW: i32 = 46;
/// Height of what stands above the list of a program, or of a permission.
const HEAD: i32 = 44;
/// Room between the list and the line below it.
const GAP: i32 = 12;
/// Room between a text and what stands at the right of it.
const TEXT_GAP: i32 = 12;

/// How often the page looks whether the user has answered a question of the system.
const REFRESH_MS: u64 = 1_000;

/// The buttons that go from one side to the other.
const BY_PERMISSION: &str = t!("Show the permissions");
const BY_PROGRAM: &str = t!("Show the programs");
/// The button that takes back what was said about a program.
const FORGET: &str = t!("Forget");
/// The button that leads to the servers of a program, and the page they are on.
const SERVERS: &str = t!("Servers");
const FIREWALL: &str = "Firewall";
/// The box for an administrator.
const FOR_EVERYBODY: &str = t!("For everybody on this computer");

/// What of the page the keyboard can be on and the pointer over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The list, whatever is in it.
    List,
    /// A row of it, or its scroll bar, under the pointer.
    InList(Spot),
    /// The button to the other side.
    OtherSide,
    /// The button back to the whole list.
    Back,
    /// The button to the servers that the program may reach.
    Servers,
    Everybody,
    Forget,
}

type Place<'a> = page::Place<'a, Part>;

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shows {
    Programs,
    Words,
    /// What the program may do whose record is at this place.
    Program(String),
    /// Which programs may do this.
    Word(Word),
}

/// A switch: a permission of a program, by its number.
type Switch = (usize, Word);

pub struct Permissions {
    /// Nothing before the page was shown for the first time: it takes reading all these programs.
    programs: Option<Programs>,
    shows: Shows,
    /// Whether the switches are those for everybody.
    for_everybody: bool,
    list: List,
}

/// The programs that ask for this permission, by their numbers.
fn asking(programs: &[Program], word: Word) -> impl Iterator<Item = usize> {
    programs.iter().zip(0..).filter(move |(program, _)| program.words().contains(&word)).map(|(_, index)| index)
}

/// How something stands, for the automated tests.
fn stand_told(stand: Stand) -> &'static str {
    match stand {
        Stand::Open => "open",
        Stand::Yes => "yes",
        Stand::No => "no",
        Stand::NoForAll => "no for everybody",
    }
}

impl Permissions {
    fn all(&self) -> &[Program] {
        self.programs.as_ref().map_or(&[], Programs::all)
    }

    /// Whose answers the switches are.
    fn whose(&self) -> Whose {
        if self.for_everybody { Whose::Computer } else { Whose::User }
    }

    /// How a switch stands. For everybody it is what the administrators have said, and for the user what it comes to
    /// for him.
    fn stand(&self, (index, word): Switch) -> Stand {
        let record = &self.all()[index].record;
        if !self.for_everybody {
            return record.stand(word);
        }
        match permissions::stand(None, record.common, word) {
            Stand::NoForAll => Stand::No,
            other => other,
        }
    }

    /// The switches in the list, from its top down. None where it lists programs or permissions.
    fn switches(&self) -> Vec<Switch> {
        match &self.shows {
            Shows::Programs | Shows::Words => Vec::new(),
            Shows::Program(place) => match self.numbered(place) {
                Some(index) => self.all()[index].words().into_iter().map(|word| (index, word)).collect(),
                None => Vec::new(),
            },
            Shows::Word(word) => asking(self.all(), *word).map(|index| (index, *word)).collect(),
        }
    }

    /// The number of the program whose record is at this place.
    fn numbered(&self, place: &str) -> Option<usize> {
        self.all().iter().position(|program| program.record.place == place)
    }

    /// The program that the page is about, if it is about one.
    fn chosen(&self) -> Option<&Program> {
        let Shows::Program(place) = &self.shows else {
            return None;
        };
        self.numbered(place).map(|index| &self.all()[index])
    }

    fn rows(&self) -> usize {
        match &self.shows {
            Shows::Programs => self.all().len(),
            Shows::Words => WORDS.len(),
            Shows::Program(_) | Shows::Word(_) => self.switches().len(),
        }
    }

    /// Whether the page is about one program or one permission.
    fn is_inside(&self) -> bool {
        matches!(self.shows, Shows::Program(_) | Shows::Word(_))
    }

    /// Reads again which programs there are and what was said about them.
    fn read_programs(&mut self) {
        self.programs.get_or_insert_default().read();
        let is_gone = matches!(&self.shows, Shows::Program(place) if self.numbered(place).is_none());
        if is_gone {
            // It was taken off the system, or forgotten.
            self.shows = Shows::Programs;
        }
        self.list.cursor = self.list.cursor.min(self.rows().saturating_sub(1));
    }

    // --- Layout -------------------------------------------------------------

    fn line_below(area: Rect) -> Rect {
        Rect::new(area.x, area.bottom() - theme::CONTROL_HEIGHT, area.w, theme::CONTROL_HEIGHT)
    }

    fn list_rect(&self, area: Rect) -> Rect {
        let top = if self.is_inside() { area.y + HEAD } else { area.y };
        let has_line = !self.is_inside() || self.has_forget() || users::has_accounts();
        let bottom = if has_line { Self::line_below(area).y - GAP } else { area.bottom() };
        Rect::new(area.x, top, area.w, (bottom - top).max(TALL_ROW + 2))
    }

    fn other_side(&self) -> &'static str {
        if self.shows == Shows::Words { BY_PROGRAM } else { BY_PERMISSION }
    }

    /// The buttons and the box that there are, each with its place.
    fn controls(&self, area: Rect) -> Vec<(Part, Rect)> {
        let line = Self::line_below(area);
        if !self.is_inside() {
            return vec![(Part::OtherSide, Rect::new(line.x, line.y, widgets::button_width(tr(self.other_side())), line.h))];
        }
        let side = theme::CONTROL_HEIGHT;
        let mut controls = vec![(Part::Back, Rect::new(area.x, area.y, side, side))];
        if self.has_servers() {
            let width = widgets::button_width(tr(SERVERS));
            controls.push((Part::Servers, Rect::new(area.right() - width, area.y, width, side)));
        }
        if users::has_accounts() {
            let width = widgets::TICK_BOX + 8 + font::text_width(tr(FOR_EVERYBODY));
            controls.push((Part::Everybody, Rect::new(line.x, line.y + (line.h - widgets::TICK_LINE) / 2, width, widgets::TICK_LINE)));
        }
        if self.has_forget() {
            let width = widgets::button_width(tr(FORGET));
            controls.push((Part::Forget, Rect::new(line.right() - width, line.y, width, line.h)));
        }
        controls
    }

    /// Whether the page is about a program that uses the network. Which servers it may reach is said on another page.
    fn has_servers(&self) -> bool {
        self.chosen().is_some_and(|program| program.asks.has(Word::Network) || program.asks.has(Word::NetworkListen))
    }

    fn has_forget(&self) -> bool {
        matches!(self.shows, Shows::Program(_))
    }

    /// Whose answers go when a program is forgotten. Where nobody has an account, what was agreed to at the
    /// installation is the user's own as well, and goes first: for a moment there is less then, and never more.
    fn forgets(&self) -> &'static [Whose] {
        match (self.for_everybody, users::has_accounts()) {
            (true, _) => &[Whose::Computer],
            (false, true) => &[Whose::User],
            (false, false) => &[Whose::Computer, Whose::User],
        }
    }

    /// Whether there is something to be forgotten.
    fn can_forget(&self) -> bool {
        self.chosen().is_some_and(|program| self.forgets().iter().any(|whose| program.record.said_by(*whose).is_some()))
    }

    // --- What can be done -----------------------------------------------------

    fn show(&mut self, shows: Shows) {
        self.shows = shows;
        self.list = List::with_rows_of(TALL_ROW);
    }

    /// Goes back to the whole list, to the row that this was.
    fn go_back(&mut self, place: &mut Place<'_>) {
        let row = match &self.shows {
            Shows::Program(record) => self.numbered(record),
            Shows::Word(word) => WORDS.iter().position(|other| other == word),
            Shows::Programs | Shows::Words => return,
        };
        let is_word = matches!(self.shows, Shows::Word(_));
        self.show(if is_word { Shows::Words } else { Shows::Programs });
        self.for_everybody = false;
        self.list.cursor = row.unwrap_or(0);
        place.focus_on(Part::List);
        place.redraw();
    }

    /// What a click on a row does, or Enter: it goes into what the row is about, or turns the switch.
    fn act_on_row(&mut self, place: &mut Place<'_>, row: usize) {
        match &self.shows {
            Shows::Programs => {
                if let Some(record) = self.all().get(row).map(|program| program.record.place.clone()) {
                    self.show(Shows::Program(record));
                }
            }
            Shows::Words => {
                if let Some(word) = WORDS.get(row) {
                    self.show(Shows::Word(*word));
                }
            }
            Shows::Program(_) | Shows::Word(_) => {
                if let Some(&switch) = self.switches().get(row) {
                    self.flip(place, switch);
                }
            }
        }
        place.redraw();
    }

    /// Turns a switch round.
    fn flip(&mut self, place: &mut Place<'_>, switch: Switch) {
        let (index, word) = switch;
        let program = self.all()[index].clone();
        let stand = self.stand(switch);
        let name = program.record.name.clone();
        if stand == Stand::NoForAll && users::has_accounts() {
            let text = tr("An administrator has said no to this for everybody who uses this computer. To change that, tick the box below the list.");
            place.tell(self, Dialog::message(tr_name(&name), text));
            return;
        }
        let on = stand != Stand::Yes;
        // Where nobody has an account a no for everybody is one of the user's own.
        let also_for_everybody = stand == Stand::NoForAll;
        let whose: &[Whose] = match (self.for_everybody, also_for_everybody) {
            (true, _) => &[Whose::Computer],
            (false, true) => &[Whose::Computer, Whose::User],
            (false, false) => &[Whose::User],
        };
        self.change(place, &program, |program| whose.iter().try_for_each(|whose| permissions::say(*whose, program, word, on)));
        if self.all().iter().any(|now| now.record.place == program.record.place && now.record.said_by(self.whose()) != program.record.said_by(self.whose())) {
            let for_whom = if self.for_everybody { ", for everybody" } else { "" };
            let what = if on { "Allowed" } else { "Refused" };
            let _ = system::write_log(LogLevel::Info, &format!("{what} {name}: {} (in Settings{for_whom})", word.shown()));
            test_line!("settings", "{what} {name} {}{for_whom}", word.name());
        }
    }

    /// Takes back what was said about the program that is chosen.
    fn forget(&mut self, place: &mut Place<'_>) {
        let Some(program) = self.chosen().filter(|_| self.can_forget()).cloned() else {
            return;
        };
        let whose = self.forgets();
        self.change(place, &program, |program| whose.iter().try_for_each(|whose| permissions::forget(*whose, program)));
        if !self.can_forget() {
            test_line!("settings", "forgot what was said about {}", program.record.name);
        }
    }

    /// Does something about a program that is written down, and shows what holds then.
    fn change(&mut self, place: &mut Place<'_>, program: &Program, what: impl Fn(&Program) -> Result<(), Error>) {
        // The page as it is, should there be a question now.
        place.draw(self);
        let name = &program.record.name;
        let wish = said!("Change what {name} may do", name = Name(name));
        let done = rights::with_administrator(&wish, || what(program));
        self.read_programs();
        place.redraw();
        match done {
            // Whoever has said no knows why nothing happens.
            Ok(()) | Err(Error::Cancelled) => {}
            Err(error) => {
                test_line!("settings", "what {name} may do was not written down: {}", error.message());
                let text = tf!("What {name} may do could not be changed: {error}.", name = tr_name(name), error = shown(&error));
                place.tell(self, Dialog::message(tr("Permissions"), &text).warning());
            }
        }
    }

    // --- Painting ---------------------------------------------------------------

    /// Paints the two lines of a row, with its picture before them. `right` is where what stands at the right
    /// of them begins.
    fn paint_row(painter: &mut Painter<'_, '_>, row: Rect, icon: Icon, lines: [&str; 2], right: i32) {
        let side = icons::SMALL as i32;
        painter.icon(icon, icons::SMALL, row.x - side - 8, row.y + (row.h - side) / 2, theme::TEXT);
        let room = right - TEXT_GAP - row.x;
        painter.text_fitted(row.x, row.y + 6, lines[0], room, theme::TEXT, Weight::Regular);
        painter.text_fitted(row.x, row.y + 24, lines[1], room, theme::TEXT_MUTED, Weight::Regular);
    }

    /// Paints a row that leads to more, with a text at its right.
    fn paint_way(painter: &mut Painter<'_, '_>, row: Rect, icon: Icon, lines: [&str; 2], count: &str) {
        let side = icons::SMALL as i32;
        let arrow = row.right() - side;
        painter.icon(Icon::ChevronRight, icons::SMALL, arrow, row.y + (row.h - side) / 2, theme::TEXT_MUTED);
        let count_x = arrow - 8 - font::text_width(count);
        painter.text(count_x, text_y(row), count, theme::TEXT_MUTED);
        Self::paint_row(painter, row, icon, lines, count_x);
    }

    /// Paints a row with a switch.
    fn paint_switch(&self, painter: &mut Painter<'_, '_>, row: Rect, switch: Switch, hovered: bool) {
        let (index, word) = switch;
        let program = &self.all()[index];
        let stand = self.stand(switch);
        let (width, height) = widgets::SWITCH_SIZE;
        let knob = Rect::new(row.right() - width, row.y + (row.h - height) / 2, width, height);
        let is_fixed = stand == Stand::NoForAll && users::has_accounts();
        widgets::switch(painter, knob, stand == Stand::Yes, Touch::new(hovered && !is_fixed, false));
        let how = match stand {
            Stand::Open if self.for_everybody => tr("Each user is asked when it is needed."),
            Stand::Open => tr("You are asked when it is needed."),
            Stand::Yes if word == Word::Network && matches!(self.shows, Shows::Program(_)) => {
                tr("Allowed, as far as the page Firewall says")
            }
            Stand::Yes => tr("Allowed"),
            Stand::No => tr("Refused"),
            Stand::NoForAll => tr("Refused for everybody"),
        };
        let is_program = matches!(self.shows, Shows::Word(_));
        let (icon, name) = if is_program {
            (Self::icon_of(program), String::from(tr_name(&program.record.name)))
        } else {
            (word.icon(), permissions::sentence(word))
        };
        Self::paint_row(painter, row, icon, [&name, how], knob.x);
    }

    fn icon_of(program: &Program) -> Icon {
        if program.version.is_some() { Icon::Package } else { Icon::Program }
    }

    /// What is known of a program: its version if it was installed, or else where its file was.
    fn about_program(program: &Program) -> String {
        match (&program.version, &program.record.from) {
            (Some(version), _) => tf!("Installed, version {version}", version = version),
            (None, Some(file)) => file.clone(),
            (None, None) => String::from(tr("It is not installed any more.")),
        }
    }

    /// How much of what a program asks for it may.
    fn count_of(program: &Program) -> String {
        let asks: Vec<Word> = program.asks.words().collect();
        let may = asks.iter().filter(|word| program.record.stand(**word) == Stand::Yes).count();
        match asks.len() {
            0 => String::from(tr("asks for nothing")),
            all => tf!("{may} of {all} allowed", may = may, all = all),
        }
    }

    /// How many programs may do something.
    fn holders_of(&self, word: Word) -> usize {
        asking(self.all(), word).filter(|index| self.all()[*index].record.stand(word) == Stand::Yes).count()
    }

    fn paint_head(&self, painter: &mut Painter<'_, '_>, area: Rect) {
        let (icon, name, about) = match &self.shows {
            Shows::Programs | Shows::Words => return,
            Shows::Program(_) => match self.chosen() {
                Some(program) => {
                    (Self::icon_of(program), String::from(tr_name(&program.record.name)), Self::about_program(program))
                }
                None => return,
            },
            Shows::Word(word) => {
                (word.icon(), permissions::sentence(*word), String::from(tr("The programs that ask for it:")))
            }
        };
        let side = icons::SMALL as i32;
        let x = area.x + theme::CONTROL_HEIGHT + 10;
        painter.icon(icon, icons::SMALL, x, area.y + 6, theme::TEXT);
        let x = x + side + 8;
        let servers = self.controls(area).into_iter().find(|(part, _)| *part == Part::Servers);
        let room = servers.map_or(area.right(), |(_, button)| button.x - TEXT_GAP) - x;
        painter.text_fitted(x, area.y, &name, room, theme::TEXT, Weight::Bold);
        painter.text_fitted(x, area.y + 18, &about, room, theme::TEXT_MUTED, Weight::Regular);
    }

    /// What stands in a list without rows.
    fn nothing(&self) -> &'static str {
        match self.shows {
            Shows::Programs | Shows::Words => tr("No program has asked for a permission yet. Those of the system need none, and are not listed here."),
            Shows::Program(_) => tr("It asks for no permissions."),
            Shows::Word(_) => tr("No program asks for it."),
        }
    }
}

impl Page for Permissions {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Self { programs: None, shows: Shows::Programs, for_everybody: false, list: List::with_rows_of(TALL_ROW) }
    }

    fn title(&self) -> &'static str {
        t!("Permissions")
    }

    fn icon(&self) -> Icon {
        Icon::Lock
    }

    fn about(&self) -> &'static str {
        t!("What programs may do that are not of the system.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.show(Shows::Programs);
        self.for_everybody = false;
        self.read_programs();
        place.redraw();
    }

    fn come_for(&mut self, place: &mut Place<'_>, what: &str) {
        if self.numbered(what).is_some() {
            self.show(Shows::Program(String::from(what)));
            place.focus_on(Part::List);
        }
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.programs.is_some() {
            self.read_programs();
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        let changed = self.programs.as_ref().is_some_and(Programs::is_out_of_date);
        if changed {
            self.read_programs();
        }
        changed
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        let (rect, rows) = (self.list_rect(place.area()), self.rows());
        self.list.arrange(rect, rows);
    }

    fn stops(&self, place: &Place<'_>) -> Vec<Part> {
        let controls = self.controls(place.area());
        let is_there = |part: Part| part != Part::Forget || self.can_forget();
        let buttons = controls.into_iter().map(|(part, _)| part).filter(|part| is_there(*part));
        // What stands above the list comes last all the same: the list is what one wants first.
        let (back, others): (Vec<Part>, Vec<Part>) = buttons.partition(|part| matches!(part, Part::Back | Part::Servers));
        [Part::List].into_iter().chain(others).chain(back).collect()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let control = self.controls(place.area()).into_iter().find(|(_, rect)| rect.contains(x, y));
        control.map(|(part, _)| part).or_else(|| self.list.at(x, y).map(Part::InList))
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        self.paint_head(painter, area);
        let over = place.over(|part| if let Part::InList(spot) = part { Some(spot) } else { None });
        let marks = Marks { focused: place.keyboard_on() == Some(Part::List), over, chosen: None };
        let switches = self.switches();
        self.list.paint(painter, &marks, |painter, index, row| match &self.shows {
            Shows::Programs => {
                let program = &self.all()[index];
                let lines = [tr_name(&program.record.name), &Self::about_program(program)];
                Self::paint_way(painter, row, Self::icon_of(program), lines, &Self::count_of(program));
            }
            Shows::Words => {
                let word = WORDS[index];
                let (asking, may) = (asking(self.all(), word).count(), self.holders_of(word));
                let about = match asking {
                    0 => String::from(tr("No program asks for it.")),
                    _ => tf!("Programs that may do it: {may} of {all}", may = may, all = asking),
                };
                Self::paint_way(painter, row, word.icon(), [&permissions::sentence(word), &about], "");
            }
            Shows::Program(_) | Shows::Word(_) => {
                self.paint_switch(painter, row, switches[index], over == Some(Spot::Row(index)));
            }
        });
        if self.rows() == 0 {
            let list = self.list.rect();
            let columns = ((list.w - 24) / font::CELL_W as i32).max(1) as usize;
            for (line, words) in widgets::wrap(self.nothing(), columns).iter().zip(0..) {
                painter.text(list.x + 12, list.y + 12 + words * 20, line, theme::TEXT_MUTED);
            }
        }
        for (part, rect) in self.controls(area) {
            match part {
                Part::OtherSide => widgets::button(painter, rect, tr(self.other_side()), Look::Plain, place.touch(part)),
                Part::Back => widgets::icon_button(painter, rect, Icon::Back, place.touch(part)),
                Part::Servers => widgets::button(painter, rect, tr(SERVERS), Look::Plain, place.touch(part)),
                Part::Forget => {
                    widgets::button(painter, rect, tr(FORGET), Look::Plain, place.touch(part).disabled(!self.can_forget()));
                }
                Part::Everybody => {
                    let (hovered, focused) = (place.is_over(part), place.keyboard_on() == Some(part));
                    widgets::tick_box(painter, rect, rect.right(), tr(FOR_EVERYBODY), self.for_everybody, hovered, focused);
                }
                Part::List | Part::InList(_) => {}
            }
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let row = self.list.cursor;
        let (what, marked) = match &self.shows {
            Shows::Programs => {
                let all: Vec<String> =
                    self.all().iter().map(|program| format!("{} ({})", program.record.name, program.asks)).collect();
                (format!("programs: {}", all.join(", ")), self.all().get(row).map(|program| program.record.name.as_str()))
            }
            Shows::Words => (String::from("all of them"), WORDS.get(row).map(|word| word.name())),
            Shows::Program(_) | Shows::Word(_) => {
                let switches = self.switches();
                let told = |switch: &Switch| {
                    let (index, word) = *switch;
                    if matches!(self.shows, Shows::Word(_)) { self.all()[index].record.name.as_str() } else { word.name() }
                };
                let all: Vec<String> =
                    switches.iter().map(|switch| format!("{} {}", told(switch), stand_told(self.stand(*switch)))).collect();
                let name = match &self.shows {
                    Shows::Word(word) => word.name(),
                    _ => self.chosen().map_or("nothing", |program| program.record.name.as_str()),
                };
                let for_whom = if self.for_everybody { " for everybody" } else { "" };
                (format!("{name}{for_whom}: {}", all.join(", ")), switches.get(row).map(told))
            }
        };
        format!("Permissions: {what}; marked {}, keyboard on {}", marked.unwrap_or("nothing"), place.keyboard_told())
    }

    fn is_button(&self, part: Part) -> bool {
        matches!(part, Part::OtherSide | Part::Back | Part::Servers | Part::Forget)
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::List => self.act_on_row(place, self.list.cursor),
            Part::InList(_) => {}
            Part::OtherSide => {
                self.show(if self.shows == Shows::Words { Shows::Programs } else { Shows::Words });
                place.redraw();
            }
            Part::Back => self.go_back(place),
            Part::Servers => {
                if let Shows::Program(record) = &self.shows {
                    place.lead_to(FIREWALL, record);
                }
            }
            Part::Everybody => {
                self.for_everybody = !self.for_everybody;
                place.redraw();
            }
            Part::Forget => {
                self.forget(place);
                if !self.can_forget() {
                    place.focus_on(Part::List);
                }
            }
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match (part, key.key) {
            (_, Key::Backspace | Key::Escape) if self.is_inside() => self.go_back(place),
            (Part::List, Key::Left) if self.is_inside() => self.go_back(place),
            (Part::List, Key::Right) if !self.is_inside() => self.act(place, part),
            (Part::List, _) if self.list.key(&key) => place.redraw(),
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::InList(Spot::Row(row)) => {
                place.focus_on(Part::List);
                self.list.cursor = row;
                self.act_on_row(place, row);
            }
            Part::InList(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Everybody => {
                place.focus_on(part);
                self.act(place, part);
            }
            Part::Forget if !self.can_forget() => {}
            _ => place.focus_on(part),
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
        // A notch is so many rows of a list with low ones.
        if self.list.wheel(x, y, rows.signum()) {
            place.redraw();
        }
    }
}
