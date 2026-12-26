//! The page "Users" of Settings: who uses this computer.
//!
//! Without accounts it says what that means, and makes the first user. With them it
//! has the list of the users, what can be changed about the one who is marked, and
//! below that when the screen locks by itself, the lock and signing out.
//!
//! No password comes by here: the system asks for them itself, over everything else,
//! and so it does for an administrator where one is needed (`duffos_sdk::users`). The
//! calls come back when the user has answered. The list is read again once a second:
//! somebody else may have changed it.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::{Error, disklock};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon, PEOPLE};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Choice, Chooser, Dialog, Look};
use duffos_sdk::lang::{shown, t, tf, tr};
use duffos_sdk::registry::system::{LOCK_AFTER, Settings, lock_after};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::sync::Once;
use duffos_sdk::users::{self, Files, Kind, MOST, User};

use crate::list::{List, Marks, ROW, Spot};
use crate::page::{self, Press, activates};
use crate::switch;

/// How often the page looks who the users are.
const REFRESH_MS: u64 = 1000;
/// Height of a line of text.
const LINE: i32 = 18;
/// Room between two buttons, beside and below each other.
const BUTTON_GAP: i32 = 8;
const ROW_GAP: i32 = 6;
/// Room between the list and what is beside it, and between that and what is below.
const COLUMN_GAP: i32 = 16;
const GAP: i32 = 14;
/// Height of the name of the user who is marked, with the large picture beside it
/// and without it, and of the switch below.
const HEAD: i32 = icons::HUGE as i32 + 10;
const LOW_HEAD: i32 = 24;
const SWITCH: i32 = 32;

/// What the picture of a user is called, in the order of [`PEOPLE`].
const PICTURES: [&str; PEOPLE.len()] =
    [t!("Blue"), t!("Teal"), t!("Green"), t!("Violet"), t!("Rose"), t!("Amber"), t!("Graphite"), t!("Red")];

/// After how many minutes the screen can lock; none for never.
const LOCK_CHOICES: [u32; 4] = [5, 10, 30, 0];

/// A button of the page: what it is, and its label.
type Button = (Part, &'static str);

/// The button that makes the first user, and the one that makes another.
const FIRST: [Button; 1] = [(Part::Create, t!("Create a user..."))];
const ANOTHER: [Button; 1] = [(Part::Create, t!("Create..."))];
/// The buttons for the user who is marked, in two rows.
const FOR_ONE: [[Button; 2]; 2] = [
    [(Part::Name, t!("Name...")), (Part::Picture, t!("Picture..."))],
    [(Part::Password, t!("Password...")), (Part::Remove, t!("Remove..."))],
];
/// The buttons below, for whoever is signed in.
const FOR_NOW: [Button; 3] =
    [(Part::LockAfter, t!("Lock after...")), (Part::LockNow, t!("Lock now")), (Part::SignOut, t!("Sign out"))];

/// What the keyboard can be on, and the pointer over, on this page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The list of the users.
    Users,
    /// A row of it, under the pointer, or its scroll bar.
    User(Spot),
    Create,
    /// The switch: the user who is marked is an administrator.
    Administrator,
    Name,
    Picture,
    Password,
    Remove,
    LockAfter,
    LockNow,
    SignOut,
}

type Place<'a> = page::Place<'a, Part>;

pub struct Users {
    /// Nobody: the computer is used without accounts.
    users: Vec<User>,
    list: List,
    /// After how many minutes the screen locks by itself; none for never.
    lock_after: u32,
    /// What was last done, in a sentence. It stands below until something else is
    /// marked.
    said: String,
}

/// What the picture of a user looks like. There may be more of them in a later
/// version than this one knows.
fn picture_of(user: &User) -> Icon {
    PEOPLE[user.picture as usize % PEOPLE.len()]
}

/// After how long the screen locks, as a choice says it.
fn span(minutes: u32) -> String {
    match minutes {
        0 => String::from(tr("Never")),
        1 => String::from(tr("1 minute")),
        _ => tf!("{count} minutes", count = minutes),
    }
}

/// The users there are and how long it takes until the screen locks. A list that cannot
/// be had is none.
fn look() -> (Vec<User>, u32) {
    let minutes = registry::read(LOCK_AFTER).ok().flatten();
    (users::list().unwrap_or_default(), lock_after(minutes.as_ref()))
}

/// A row of buttons that stand side by side from a point on: what each is, its label, and
/// where it is.
fn side_by_side(mut x: i32, y: i32, row: &[Button]) -> Vec<(Part, &'static str, Rect)> {
    row.iter()
        .map(|&(part, label)| {
            let label = tr(label);
            let rect = Rect::new(x, y, widgets::button_width(label), theme::CONTROL_HEIGHT);
            x = rect.right() + BUTTON_GAP;
            (part, label, rect)
        })
        .collect()
}

impl Users {
    fn marked(&self) -> Option<&User> {
        self.users.get(self.list.cursor)
    }

    /// Who is signed in. Everybody who sees this page is somebody, if there are users.
    fn own(&self) -> Option<&User> {
        self.users.iter().find(|user| user.is_signed_in)
    }

    /// Marks the user with this number.
    fn mark(&mut self, number: u32) {
        if let Some(row) = self.users.iter().position(|user| user.number == number) {
            self.list.cursor = row;
            self.list.show_cursor();
        }
    }

    /// Reads who the users are. The mark stays with the one who has it.
    fn look(&mut self) -> bool {
        let (users, lock_after) = look();
        if users == self.users && lock_after == self.lock_after {
            return false;
        }
        let marked = self.marked().map(|user| user.number);
        (self.users, self.lock_after) = (users, lock_after);
        self.list.cursor = self.list.cursor.min(self.users.len().saturating_sub(1));
        if let Some(number) = marked {
            self.mark(number);
        }
        true
    }

    /// Goes on to somebody else, about whom nothing was said yet.
    fn go_to(&mut self, row: usize) {
        if row != self.list.cursor {
            self.said.clear();
        }
        self.list.cursor = row;
    }

    // --- Layout -----------------------------------------------------------------

    /// What a password does and what it does not, in lines.
    fn truth(area: Rect) -> Vec<String> {
        // That does not change while the system runs.
        static IS_ENCRYPTED: Once<bool> = Once::new();
        let words = if *IS_ENCRYPTED.get_or_init(|| disklock::of_this_system().is_ok_and(|lock| lock.is_some())) {
            tr("A password keeps others out of the running system. The disk is encrypted, and has its own.")
        } else {
            tr("A password keeps others out of the running system, not away from the disk.")
        };
        widgets::wrap(words, (area.w.max(0) as usize / font::CELL_W).max(1))
    }

    /// The top of what is below the users: the line about the lock.
    fn below(area: Rect) -> i32 {
        area.bottom() - Self::truth(area).len() as i32 * LINE - BUTTON_GAP - theme::CONTROL_HEIGHT - LINE - 4
    }

    /// The part with what can be changed about the user who is marked: as wide as its
    /// widest row of buttons.
    fn details(area: Rect) -> Rect {
        let rights = FOR_ONE.iter().filter_map(|row| side_by_side(0, 0, row).last().map(|(.., rect)| rect.right()));
        let width = rights.max().unwrap_or(0);
        Rect::new(area.right() - width, area.y, width, Self::below(area) - GAP - area.y)
    }

    /// How much room the name of the user takes: with the large picture where the window
    /// is high enough for it.
    fn head(details: Rect) -> i32 {
        let below = SWITCH + 2 * theme::CONTROL_HEIGHT + ROW_GAP;
        if details.h >= HEAD + below { HEAD } else { LOW_HEAD }
    }

    fn list_rect(area: Rect) -> Rect {
        let details = Self::details(area);
        // Whole rows, with the button below them.
        let rows = (details.h - ROW_GAP - theme::CONTROL_HEIGHT - 2) / ROW;
        Rect::new(area.x, area.y, details.x - COLUMN_GAP - area.x, List::height_of(rows.max(1) as usize))
    }

    /// What is said while there are no users, in lines: what that means, and what comes
    /// with the first one.
    fn without_accounts(area: Rect) -> [Vec<String>; 2] {
        let columns = (area.w.max(0) as usize / font::CELL_W).max(1);
        [
            tr("This computer is used without accounts. Everyone who switches it on can use everything on it."),
            tr("Users have files and settings of their own and sign in with a password. The first one is an administrator and gets the files that are there now."),
        ]
        .map(|text| widgets::wrap(text, columns))
    }

    /// Every button there is on the page now.
    fn buttons(&self, area: Rect) -> Vec<(Part, &'static str, Rect)> {
        if self.users.is_empty() {
            let lines: usize = Self::without_accounts(area).iter().map(Vec::len).sum();
            return side_by_side(area.x, area.y + lines as i32 * LINE + 2 * GAP, &FIRST);
        }
        let details = Self::details(area);
        let top = details.y + Self::head(details) + SWITCH;
        let rows: [(i32, i32, &[Button]); 4] = [
            (area.x, Self::list_rect(area).bottom() + ROW_GAP, &ANOTHER),
            (details.x, top, &FOR_ONE[0]),
            (details.x, top + theme::CONTROL_HEIGHT + ROW_GAP, &FOR_ONE[1]),
            (area.x, Self::below(area) + LINE + 4, &FOR_NOW),
        ];
        rows.into_iter().flat_map(|(x, y, row)| side_by_side(x, y, row)).collect()
    }

    /// The row of the switch that makes the user who is marked an administrator.
    fn switch_rect(area: Rect) -> Rect {
        let details = Self::details(area);
        Rect::new(details.x - 8, details.y + Self::head(details), details.w + 16, SWITCH - 4)
    }

    // --- What can be done --------------------------------------------------------

    /// Whether a button can be used now.
    fn can(&self, part: Part) -> bool {
        match part {
            Part::Create => self.users.len() < MOST,
            // Without a password the door would open to everybody.
            Part::LockAfter => self.own().is_some_and(|own| own.has_password),
            _ => true,
        }
    }

    /// Says what has come of something: nothing if the user has left a question, what went
    /// wrong if something did, and `done` below the list otherwise. Returns whether it is done.
    fn settle<T>(&mut self, place: &mut Place<'_>, result: Result<T, Error>, title: &str, done: String) -> Option<T> {
        // What the words of the error are is known until the next call fails.
        let why = result.as_ref().err().map(|error| users::describe(*error));
        self.look();
        place.redraw();
        match (result, why) {
            (Ok(value), _) => {
                self.said = done;
                return Some(value);
            }
            (Err(Error::Cancelled | Error::Interrupted), _) => {}
            (Err(_), why) => {
                let text = tf!("Nothing was changed: {error}.", error = why.unwrap_or_default());
                place.tell(self, Dialog::message(title, &text).warning());
            }
        }
        None
    }

    /// Draws the page as it is without the panel that has just been answered: the system
    /// asks something over it now.
    fn show_page(&mut self, place: &mut Place<'_>) {
        self.said.clear();
        place.redraw();
        place.draw(self);
    }

    fn create(&mut self, place: &mut Place<'_>) {
        let is_first = self.users.is_empty();
        let title = tr("Create a user");
        let text = if is_first {
            tr("What is the name of the first user? A password is asked for next.")
        } else {
            tr("What is the name of the new user? A password is asked for next.")
        };
        // The first picture that nobody has.
        let is_free = |number: &u32| !self.users.iter().any(|user| user.picture == *number);
        let picture = (0..PEOPLE.len() as u32).find(is_free).unwrap_or(0);
        // What was typed and ticked is still there when the dialog comes again.
        let (mut name, mut ticked) = (String::new(), false);
        loop {
            let mut dialog = Dialog::prompt(title, text, &name, tr("Create"));
            if !is_first {
                dialog = dialog.tick(tr("Administrator, who may change the computer"), ticked);
            }
            if place.run(self, &mut dialog) != 0 {
                return;
            }
            (name, ticked) = (dialog.value(), dialog.ticked());
            let kind = if is_first || ticked { Kind::Administrator } else { Kind::Standard };
            self.show_page(place);
            let made = users::create(&name, kind, picture);
            // Only another name helps against these.
            let again = matches!(made, Err(Error::InvalidName | Error::NameTooLong | Error::AlreadyExists));
            let done = tf!("{name} can sign in now.", name = name.trim());
            if let Some(number) = self.settle(place, made, title, done) {
                self.mark(number);
            }
            if !again {
                return;
            }
        }
    }

    fn rename(&mut self, place: &mut Place<'_>, user: &User) {
        let title = tr("Name of a user");
        let text = tf!("What is {name} to be called? The folder with the files keeps its name.", name = user.name);
        let mut name = user.name.clone();
        loop {
            let mut dialog = Dialog::prompt(title, &text, &name, tr("Change"));
            if place.run(self, &mut dialog) != 0 {
                return;
            }
            name = dialog.value();
            self.show_page(place);
            let changed = users::rename(user.number, &name);
            let again = matches!(changed, Err(Error::InvalidName | Error::NameTooLong | Error::AlreadyExists));
            self.settle(place, changed, title, String::new());
            if !again {
                return;
            }
        }
    }

    fn choose_picture(&mut self, place: &mut Place<'_>, user: &User) {
        let title = tr("Picture of a user");
        let choices = PEOPLE.iter().zip(PICTURES).map(|(icon, name)| Choice { icon: *icon, label: String::from(tr(name)) });
        let text = tf!("Which picture is to stand for {name}?", name = user.name);
        let chooser = Chooser::new(title, &text, choices.collect()).selected(user.picture as usize);
        let Some(row) = place.choose(self, chooser) else {
            return;
        };
        self.show_page(place);
        let changed = users::set_picture(user.number, row as u32);
        self.settle(place, changed, title, String::new());
    }

    fn change_password(&mut self, place: &mut Place<'_>, user: &User) {
        self.show_page(place);
        let changed = users::change_password(user.number);
        if self.settle(place, changed, tr("Password"), String::new()).is_some() {
            let has_one = self.users.iter().any(|other| other.number == user.number && other.has_password);
            self.said = if has_one {
                tf!("{name} has a new password.", name = user.name)
            } else {
                tf!("{name} has no password now.", name = user.name)
            };
        }
    }

    fn flip_kind(&mut self, place: &mut Place<'_>, user: &User) {
        let kind = match user.kind {
            Kind::Standard => Kind::Administrator,
            Kind::Administrator => Kind::Standard,
        };
        self.show_page(place);
        let changed = users::set_kind(user.number, kind);
        self.settle(place, changed, tr("Administrator"), String::new());
    }

    fn remove(&mut self, place: &mut Place<'_>, user: &User) {
        let title = tr("Remove a user");
        let is_only = self.users.len() == 1;
        let rules = |other: &User| other.number != user.number && other.kind == Kind::Administrator;
        // What the system would refuse is said before anything is asked.
        let why_not = if is_only {
            None
        } else if user.is_signed_in {
            Some(String::from(tr("Whoever is signed in can only be removed as the last user. Another administrator can do it.")))
        } else if !self.users.iter().any(rules) {
            Some(tf!("{name} is the only administrator. Make somebody else one first.", name = user.name))
        } else {
            None
        };
        if let Some(why_not) = why_not {
            place.tell(self, Dialog::message(title, &why_not));
            return;
        }
        let files = if is_only {
            let text = tf!(
                "{name} is the only user. The computer is used without accounts then: the files stay and are those of everyone who switches it on.",
                name = user.name
            );
            let question = Dialog::confirm(title, &text, &[tr("Remove"), tr("Cancel")]).warning();
            (place.tell(self, question) == 0).then_some(Files::Keep)
        } else {
            let text = tf!(
                "What is to become of the files of {name}? Files that are kept go to the administrator who allows this, into a folder in Documents.",
                name = user.name
            );
            let buttons = [tr("Keep files"), tr("Delete files"), tr("Cancel")];
            match place.tell(self, Dialog::confirm(title, &text, &buttons).warning()) {
                0 => Some(Files::Keep),
                1 => Some(Files::Delete),
                _ => None,
            }
        };
        let Some(files) = files else {
            return;
        };
        self.show_page(place);
        let removed = users::remove(user.number, files);
        self.settle(place, removed, title, tf!("{name} is no user any more.", name = user.name));
    }

    fn choose_lock(&mut self, place: &mut Place<'_>) {
        let title = tr("Lock after");
        let text = tr("After how long without a key or the mouse is the screen to lock?");
        let choices = LOCK_CHOICES.map(|minutes| Choice { icon: Icon::Lock, label: span(minutes) }).to_vec();
        let set = LOCK_CHOICES.iter().position(|minutes| *minutes == self.lock_after).unwrap_or(1);
        let Some(row) = place.choose(self, Chooser::new(title, text, choices).selected(set)) else {
            return;
        };
        let kept = registry::write(LOCK_AFTER, &Value::Number(LOCK_CHOICES[row].into()));
        self.said.clear();
        self.look();
        place.redraw();
        if let Err(error) = kept {
            let text = tf!("The setting could not be changed: {error}.", error = shown(&error));
            place.tell(self, Dialog::message(title, &text).warning());
        }
    }

    /// Does something about the user who is marked.
    fn act_on_marked(&mut self, place: &mut Place<'_>, part: Part) {
        let Some(user) = self.marked().cloned() else {
            return;
        };
        match part {
            Part::Name => self.rename(place, &user),
            Part::Picture => self.choose_picture(place, &user),
            Part::Password => self.change_password(place, &user),
            Part::Administrator => self.flip_kind(place, &user),
            Part::Remove => self.remove(place, &user),
            _ => {}
        }
    }

    // --- Painting -------------------------------------------------------------------

    fn paint_without_accounts(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let mut y = area.y;
        for (lines, colour) in Self::without_accounts(area).into_iter().zip([theme::TEXT, theme::TEXT_MUTED]) {
            for line in lines {
                painter.text(area.x, y, &line, colour);
                y += LINE;
            }
            y += GAP;
        }
    }

    fn paint_list(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Users),
            over: place.over(|part| match part {
                Part::User(spot) => Some(spot),
                _ => None,
            }),
            chosen: None,
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            let Some(user) = self.users.get(row) else {
                return;
            };
            // The picture stands where other lists have the mark of what is chosen.
            let (x, y) = (area.x - 8 - icons::SMALL as i32, area.y + (area.h - icons::SMALL as i32) / 2);
            painter.icon(picture_of(user), icons::SMALL, x, y, theme::TEXT);
            // The one the buttons are for shows also while the keyboard is somewhere else.
            let weight = if row == self.list.cursor { font::Weight::Bold } else { font::Weight::Regular };
            painter.text_fitted(area.x, text_y(area), &user.name, area.w, theme::TEXT, weight);
        });
    }

    /// The user who is marked, and what can be changed about him.
    fn paint_details(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>, user: &User) {
        let area = place.area();
        let details = Self::details(area);
        let (bold, plain) = (font::Weight::Bold, font::Weight::Regular);
        if Self::head(details) == HEAD {
            painter.icon(picture_of(user), icons::HUGE, details.x, details.y, theme::TEXT);
            let x = details.x + icons::HUGE as i32 + 12;
            painter.text_fitted(x, details.y + 6, &user.name, details.right() - x, theme::TEXT, bold);
            let state = match (user.is_signed_in, user.has_password) {
                (true, _) => tr("signed in"),
                (false, true) => tr("not signed in"),
                (false, false) => tr("has no password"),
            };
            painter.text_fitted(x, details.y + 6 + LINE + 2, state, details.right() - x, theme::TEXT_MUTED, plain);
        } else {
            painter.icon(picture_of(user), icons::LARGE, details.x, details.y, theme::TEXT);
            let x = details.x + icons::LARGE as i32 + 8;
            painter.text_fitted(x, details.y + 2, &user.name, details.right() - x, theme::TEXT, bold);
        }
        let row = Self::switch_rect(area);
        let is_administrator = user.kind == Kind::Administrator;
        let room = switch::paint_knob(painter, row, is_administrator, place.touch(Part::Administrator));
        painter.text_fitted(row.x + 8, text_y(row), tr("Administrator"), room, theme::TEXT, plain);
    }

    /// The line below the users: what was done, or else when the screen locks.
    fn paint_line(&self, painter: &mut Painter<'_, '_>, area: Rect) {
        let line = match (self.said.as_str(), self.own().is_some_and(|own| own.has_password), self.lock_after) {
            ("", false, _) => String::from(tr("Without a password it does not lock by itself.")),
            ("", true, 0) => String::from(tr("The screen does not lock by itself.")),
            ("", true, minutes) => tf!("The screen locks after: {span}.", span = span(minutes)),
            (said, ..) => String::from(said),
        };
        painter.text_fitted(area.x, Self::below(area), &line, area.w, theme::TEXT, font::Weight::Regular);
    }
}

impl page::Page for Users {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        let (users, lock_after) = look();
        let mut this = Self { users, list: List::new(), lock_after, said: String::new() };
        this.list.cursor = this.users.iter().position(|user| user.is_signed_in).unwrap_or(0);
        this
    }

    fn title(&self) -> &'static str {
        t!("Users")
    }

    fn icon(&self) -> Icon {
        Icon::Users
    }

    fn about(&self) -> &'static str {
        t!("Who uses this computer, and with what password.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.said.clear();
        self.read(place);
        self.list.cursor = self.users.iter().position(|user| user.is_signed_in).unwrap_or(0);
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.look() {
            // What the keyboard was on may not be there any more.
            if self.users.is_empty() && place.focus().is_some() {
                place.focus_on(Part::Create);
            }
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        self.look()
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        if self.users.is_empty() {
            return vec![Part::Create];
        }
        let mut stops = vec![Part::Users, Part::Create, Part::Administrator];
        stops.extend(FOR_ONE.into_iter().flatten().map(|(part, _)| part));
        stops.extend(FOR_NOW.map(|(part, _)| part));
        stops.retain(|part| self.can(*part));
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if !self.users.is_empty()
            && let Some(spot) = self.list.at(x, y)
        {
            return Some(Part::User(spot));
        }
        if !self.users.is_empty() && Self::switch_rect(place.area()).contains(x, y) {
            return Some(Part::Administrator);
        }
        let mut buttons = self.buttons(place.area()).into_iter();
        buttons.find(|(part, _, rect)| rect.contains(x, y) && self.can(*part)).map(|(part, ..)| part)
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        self.list.arrange(Self::list_rect(place.area()), self.users.len());
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        match self.marked() {
            None => self.paint_without_accounts(painter, place),
            Some(user) => {
                self.paint_list(painter, place);
                self.paint_details(painter, place, user);
                self.paint_line(painter, area);
            }
        }
        for (part, label, rect) in self.buttons(area) {
            let look = if self.users.is_empty() { Look::Primary } else { Look::Plain };
            widgets::button(painter, rect, label, look, place.touch(part).disabled(!self.can(part)));
        }
        let truth = Self::truth(area);
        let mut y = area.bottom() - truth.len() as i32 * LINE + 2;
        for line in truth {
            painter.text(area.x, y, &line, theme::TEXT_MUTED);
            y += LINE;
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let keyboard = place.keyboard_told();
        let Some(marked) = self.marked() else {
            return format!("Users: no accounts, keyboard on {keyboard}");
        };
        let mut told = String::from("Users: ");
        for user in &self.users {
            let kind = if user.kind == Kind::Administrator { "administrator" } else { "standard" };
            let password = if user.has_password { ", password" } else { "" };
            let signed_in = if user.is_signed_in { ", signed in" } else { "" };
            told.push_str(&format!("{} ({kind}, picture {}{password}{signed_in}); ", user.name, user.picture));
        }
        told.push_str(&format!("marked {}, locks after {}, keyboard on {keyboard}", marked.name, self.lock_after));
        told
    }

    fn is_button(&self, part: Part) -> bool {
        !matches!(part, Part::Users | Part::User(_) | Part::Administrator)
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        if !self.can(part) {
            return;
        }
        match part {
            Part::Create => {
                self.create(place);
                // With the first user the page has other things for the keyboard.
                place.focus_on(if self.users.is_empty() { Part::Create } else { Part::Users });
            }
            Part::LockAfter => self.choose_lock(place),
            Part::LockNow | Part::SignOut => {
                let done = if part == Part::LockNow { users::lock() } else { users::sign_out() };
                self.settle(place, done, tr("Users"), String::new());
            }
            Part::Users | Part::User(_) => {}
            _ => {
                self.act_on_marked(place, part);
                if part == Part::Remove && self.users.is_empty() {
                    place.focus_on(Part::Create);
                }
            }
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match part {
            Part::Users if key.key == Key::Delete => self.act(place, Part::Remove),
            Part::Users => {
                let before = self.list.cursor;
                if self.list.key(&key) {
                    let row = core::mem::replace(&mut self.list.cursor, before);
                    self.go_to(row);
                    place.redraw();
                }
            }
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::User(Spot::Row(row)) => {
                place.focus_on(Part::Users);
                self.go_to(row);
            }
            Part::User(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Administrator => {
                place.focus_on(part);
                self.act(place, part);
            }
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
        if self.list.wheel(x, y, rows) {
            place.redraw();
        }
    }
}
