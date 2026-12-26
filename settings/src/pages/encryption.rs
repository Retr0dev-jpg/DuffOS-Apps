//! The page "Encryption" of Settings: whether the disk of the system is encrypted, what that
//! means, and what opens it.
//!
//! It is a page of its own and no part of "System" or "Users": whoever asks himself whether
//! somebody who takes the computer can read his files looks for this by its name, and the answer
//! takes a few sentences.
//!
//! No password comes by here: the system asks for it itself, and for an administrator where the
//! one who is signed in is none (`duffos_sdk::disklock`). A new recovery key shows on the page, in
//! large letters, and is asked back before the system hears of it: from then on the key there was
//! before opens the disk no more, and a new one that nobody has written down correctly would
//! be worse than that.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::disklock::{self, Lock, Zeroizing};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look};
use duffos_sdk::lang::{t, tf, tr};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::{Error, test_line, users};

use crate::page::{self, Press};

/// Height of a line of text, and the room between two paragraphs and two buttons.
const LINE: i32 = 18;
const GAP: i32 = 12;
const BUTTON_GAP: i32 = 8;
/// The height of the letters of a recovery key: the larger one where there is room for it.
const KEY_HEIGHTS: [usize; 2] = [24, font::CELL_H];

/// What the keyboard can be on, and the pointer over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Password,
    RecoveryKey,
    /// The new key is written down.
    Written,
    Cancel,
}

type Place<'a> = page::Place<'a, Part>;

pub struct Encryption {
    /// `None` if the disk is not encrypted.
    lock: Option<Lock>,
    /// The new recovery key that is to be written down.
    new_key: Option<Zeroizing<String>>,
    /// What was last done, in a sentence.
    said: String,
}

fn look() -> Option<Lock> {
    disklock::of_this_system().ok().flatten()
}

/// Whether the disk has failed. What opens it is written to two places, one after the other, so
/// nobody knows then whether it is what it was.
fn is_of_the_disk(error: Error) -> bool {
    matches!(error, Error::DiskOutOfRange | Error::DiskDeviceError | Error::DiskTimeout | Error::DiskRemoved)
}

impl Encryption {
    /// What the page says, a paragraph each.
    fn words(&self) -> Vec<(&'static str, Color)> {
        let quiet = theme::TEXT_MUTED;
        if self.new_key.is_some() {
            return Vec::from([
                (tr("Write this key down, and keep it away from the computer. It opens the disk if the password is forgotten."), theme::TEXT),
                (tr("The key there was until now opens the disk no more as soon as this one does."), quiet),
            ]);
        }
        let Some(lock) = self.lock else {
            return Vec::from([
                (tr("The disk of this system is not encrypted. Whoever has the computer or its disk in his hands can read the files on it, whatever passwords the users have."), theme::TEXT),
                (tr("A disk can be encrypted when DuffOS is installed on it, and not later."), quiet),
            ]);
        };
        let opens = if lock.has_recovery_key {
            tr("The disk of this system is encrypted. Without its password or the recovery key nobody can read the files on it.")
        } else {
            tr("The disk of this system is encrypted, and there is no recovery key: if the password is forgotten, all files on it are lost.")
        };
        Vec::from([
            (opens, theme::TEXT),
            (tr("While the computer runs, the disk is open, also while the screen is locked. What starts DuffOS is not encrypted: the kernel, the language and the keyboard layout."), quiet),
        ])
    }

    /// The paragraphs in lines that fit, with where each line is, and where the next thing goes.
    fn lines(&self, area: Rect) -> (Vec<(i32, String, Color)>, i32) {
        let columns = (area.w.max(0) as usize / font::CELL_W).max(1);
        let (mut lines, mut y) = (Vec::new(), area.y);
        for (words, colour) in self.words() {
            for line in widgets::wrap(words, columns) {
                lines.push((y, line, colour));
                y += LINE;
            }
            y += GAP;
        }
        (lines, y)
    }

    /// How high the letters of the new key are, and its two halves.
    fn key_in_halves(&self, area: Rect) -> Option<(usize, [&str; 2])> {
        let key = self.new_key.as_ref()?;
        let (first, second) = key.split_at_checked(key.len().div_ceil(2))?;
        let fits = |height: &usize| (first.len() * height / 2) as i32 <= area.w;
        let height = KEY_HEIGHTS.into_iter().find(fits).unwrap_or(font::CELL_H);
        Some((height, [first, second]))
    }

    /// The buttons there are now, side by side below the text.
    fn buttons(&self, area: Rect) -> Vec<(Part, &'static str, Rect)> {
        let (_, mut y) = self.lines(area);
        if let Some((height, halves)) = self.key_in_halves(area) {
            y += halves.len() as i32 * (height as i32 + 6) + GAP;
        }
        let buttons: &[(Part, &'static str)] = match (&self.new_key, self.lock) {
            (Some(_), _) => &[(Part::Written, t!("I have written it down")), (Part::Cancel, t!("Cancel"))],
            (None, Some(_)) => {
                &[(Part::Password, t!("Change the password...")), (Part::RecoveryKey, t!("New recovery key..."))]
            }
            (None, None) => &[],
        };
        let mut x = area.x;
        let mut place = |&(part, label): &(Part, &'static str)| {
            let label = tr(label);
            let width = widgets::button_width(label);
            if x > area.x && x + width > area.right() {
                (x, y) = (area.x, y + theme::CONTROL_HEIGHT + BUTTON_GAP);
            }
            let rect = Rect::new(x, y, width, theme::CONTROL_HEIGHT);
            x += width + BUTTON_GAP;
            (part, label, rect)
        };
        buttons.iter().map(&mut place).collect()
    }

    /// Says what has come of something the system was asked for.
    fn settle(&mut self, place: &mut Place<'_>, result: Result<(), Error>, title: &str, done: &str) {
        // What the words of the error are is known until the next call fails.
        let why = result.err().map(|error| (error, users::describe(error)));
        self.lock = look();
        place.redraw();
        match why {
            None => self.said = done.into(),
            Some((Error::Cancelled | Error::Interrupted, _)) => {}
            Some((error, why)) => {
                let text = if is_of_the_disk(error) {
                    tf!("The change is not complete: {error}. It may be the old one or the new one that opens the disk now. Keep both, and try again.", error = why)
                } else {
                    tf!("Nothing was changed: {error}.", error = why)
                };
                place.tell(self, Dialog::message(title, &text).warning());
            }
        }
    }

    /// Draws the page as it is before the system asks something over it.
    fn show_page(&mut self, place: &mut Place<'_>) {
        self.said.clear();
        place.redraw();
        place.draw(self);
    }

    fn change_password(&mut self, place: &mut Place<'_>) {
        self.show_page(place);
        let changed = disklock::change_password();
        self.settle(place, changed, tr("Password of the disk"), tr("The disk has a new password."));
    }

    /// Makes a new recovery key and shows it. The disk knows nothing of it yet.
    fn show_new_key(&mut self, place: &mut Place<'_>) {
        match disklock::new_recovery_key() {
            Ok(key) => {
                test_line!("settings", "recovery key: {}", *key);
                self.new_key = Some(key);
                self.said.clear();
                place.focus_on(Part::Written);
            }
            Err(error) => self.settle(place, Err(error), tr("New recovery key"), ""),
        }
    }

    /// Asks the key back that was shown. If it is that one, it opens the disk from now on.
    fn take_new_key(&mut self, place: &mut Place<'_>) {
        let title = tr("New recovery key");
        let mut text = String::from(tr("Type the key as you have written it down."));
        loop {
            let mut dialog = Dialog::prompt(title, &text, "", tr("Continue")).masked().readable();
            if place.run(self, &mut dialog) != 0 {
                return;
            }
            let Some(key) = &self.new_key else {
                return;
            };
            match disklock::compare(key, dialog.secret().unwrap_or_default()) {
                Ok(()) => break,
                Err(why) => text = why,
            }
        }
        let Some(key) = self.new_key.take() else {
            return;
        };
        place.focus_on(Part::RecoveryKey);
        self.show_page(place);
        let changed = disklock::set_recovery_key(&key);
        if changed.is_err() {
            // Whoever leaves the question about the password may still want this key, and if the
            // disk has failed it may be the one that opens it.
            self.new_key = Some(key);
            place.focus_on(Part::Written);
        }
        self.settle(place, changed, title, tr("The disk has a new recovery key."));
    }
}

impl page::Page for Encryption {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Self { lock: look(), new_key: None, said: String::new() }
    }

    fn title(&self) -> &'static str {
        t!("Encryption")
    }

    fn icon(&self) -> Icon {
        Icon::Key
    }

    fn about(&self) -> &'static str {
        t!("Who can read the disk of this computer.")
    }

    fn enter(&mut self, _: &mut Place<'_>) {
        self.lock = look();
        self.new_key = None;
        self.said.clear();
    }

    fn stops(&self, place: &Place<'_>) -> Vec<Part> {
        self.buttons(place.area()).into_iter().map(|(part, ..)| part).collect()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        self.buttons(place.area()).into_iter().find(|(.., rect)| rect.contains(x, y)).map(|(part, ..)| part)
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let (lines, mut y) = self.lines(area);
        for (y, line, colour) in lines {
            painter.text(area.x, y, &line, colour);
        }
        if let Some((height, halves)) = self.key_in_halves(area) {
            for half in halves {
                painter.tall_text(area.x, y, half, height, theme::TEXT);
                y += height as i32 + 6;
            }
        }
        let buttons = self.buttons(area);
        for (part, label, rect) in &buttons {
            let look = if *part == Part::Written { Look::Primary } else { Look::Plain };
            widgets::button(painter, *rect, label, look, place.touch(*part));
        }
        if let Some((.., last)) = buttons.last().filter(|_| !self.said.is_empty()) {
            let y = last.bottom() + GAP;
            painter.icon(Icon::Info, icons::SMALL, area.x, y, theme::ACCENT);
            let x = area.x + icons::SMALL as i32 + 8;
            painter.text_fitted(x, y, &self.said, area.right() - x, theme::TEXT, font::Weight::Regular);
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let keyboard = place.keyboard_told();
        match self.lock {
            None => format!("Encryption: none, keyboard on {keyboard}"),
            Some(Lock { passwords, has_recovery_key }) => format!(
                "Encryption: on, passwords {passwords}, recovery key {}{}, keyboard on {keyboard}",
                if has_recovery_key { "yes" } else { "no" },
                if self.new_key.is_some() { ", a new one shows" } else { "" },
            ),
        }
    }

    fn is_button(&self, _: Part) -> bool {
        true
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Password => self.change_password(place),
            Part::RecoveryKey => self.show_new_key(place),
            Part::Written => self.take_new_key(place),
            Part::Cancel => {
                self.new_key = None;
                place.focus_on(Part::RecoveryKey);
            }
        }
        place.redraw();
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        place.focus_on(part);
    }
}
