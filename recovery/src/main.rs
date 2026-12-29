//! Recovery: a program of the system that puts a DuffOS in order that does not start, or
//! does not work as it should.
//!
//! It is one list. A line says what it does in plain words, and one that cannot be used now
//! is grey and says why. Nothing happens before somebody has said yes once more, in a panel
//! that names what will be done and what stays as it is; and nothing here deletes anything
//! but a program that somebody has chosen for that.
//!
//! A start for recovery opens it by itself, alone, in place of the icons of the desktop
//! (`reboot recovery`, the row *Recovery* of the choices, the page *Start* of Settings).
//! That is safe mode as well. When it is closed the icons come, and the system goes on in
//! safe mode. It can be opened in any other start too: it does the same there.
//!
//! # Who may do what
//!
//! That the computer does not start as it should makes nobody an administrator. On a
//! computer with accounts whoever sits there signs in first, as in every start, and
//! everything that is changed here asks for an administrator, in the panel of the system
//! ([`rights`]). There is no way around a password here: this program has none to give out
//! and sets none back, and where the accounts cannot be read the system lets nobody in, so
//! it is never opened.
//!
//! # What is done here and what elsewhere
//!
//! The boot files are `duffos_setup::mend_start` (the module [`start`] finds the partition),
//! going back is `duffos_sdk::update::go_back`, the settings are put back by the system
//! (`duffos_sdk::registry::put_back`), and the check is made by the next start, before
//! anything uses the disk. This is the window for all that.

#![no_std]
#![no_main]

extern crate alloc;

mod lines;
mod start;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::mem;

use duffos_desk::{shortcut, standard};
use duffos_sdk::boot::{self, NextStart};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{CELL_H, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Choice, Chooser, Dialog, Look, Scrollbar, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{Name, Plain, Say, Word, said, shown, t, tf, tr, tr_name};
use duffos_sdk::packages::{self, Installed, Kept};
use duffos_sdk::programs::{self, NOTEPAD, PROMPT};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::{Error, env, println, process, registry, rights, test_line, time, update, users};
use duffos_setup::Mended;
use files::Disk;

use lines::{FAILURE, Known, Line};
use start::Trouble;

duffos_sdk::program! {
    main: main,
    id: "recovery",
    name: "Recovery",
    version: env!("CARGO_PKG_VERSION"),
    window: "638x384",
    window_min: "480x300",
    icon: "#B23A34 block 21 5 22 14 6; #D9534F block 5 12 54 44 8; #FFFFFF block 27 21 10 26 2, block 19 29 26 10 2",
    single: "yes",
}

const TITLE: &str = t!("Recovery");
/// Blank space around what the window shows.
const INSET: i32 = 16;
/// Where the list begins.
const TOP: i32 = 12 + icons::HUGE as i32 + 12;
/// Height of a line of the list, which has two lines of text. All of them fit the smallest
/// screen there is.
const ROW: i32 = 38;
/// Where the text of a line begins.
const TEXT_LEFT: i32 = 12 + icons::LARGE as i32 + 12;
/// Blank space between two buttons.
const BUTTON_GAP: i32 = 8;
/// The buttons at the lower right.
const BUTTONS: [&str; 2] = [t!("Restart"), t!("Shut down")];
/// How often the program looks whether something is different now.
const LOOK_MS: u64 = 1000;
/// Some ten seconds after the desktop was there the system knows whether this start is a
/// good one, and says which version was used before. After as long as this there is none.
const SETTLED_MS: u64 = 15_000;

/// What can be pressed, or has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// A line of the list, by its number.
    Line(usize),
    /// A button at the lower right, by its number from the left.
    Button(usize),
}

struct App {
    window: Rc<Window>,
    /// The picture of this program, as its file has it.
    picture: Icon,
    /// When it was opened.
    opened: u64,
    known: Known,
    /// The version before is the one of the next start.
    has_gone_back: bool,
    /// The version before, as the boot record has it since it was repaired.
    in_record: Option<String>,
    /// The line the keyboard is on, or was on last.
    line: usize,
    /// The button it is on, if it is on one.
    button: Option<usize>,
    hovered: Option<Stop>,
    pressed: Option<Stop>,
    /// The first line that is in view.
    top: usize,
    scrollbar: Scrollbar,
    /// The start is being repaired, on a thread of its own: that reads some megabytes, and
    /// the window answers meanwhile.
    repair: Option<JoinHandle<Result<Mended, Trouble>>>,
    /// What the test scenarios were told last.
    told: String,
}

impl App {
    fn bounds(&self) -> Rect {
        let (width, height) = self.window.size();
        Rect::new(0, 0, width as i32, height as i32)
    }

    /// Looks again. Says whether anything is different now.
    fn look(&mut self) -> bool {
        let is_settled = time::uptime_ms().saturating_sub(self.opened) >= SETTLED_MS;
        let known = Known::look(is_settled, self.has_gone_back, self.in_record.clone());
        mem::replace(&mut self.known, known) != self.known
    }

    // --- Where things are ---------------------------------------------------------

    fn buttons(&self) -> Vec<Rect> {
        let bounds = self.bounds();
        let mut right = bounds.right() - INSET;
        let mut rects: Vec<Rect> = BUTTONS
            .iter()
            .rev()
            .map(|label| {
                let width = widgets::button_width(tr(label));
                right -= width;
                let rect = Rect::new(right, bounds.bottom() - INSET - theme::CONTROL_HEIGHT, width, theme::CONTROL_HEIGHT);
                right -= BUTTON_GAP;
                rect
            })
            .collect();
        rects.reverse();
        rects
    }

    /// The list, with the line around it.
    fn list(&self) -> Rect {
        let bounds = self.bounds();
        let room = bounds.h - TOP - 12 - theme::CONTROL_HEIGHT - INSET;
        let rows = (Line::ALL.len() as i32).min((room - 2) / ROW).max(1);
        Rect::new(INSET, TOP, bounds.w - 2 * INSET, rows * ROW + 2)
    }

    fn rows_in_view(&self) -> usize {
        ((self.list().h - 2) / ROW) as usize
    }

    fn row(&self, line: usize) -> Rect {
        let list = self.list();
        let bar = if self.scrollbar.needed() { theme::SCROLLBAR } else { 0 };
        Rect::new(list.x + 1, list.y + 1 + (line as i32 - self.top as i32) * ROW, list.w - 2 - bar, ROW)
    }

    /// Fits the list into the window, and keeps the line of the keyboard in view.
    fn arrange(&mut self) {
        let (list, rows) = (self.list(), self.rows_in_view());
        self.top = self.top.min(Line::ALL.len() - rows).min(self.line).max((self.line + 1).saturating_sub(rows));
        self.set_scrollbar(list, rows);
    }

    fn set_scrollbar(&mut self, list: Rect, rows: usize) {
        let bar = Rect::new(list.right() - 1 - theme::SCROLLBAR, list.y + 1, theme::SCROLLBAR, list.h - 2);
        self.scrollbar.set(bar, Line::ALL.len(), rows, self.top);
    }

    fn scroll_to(&mut self, top: usize) {
        let (list, rows) = (self.list(), self.rows_in_view());
        self.top = top.min(Line::ALL.len() - rows);
        self.set_scrollbar(list, rows);
    }

    fn at(&self, x: i32, y: i32) -> Option<Stop> {
        if let Some(button) = self.buttons().iter().position(|rect| rect.contains(x, y)) {
            return Some(Stop::Button(button));
        }
        (self.top..self.top + self.rows_in_view()).find(|&line| self.row(line).contains(x, y)).map(Stop::Line)
    }

    // --- Painting -----------------------------------------------------------------

    fn paint(&self, canvas: &mut Canvas<'_>) -> Rect {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        painter.icon(self.picture, icons::HUGE, INSET, 12, theme::TEXT);
        let (x, room) = (INSET + icons::HUGE as i32 + 12, bounds.w - 2 * INSET - icons::HUGE as i32 - 12);
        painter.text_fitted(x, 12, tr("Put DuffOS in order"), room, theme::TEXT, Weight::Bold);
        let about = tf!("This is DuffOS {version}. Nothing happens before you have said yes.", version = system::version());
        painter.text_fitted(x, 12 + CELL_H as i32 + 2, &about, room, theme::TEXT_MUTED, Weight::Regular);

        let focused = self.button.is_none();
        painter.panel(self.list(), theme::RADIUS_CONTROL, theme::SURFACE, if focused { theme::ACCENT_MARK } else { theme::BORDER });
        for index in self.top..self.top + self.rows_in_view() {
            self.paint_line(&mut painter, index, focused && index == self.line);
        }
        if self.scrollbar.needed() {
            self.scrollbar.paint(&mut painter, self.scrollbar.dragging());
        }

        let buttons = self.buttons();
        for (index, (rect, label)) in buttons.iter().zip(BUTTONS).enumerate() {
            let on = Some(Stop::Button(index));
            let touch = Touch::new(self.hovered == on, self.pressed == on)
                .focused(self.button == Some(index))
                .disabled(self.repair.is_some());
            widgets::button(&mut painter, *rect, tr(label), if index == 0 { Look::Primary } else { Look::Plain }, touch);
        }
        let words = if self.repair.is_some() {
            tr("The start is being repaired. Do not turn the computer off.")
        } else if self.known.info.as_ref().is_some_and(|info| info.recovery) {
            tr("Close this window to go on in safe mode.")
        } else {
            ""
        };
        if let Some(first) = buttons.first() {
            let room = Rect::new(INSET, first.y, first.x - INSET - 12, first.h);
            painter.text_fitted(room.x, text_y(room), words, room.w, theme::TEXT_MUTED, Weight::Regular);
        }
        bounds
    }

    fn paint_line(&self, painter: &mut Painter<'_, '_>, index: usize, focused: bool) {
        let (Some(&line), row) = (Line::ALL.get(index), self.row(index)) else {
            return;
        };
        if focused {
            painter.round(row.inset(2), theme::RADIUS_CONTROL, theme::SELECTION);
        } else if self.hovered == Some(Stop::Line(index)) {
            painter.round(row.inset(2), theme::RADIUS_CONTROL, theme::HOVER);
        }
        let can = self.known.refusal(line).is_none() && self.repair.is_none();
        let (x, room) = (row.x + TEXT_LEFT, row.w - TEXT_LEFT - 8);
        let y = row.y + (ROW - icons::LARGE as i32) / 2;
        if can {
            painter.icon(line.icon(), icons::LARGE, row.x + 12, y, theme::TEXT);
        } else {
            painter.icon_faint(line.icon(), icons::LARGE, row.x + 12, y, theme::TEXT_FAINT, 110);
        }
        // The two lines of text stand in the middle of the row.
        let y = row.y + (ROW - 2 * CELL_H as i32 - 1) / 2;
        // On the colour of the marked line the faintest ink cannot be read.
        let ink = match (can, focused) {
            (true, _) => theme::TEXT,
            (false, true) => theme::TEXT_MUTED,
            (false, false) => theme::TEXT_FAINT,
        };
        painter.text_fitted(x, y, &self.known.title(line), room, ink, Weight::Bold);
        // Why it cannot be used has to be read, so it is not as faint as the rest.
        painter.text_fitted(x, y + CELL_H as i32 + 1, self.known.about(line), room, theme::TEXT_MUTED, Weight::Regular);
    }

    fn draw(&mut self) {
        self.arrange();
        self.window.draw(|canvas| self.paint(canvas));
        self.tell();
    }

    /// Says to the test scenarios what the window shows.
    fn tell(&mut self) {
        let lines = Line::ALL.map(|line| match self.known.refusal(line) {
            None => self.known.title(line),
            Some(_) => format!("({}: {})", self.known.title(line), self.known.about(line)),
        });
        let on = match self.button {
            Some(button) => tr(BUTTONS[button]).into(),
            None => self.known.title(Line::ALL[self.line]),
        };
        let told = format!("lines: {}; keyboard on {on}", lines.join(" | "));
        if self.told != told {
            test_line!("recovery", "{told}");
            self.told = told;
        }
    }

    // --- Asking and telling -------------------------------------------------------

    /// Shows a panel over the window, and says which button was pressed.
    fn ask(&self, mut dialog: Dialog) -> usize {
        dialog.run(&self.window, &mut |canvas| {
            self.paint(canvas);
        })
    }

    fn say(&self, line: Line, text: &str) {
        self.ask(Dialog::message(&self.known.title(line), text));
    }

    /// Something was not done, and why.
    fn complain(&self, line: Line, text: &str) {
        self.ask(Dialog::message(&self.known.title(line), text).warning());
    }

    /// The next start does not take a wish, and why.
    fn cannot_be_asked(&self, line: Line, failure: &boot::Failure) {
        let mut text = tf!("The next start cannot be asked for that: {why}.", why = shown(failure));
        // Nobody can choose a line whose wish has nobody who would do it. So it is the boot
        // record that cannot be used, and that can be put in order here.
        if failure.error == Error::NotOffered && self.known.refusal(Line::Start).is_none() {
            text.push(' ');
            text.push_str(tr("Repair the start first."));
        }
        self.complain(line, &text);
    }

    /// Something was done that begins to count with the next start. Only whoever wants that
    /// restarts now: there may be more to put in order.
    fn offer_restart(&self, line: Line, text: &str) {
        let buttons = [tr("Restart now"), tr("Later")];
        if self.ask(Dialog::confirm(&self.known.title(line), text, &buttons)) == 0 {
            self.leave(system::restart());
        }
    }

    fn leave(&self, result: Result<(), Error>) {
        if let Err(error) = result {
            self.ask(Dialog::message(tr(TITLE), &tf!("The system did not do that: {error}.", error = shown(&error))).warning());
        }
    }

    /// Has an administrator allow it, if there are accounts. Whoever has said no knows why
    /// nothing happens.
    fn is_allowed(&self, line: Line, wish: &dyn Say) -> bool {
        // The window as it is without the panel that was just answered.
        self.window.draw(|canvas| self.paint(canvas));
        match rights::as_administrator(wish) {
            Ok(()) => true,
            Err(Error::Cancelled) => {
                test_line!("recovery", "no administrator has allowed it");
                false
            }
            Err(error) => {
                self.complain(line, &tf!("Nobody could be asked for that: {error}.", error = shown(&error)));
                false
            }
        }
    }

    // --- What the lines do ----------------------------------------------------------

    fn use_line(&mut self, index: usize) {
        self.line = index;
        self.button = None;
        self.look();
        self.draw();
        let Some(&line) = Line::ALL.get(index) else {
            return;
        };
        if self.repair.is_some() {
            return;
        }
        if let Some(why) = self.known.refusal(line) {
            self.say(line, tr(why));
            return;
        }
        match line {
            Line::GoBack => self.go_back(),
            Line::Check => self.check(),
            Line::Settings => self.put_settings_back(),
            Line::Programs => self.take_a_program_off(),
            Line::Start => self.repair_the_start(),
            Line::Failure => self.open(line, NOTEPAD, &[FAILURE]),
            Line::Prompt => self.open(line, PROMPT, &[]),
        }
        self.look();
    }

    fn go_back(&mut self) {
        let line = Line::GoBack;
        let Some(before) = self.known.before().map(String::from) else {
            return;
        };
        let done = tf!("The next start is that of DuffOS {version}.", version = before);
        if self.has_gone_back {
            self.offer_restart(line, &done);
            return;
        }
        let text = tf!(
            "DuffOS {before} is used again, from the next start on. The {now} that runs now stays on the disk, and the same way leads back to it. Your files and settings are not touched.",
            before = before,
            now = system::version()
        );
        if self.ask(Dialog::confirm(&self.known.title(line), &text, &[tr("Go back"), tr("Cancel")])) != 0
            || !self.is_allowed(line, &said!("Go back to DuffOS {version}", version = Plain(&before)))
        {
            return;
        }
        // This window may have been opened anew since somebody went back.
        if update::versions().is_ok_and(|versions| versions.next.as_ref() == Some(&before)) {
            self.has_gone_back = true;
            self.look();
            self.offer_restart(line, &done);
            return;
        }
        // What the next start was asked for was meant for this version.
        if let Err(failure) = boot::set_next_start(None) {
            self.cannot_be_asked(line, &failure);
            return;
        }
        match update::go_back(&before) {
            Ok(()) => {
                let _ = system::write_log(LogLevel::Ok, &format!("DuffOS {before} is used again from the next start on"));
                self.has_gone_back = true;
                self.look();
                self.offer_restart(line, &done);
            }
            Err(why) => {
                let _ = system::write_log(LogLevel::Warn, &format!("DuffOS {before} is not used again: {why}"));
                self.complain(line, &tf!("The version stays as it is: {why}.", why = shown(&why)));
            }
        }
    }

    fn check(&mut self) {
        let line = Line::Check;
        if !self.known.is_check_asked() {
            if !self.is_allowed(line, &Word(t!("Have the next start check the disk"))) {
                return;
            }
            if let Err(failure) = boot::set_next_start(Some(NextStart::Check)) {
                self.cannot_be_asked(line, &failure);
                return;
            }
            self.look();
        }
        self.offer_restart(
            line,
            tr("The next start looks through the whole disk before anything uses it, and repairs what it can. If the disk is too full for that, files that are damaged anyway are deleted. A notification says what was found, and names the file with the report."),
        );
    }

    fn put_settings_back(&mut self) {
        let line = Line::Settings;
        let mut text = String::from(tr(
            "How the desktop looks, the screen, the sound, the network, the printers and the programs are set as on a new computer. Your files, the programs, the language, the keyboard and the time zone stay. The old settings are kept in a folder.",
        ));
        if users::has_accounts() {
            text.push(' ');
            text.push_str(tr("The other users keep theirs."));
        }
        if self.ask(Dialog::confirm(&self.known.title(line), &text, &[tr("Put back"), tr("Cancel")]).careful()) != 0
            || !self.is_allowed(line, &Word(t!("Put the settings back")))
        {
            return;
        }
        match registry::put_back() {
            // There were no files that could have been kept.
            Ok(folders) if folders.is_empty() => {
                self.offer_restart(line, tr("The settings are those of a new computer. Some count from the next start on."));
            }
            Ok(folders) => {
                let text = tf!(
                    "The settings are those of a new computer. The old ones are in {folders}. Some count from the next start on.",
                    folders = folders.join(", ")
                );
                self.offer_restart(line, &text);
            }
            // The log says at which file. What is put back is so, and the rest is as it was.
            Err(error) => {
                let why = process::describe(error);
                self.complain(line, &tf!("Not all of the settings could be put back: {why}. Try again.", why = why));
            }
        }
    }

    fn take_a_program_off(&mut self) {
        let line = Line::Programs;
        let programs = packages::installed();
        let choices = programs.iter().map(|program| Choice {
            icon: Icon::Program,
            label: format!("{} {}", tr_name(&program.name), program.version),
        });
        let mut chooser = Chooser::new(
            &self.known.title(line),
            tr("Which one? Its folder is removed with everything in it, and so are its settings."),
            choices.collect(),
        )
        .accept(tr("Take off"));
        let chosen = chooser.run(&self.window, &mut |canvas| {
            self.paint(canvas);
        });
        let Some(Installed { id, name, version, folder, .. }) = chosen.and_then(|(index, _)| programs.get(index)) else {
            return;
        };
        let called = tr_name(name);
        if !self.is_allowed(line, &said!("Uninstall {name} {version}", name = Name(name), version = Plain(version))) {
            return;
        }
        match packages::uninstall(id, Kept::Stay) {
            Ok(removed) => {
                let _ = system::write_log(LogLevel::Ok, &format!("Uninstalled {name} {version} ({folder})"));
                // The shortcuts to it would lead nowhere.
                shortcut::remove_those_to(&mut Disk, standard::FOLDER, id);
                let text = match removed.left {
                    None => tf!("{name} was taken off the system.", name = called),
                    Some(left) => {
                        let _ = system::write_log(
                            LogLevel::Warn,
                            &format!("Recovery — files of {name} could not be removed yet ({left}); the next start removes them"),
                        );
                        tf!(
                            "{name} was taken off the system. Some of its files could not be removed yet ({left}); the system removes them when it starts next.",
                            name = called,
                            left = shown(&left)
                        )
                    }
                };
                self.look();
                self.say(line, &text);
            }
            Err(error) => {
                let _ = system::write_log(LogLevel::Warn, &format!("Recovery — {name} was not uninstalled: {error}"));
                let text = tf!("{name} could not be taken off the system: {error}.", name = called, error = shown(&error));
                self.complain(line, &text);
            }
        }
    }

    fn repair_the_start(&mut self) {
        let line = Line::Start;
        let text = tr(
            "What the computer starts DuffOS with is compared with what the system keeps: the kernels, the boot manager, the boot record, and the entry in the firmware. What is missing or damaged is written again. Nothing else on the disk is changed.",
        );
        if self.ask(Dialog::confirm(&self.known.title(line), text, &[tr("Repair"), tr("Cancel")])) != 0
            || !self.is_allowed(line, &Word(t!("Repair what the computer starts DuffOS with")))
        {
            return;
        }
        let Some(info) = self.known.info.clone() else {
            return;
        };
        if info.firmware_left_alone && !self.has_the_firmware_tried_again() {
            return;
        }
        let poster = self.window.poster();
        let thread = thread::spawn("repairing the start", move || {
            let result = start::repair(&info);
            // The window looks by itself now and then as well.
            let _ = poster.post(0);
            result
        });
        match thread {
            Ok(thread) => self.repair = Some(thread),
            Err(error) => self.complain(line, &tf!("The system did not do that: {error}.", error = shown(&error))),
        }
    }

    /// The system leaves the firmware alone, because two starts ended with it. Without it the
    /// entry of DuffOS cannot be looked at, so whoever repairs the start is asked whether it is to
    /// be tried again. Says whether the repair goes on, with the firmware or without it.
    fn has_the_firmware_tried_again(&self) -> bool {
        let line = Line::Start;
        let text = tr(
            "Two starts ended while the firmware of this computer was at work, so DuffOS leaves it alone. Is it to be tried again? Then the entry of DuffOS in the firmware is repaired as well. If the computer stands still, switch it off and on.",
        );
        let buttons = [tr("Leave it alone"), tr("Try again"), tr("Cancel")];
        match self.ask(Dialog::confirm(&self.known.title(line), text, &buttons)) {
            0 => true,
            1 => match boot::try_the_firmware_again() {
                Ok(()) => true,
                Err(error) => {
                    self.complain(line, &tf!("The system did not do that: {error}.", error = shown(&error)));
                    false
                }
            },
            _ => false,
        }
    }

    /// Says what came of the repair, once it is over.
    fn follow(&mut self) {
        let Some(repair) = self.repair.take_if(|repair| repair.is_finished()) else {
            return;
        };
        let result = repair.join();
        if result.is_ok() {
            // The system could not read the record while the partition was in use, and does
            // not read one again that was damaged.
            let before = update::versions().ok().and_then(|versions| versions.before);
            self.in_record = before.filter(|before| !before.eq_ignore_ascii_case(&system::version()));
        }
        self.look();
        self.draw();
        match result {
            Ok(mended) => {
                let sentences: Vec<String> = mended.in_words().iter().map(|words| shown(words).to_string()).collect();
                self.say(Line::Start, &sentences.join(" "));
            }
            Err(why) => self.complain(Line::Start, &shown(&why).to_string()),
        }
    }

    /// Opens another program of the system.
    fn open(&self, line: Line, program: &str, arguments: &[&str]) {
        let file = programs::file_of(program).unwrap_or_default();
        if let Err(error) = process::spawn_detached(&file, arguments) {
            let why = process::describe(error);
            self.complain(line, &tf!("It could not be opened: {why}.", why = why));
        }
    }

    // --- What happens -------------------------------------------------------------

    fn press(&mut self, stop: Stop) {
        match stop {
            Stop::Line(line) => self.use_line(line),
            Stop::Button(_) if self.repair.is_some() => {}
            Stop::Button(0) => self.leave(system::restart()),
            Stop::Button(_) => self.leave(system::power_off()),
        }
    }

    fn key(&mut self, key: KeyEvent) {
        let last = Line::ALL.len() - 1;
        match (key.key, self.button) {
            // The list is one stop, and so is each button.
            (Key::Tab, on) => {
                let stops = BUTTONS.len() + 1;
                let at = on.map_or(0, |button| button + 1);
                let next = if key.modifiers.shift { at + stops - 1 } else { at + 1 } % stops;
                self.button = next.checked_sub(1);
            }
            (Key::Left | Key::Right, Some(button)) => {
                self.button = Some(if key.key == Key::Left { button.saturating_sub(1) } else { (button + 1).min(BUTTONS.len() - 1) });
            }
            (Key::Enter | Key::Character(' '), on) => self.press(on.map_or(Stop::Line(self.line), Stop::Button)),
            (moves, None) => {
                self.line = match moves {
                    Key::Up => self.line.saturating_sub(1),
                    Key::Down => (self.line + 1).min(last),
                    Key::Home | Key::PageUp => 0,
                    Key::End | Key::PageDown => last,
                    _ => return,
                };
            }
            _ => {}
        }
    }

    /// Something happened. Returns whether the program is over.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close => {
                // The system ends the program. What is half written gets its end first.
                if let Some(repair) = self.repair.take() {
                    let _ = repair.join();
                }
                return true;
            }
            WindowEvent::CloseRequest if self.repair.is_some() => self.window.close_declined(),
            WindowEvent::CloseRequest => return true,
            WindowEvent::Posted(_) => self.follow(),
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseMove { x, y } => {
                if self.scrollbar.dragging() {
                    if let Some(top) = self.scrollbar.drag(x, y) {
                        self.scroll_to(top);
                    }
                    self.show();
                    return false;
                }
                let over = self.at(x, y);
                if mem::replace(&mut self.hovered, over) == over {
                    return false;
                }
                self.show();
                return false;
            }
            WindowEvent::MouseLeave => self.hovered = None,
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, .. } => {
                if self.scrollbar.needed() && self.scrollbar.contains(x, y) {
                    if let Some(top) = self.scrollbar.press(x, y) {
                        self.scroll_to(top);
                    }
                    self.show();
                    return false;
                }
                self.pressed = self.at(x, y);
                match self.pressed {
                    Some(Stop::Line(line)) => (self.line, self.button) = (line, None),
                    Some(Stop::Button(button)) => self.button = Some(button),
                    None => {}
                }
            }
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => {
                self.scrollbar.release();
                if let Some(pressed) = self.pressed.take()
                    && self.at(x, y) == Some(pressed)
                {
                    self.press(pressed);
                }
            }
            WindowEvent::Wheel { delta, .. } => {
                self.scroll_to(self.top.saturating_add_signed(delta as isize));
                self.show();
                return false;
            }
            WindowEvent::Resized => {}
            _ => return false,
        }
        self.draw();
        false
    }

    /// Paints the window with the list where the mouse has put it: what is in view then need
    /// not be the line of the keyboard.
    fn show(&mut self) {
        self.window.draw(|canvas| self.paint(canvas));
    }

    fn run(&mut self) {
        self.draw();
        loop {
            match self.window.next_event_timeout(LOOK_MS) {
                Some(event) => {
                    if self.handle(event) {
                        return;
                    }
                }
                None => {
                    self.follow();
                    if self.look() {
                        self.draw();
                    }
                }
            }
        }
    }
}

fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("This program shows itself in a window, and the system has given it none."));
        return 1;
    };
    let picture = programs::about(env::path()).ok().and_then(|about| Icon::from_description(&about.icon).ok());
    let mut app = App {
        window,
        picture: picture.unwrap_or(Icon::Warning),
        opened: time::uptime_ms(),
        known: Known::look(false, false, None),
        has_gone_back: false,
        in_record: None,
        line: 0,
        button: None,
        hovered: None,
        pressed: None,
        top: 0,
        scrollbar: Scrollbar::new(true),
        repair: None,
        told: String::new(),
    };
    app.run();
    test_line!("recovery", "closed");
    0
}
