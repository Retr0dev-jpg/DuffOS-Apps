//! The page about the user: an account with a password, or none.
//!
//! *Next* has the system make the account. It asks for the password itself, in its own
//! panel, and this program never learns it. When that is done the account is there,
//! whatever happens to the guide afterwards, and the page says so.

use alloc::format;
use alloc::string::String;

use duffos_sdk::Error;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{CELL_H, Weight};
use duffos_sdk::gui::icons::{self, PEOPLE};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, TICK_LINE, TextField, Touch};
use duffos_sdk::lang::{tf, tr};
use duffos_sdk::users::{self, Kind};

use crate::guide::Guide;
use crate::page::{Page, Press, Way};
use crate::view::{self, LINE};

/// What the keyboard can go to. Without an account there is no name to type and no
/// picture to choose.
const ACCOUNT: usize = 0;
const NAME: usize = 1;
const PICTURE: usize = 2;

/// Where what belongs to an answer begins, below its words.
const INDENT: i32 = widgets::TICK_BOX + 8;
/// Width of the field for the name.
const WIDTH: i32 = 320;
/// Room between the rows, and between two pictures.
const GAP: i32 = 8;
const PICTURE_GAP: i32 = 12;
/// How much there is to see of the pictures while nobody needs one.
const FAINT: u8 = 90;
/// Side of a picture.
const SIDE: i32 = icons::HUGE as i32;

pub struct User {
    area: Rect,
    /// The user wants an account.
    has_account: bool,
    name: TextField,
    /// Which of [`PEOPLE`] stands for the user.
    picture: usize,
    /// The account was made: there is nothing to choose any more.
    is_made: bool,
}

impl User {
    pub fn new() -> Self {
        Self { area: Rect::new(0, 0, 0, 0), has_account: true, name: TextField::new(""), picture: 0, is_made: false }
    }

    // --- Layout ---------------------------------------------------------------

    /// The line of an answer: an account, or none.
    fn answer(&self, with_account: bool) -> Rect {
        let below = TICK_LINE + 4 + theme::CONTROL_HEIGHT + GAP + SIDE + GAP + 2 * LINE + GAP;
        Rect::new(self.area.x, self.area.y + if with_account { 0 } else { below }, self.area.w, TICK_LINE)
    }

    fn name_rect(&self) -> Rect {
        let y = self.answer(true).bottom() + 4;
        Rect::new(self.area.x + INDENT, y, (self.area.w - INDENT).min(WIDTH), theme::CONTROL_HEIGHT)
    }

    fn picture_rect(&self, picture: usize) -> Rect {
        let x = self.area.x + INDENT + picture as i32 * (SIDE + PICTURE_GAP);
        Rect::new(x, self.name_rect().bottom() + GAP, SIDE, SIDE)
    }

    fn picture_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..PEOPLE.len()).find(|&picture| self.picture_rect(picture).contains(x, y))
    }

    fn answer_at(&self, x: i32, y: i32) -> Option<bool> {
        [true, false].into_iter().find(|&answer| self.answer(answer).contains(x, y))
    }

    // --- What can be done -------------------------------------------------------

    /// Has the system make the account, and ask for the password.
    fn create(&mut self, guide: &mut Guide) -> bool {
        let name = self.name.text();
        if name.trim().is_empty() {
            guide.say(tr("What is your name? You can also go on without an account.").into());
            return false;
        }
        match users::create(&name, Kind::Administrator, self.picture as u32) {
            Ok(_) => {
                guide.made = Some(name.trim().into());
                self.is_made = true;
                return true;
            }
            // The user has left the question, and knows it.
            Err(Error::Cancelled | Error::Interrupted) => {}
            Err(error) => guide.say(tf!("The account was not made: {error}.", error = users::describe(error))),
        }
        false
    }

    /// The page after the account was made.
    fn paint_made(&self, painter: &mut Painter<'_, '_>, name: &str) {
        let picture = Rect::new(self.area.x, self.area.y, SIDE, SIDE);
        painter.icon(PEOPLE[self.picture], icons::HUGE, picture.x, picture.y, theme::TEXT);
        let x = picture.right() + 12;
        painter.text_fitted(x, picture.y + (SIDE - CELL_H as i32) / 2, name, self.area.right() - x, theme::TEXT, Weight::Bold);
        let area = Rect::new(self.area.x, picture.bottom() + 14, self.area.w, self.area.h);
        view::paragraph(painter, area, tr("The account is made. More users are made in Settings, on the page Users."), theme::TEXT_MUTED);
    }
}

impl Page for User {
    fn name(&self) -> &'static str {
        "user"
    }

    fn heading(&self) -> &'static str {
        tr("Who uses this computer?")
    }

    fn about(&self) -> &'static str {
        tr("With an account your files and settings are behind a password.")
    }

    fn stops(&self) -> usize {
        match (self.is_made, self.has_account) {
            (true, _) => 0,
            (_, true) => 3,
            (_, false) => 1,
        }
    }

    fn first_stop(&self) -> usize {
        if self.has_account { NAME } else { ACCOUNT }
    }

    fn stop_told(&self, stop: usize) -> &'static str {
        match stop {
            NAME => "the name",
            PICTURE => "the pictures",
            _ => "the account",
        }
    }

    fn arrange(&mut self, area: Rect, focus: Option<usize>) {
        self.area = area;
        self.name.place(self.name_rect());
        self.name.set_hint(tr("Your name"));
        self.name.set_focused(focus == Some(NAME));
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, guide: &Guide, pointer: Option<(i32, i32)>, focus: Option<usize>) {
        if let Some(name) = &guide.made {
            self.paint_made(painter, name);
            return;
        }
        let area = self.area;
        let over = pointer.and_then(|(x, y)| self.answer_at(x, y));
        for (answer, words) in [(true, tr("I want an account")), (false, tr("Go on without an account"))] {
            let is_chosen = answer == self.has_account;
            let touch = Touch::new(over == Some(answer), false).focused(is_chosen && focus == Some(ACCOUNT));
            widgets::option_ring(painter, self.answer(answer), area.right(), words, is_chosen, touch);
        }
        let below = |y: i32| Rect::new(area.x + INDENT, y, area.w - INDENT, 2 * LINE);
        view::paragraph(
            painter,
            below(self.answer(false).bottom() + 2),
            tr("Everyone who switches it on can use everything on it. Users can be made in Settings at any time."),
            theme::TEXT_MUTED,
        );
        self.name.paint(painter);
        let over = pointer.and_then(|(x, y)| self.picture_at(x, y));
        for (picture, icon) in PEOPLE.into_iter().enumerate() {
            let rect = self.picture_rect(picture);
            if self.has_account {
                painter.icon(icon, icons::HUGE, rect.x, rect.y, theme::TEXT);
                choices::looks::paint_ring(painter, rect, SIDE / 2, picture == self.picture, over == Some(picture));
            } else {
                painter.icon_faint(icon, icons::HUGE, rect.x, rect.y, theme::TEXT, FAINT);
            }
        }
        if focus == Some(PICTURE) {
            let (first, last) = (self.picture_rect(0), self.picture_rect(PEOPLE.len() - 1));
            let row = Rect::new(first.x, first.y, last.right() - first.x, SIDE);
            painter.stroke(row.inset(-6), theme::RADIUS_CONTROL + 2, theme::ACCENT_MARK);
        }
        view::paragraph(
            painter,
            below(self.picture_rect(0).bottom() + GAP),
            tr("A password is asked for next. The first user is an administrator, who may change the computer."),
            theme::TEXT_MUTED,
        );
    }

    fn over(&self, x: i32, y: i32) -> Option<usize> {
        let answer = self.answer_at(x, y).map(usize::from);
        answer.or_else(|| self.picture_at(x, y).map(|picture| picture + 2))
    }

    fn field(&mut self) -> Option<&mut TextField> {
        Some(&mut self.name)
    }

    fn key(&mut self, guide: &mut Guide, stop: usize, key: &KeyEvent) -> bool {
        let forward = matches!(key.key, Key::Right | Key::Down);
        let moves = forward || matches!(key.key, Key::Left | Key::Up);
        match stop {
            ACCOUNT if moves => {
                self.has_account = !forward;
                guide.trouble = None;
            }
            PICTURE if moves => {
                let last = PEOPLE.len() - 1;
                self.picture = if forward { (self.picture + 1).min(last) } else { self.picture.saturating_sub(1) };
            }
            NAME if !matches!(key.key, Key::Enter | Key::Up | Key::Down) => {
                let _ = self.name.key(key);
                guide.trouble = None;
            }
            _ => return false,
        }
        true
    }

    fn press(&mut self, guide: &mut Guide, press: Press) -> Option<usize> {
        if self.is_made {
            return None;
        }
        guide.trouble = None;
        if let Some(answer) = self.answer_at(press.x, press.y) {
            self.has_account = answer;
            return Some(if answer { NAME } else { ACCOUNT });
        }
        // Whoever clicks on what belongs to an account wants one.
        if self.name.contains(press.x, press.y) {
            self.has_account = true;
            self.name.press(press.x, press.clicks, press.shift);
            return Some(NAME);
        }
        self.picture = self.picture_at(press.x, press.y)?;
        self.has_account = true;
        Some(PICTURE)
    }

    fn keep(&mut self, guide: &mut Guide, way: Way) -> bool {
        way != Way::Next || !self.has_account || self.is_made || self.create(guide)
    }

    fn told(&self, guide: &Guide) -> String {
        match &guide.made {
            Some(name) => format!("{name} was made"),
            None if self.has_account => format!("an account for \"{}\", picture {}", self.name.text(), self.picture),
            None => String::from("no account"),
        }
    }
}
