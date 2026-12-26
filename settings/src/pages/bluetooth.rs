//! The page "Bluetooth" of Settings: keyboards and mice without a cable.
//!
//! At the top is the switch. Below it one list has the devices that are paired and, behind them,
//! those that are near; what stands at the right end of a row says which of the two a device is.
//! Below the list are what there is to say about the marked device, and the buttons for it.
//!
//! Devices are looked for by themselves for a minute after the user has come to the page, and
//! then only when he wants it: a search takes from the devices that are connected some of the
//! time in which they are heard.
//!
//! A pairing goes on in the kernel. This page shows how far it is, asks the user whether two
//! numbers are the same, or tells him which one to type on the device, and it takes back what
//! he does not want any more. It never sees a key: the kernel keeps them, and there is no call
//! for them.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::bluetooth::{self, Adapter, Device, Kind, Pairing, State, Status, Step, Why};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look};
use duffos_sdk::lang::{Plain, said, shown, t, tf, tr};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::{Error, rights, test_line, time};

use crate::list::{List, Marks, ROW, Spot};
use crate::page::{self, Press, activates};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

/// The picture of the page: a mouse that sends.
const ICON: &str = "tint outline 6 18 28 40 14 5, line 20 26 20 34 5, line 40 20 44 26 5, line 44 26 44 34 5, \
                    line 49 11 55 21 5, line 55 21 55 35 5";
/// The pictures of the kinds of devices.
const KEYBOARD: &str = "tint outline 4 14 56 36 6 5, block 13 23 7 6 2, block 24 23 7 6 2, block 34 23 7 6 2, \
                        block 45 23 7 6 2, line 21 39 43 39 5";
const MOUSE: &str = "tint outline 16 6 32 52 16 5, line 32 16 32 26 5";
const BOTH: &str = "tint outline 3 20 40 28 5 5, line 12 30 14 30 5, line 22 30 24 30 5, line 32 30 34 30 5, \
                    line 15 40 31 40 5, outline 49 20 13 28 6 4";
const OTHER_INPUT: &str = "tint outline 4 18 56 30 15 5, line 20 27 20 39 5, line 14 33 26 33 5, disc 42 33 4";
const OTHER: &str = "tint ring 32 32 25 5, disc 21 32 4, disc 32 32 4, disc 43 32 4";

const SWITCHES: [Switch; 1] = [Switch {
    name: "Bluetooth",
    label: t!("Bluetooth"),
    hint: t!("Keyboards and mice without a cable"),
    is_on: |settings| settings.bluetooth,
    set: |settings, on| settings.bluetooth = on,
}];

/// How often the page looks how things stand.
const REFRESH_MS: u64 = 500;
/// How long devices are looked for by themselves.
const LOOK_FOR_MS: u64 = 60_000;
/// How often that is asked for again: before the kernel ends it, since a search that begins
/// anew has an empty list.
const LOOK_AGAIN_MS: u64 = 10_000;
/// How long somebody may take to compare two numbers, or to type one. The kernel or the device
/// ends it at about this time; here it is what the bar in the panel goes up to.
const STEP_MS: u64 = 60_000;
/// Room between the list, the lines below it and the buttons.
const GAP: i32 = 8;
const BUTTON_GAP: i32 = 8;
/// Height of a line of text, and how many there are below the list.
const LINE: i32 = 18;
const LINES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch,
    /// The list of the devices.
    Devices,
    /// A row of it, under the pointer, or its scroll bar.
    Row(Spot),
    /// Pairs, connects or disconnects the marked device.
    Main,
    Remove,
    /// Looks for devices again.
    Look,
}

type Place<'a> = page::Place<'a, Part>;

const BUTTONS: [Part; 3] = [Part::Main, Part::Remove, Part::Look];

/// What the first button says about the marked device.
const PAIR: &str = t!("Pair");
const CONNECT: &str = t!("Connect");
const DISCONNECT: &str = t!("Disconnect");

pub struct BluetoothPage {
    status: Status,
    devices: Vec<Device>,
    list: List,
    /// Until when devices are looked for, and when that is asked for the next time.
    look_until: u64,
    look_next: u64,
    /// What was done last, in a sentence. It stands below the list until another device is
    /// marked.
    said: String,
    icon: Icon,
    /// The pictures of the kinds, in the order of [`Self::picture`].
    pictures: [Icon; 5],
}

/// A device as the user knows it.
fn name(device: &Device) -> &str {
    if device.name.is_empty() { tr("a device without a name") } else { &device.name }
}

/// A number as it is easy to compare: "482 913".
fn number(number: u32) -> String {
    format!("{:03} {:03}", number / 1000, number % 1000)
}

/// Why something with a device has come to nothing, to stand behind a colon.
fn because(why: Why) -> &'static str {
    match why {
        Why::NoAnswer => tr("it does not answer. See that it is switched on and near"),
        Why::Lost => tr("the connection was lost"),
        Why::Ended => tr("it has ended the connection"),
        Why::Declined => tr("it does not want to be paired. Most devices have a button that is to be held down first"),
        Why::WrongCode => tr("the number was not the right one, or it does not want to be paired"),
        Why::ForgotUs => tr("it does not know this computer any more. Remove it here and pair it again"),
        Why::Impostor => tr("something that is not this device uses its address"),
        Why::NotEncrypted => tr("others could read what it sends"),
        Why::NoInputDevice => tr("it is neither a keyboard nor a mouse, and DuffOS can use nothing else by Bluetooth"),
        Why::NotUsable => tr("DuffOS does not understand what it sends"),
        Why::ByUser => tr("it was not wanted any more"),
        Why::AdapterOff => tr("the Bluetooth adapter is gone or switched off"),
        Why::Busy => tr("another device is being paired"),
        Why::PairedAlready => tr("it is paired already"),
        Why::TooMany => tr("too many devices are paired. Remove one that is not used any more"),
        Why::LowEnergy => tr("it only speaks Bluetooth Low Energy, which DuffOS does not know yet"),
        Why::Other => tr("it did not say why"),
    }
}

/// Which picture stands for a kind of device.
fn picture_of(kind: Kind) -> usize {
    match kind {
        Kind::Keyboard => 0,
        Kind::Mouse => 1,
        Kind::KeyboardAndMouse => 2,
        Kind::OtherInput => 3,
        Kind::Other => 4,
    }
}

/// What stands at the right end of the row of a device.
fn state_of(device: &Device) -> &'static str {
    match device.state {
        State::Nearby => tr("Nearby"),
        State::LowEnergy => tr("Low Energy"),
        State::Away(_) => tr("Not connected"),
        State::Connecting => tr("Connecting..."),
        State::Connected => tr("Connected"),
    }
}

impl BluetoothPage {
    /// Reads how things stand. The mark stays with its device. Whether something is new.
    fn read_all(&mut self) -> bool {
        let Ok(status) = bluetooth::status() else {
            return false;
        };
        let mut devices = bluetooth::devices().unwrap_or_default();
        // How strongly a device is heard changes all the time, and nobody is told.
        devices.iter_mut().for_each(|device| device.strength = None);
        if status == self.status && devices == self.devices {
            return false;
        }
        let marked = self.marked().map(|device| (device.address, device.state));
        (self.status, self.devices) = (status, devices);
        let is_there = marked.is_some_and(|(address, _)| self.mark(address));
        if !is_there {
            self.list.cursor = self.list.cursor.min(self.devices.len().saturating_sub(1));
        }
        // What was said about a device holds no longer once its connection is gone, or something is
        // wrong with it.
        let was_connected = marked.is_some_and(|(_, state)| state == State::Connected);
        let is_trouble = |state| matches!(state, State::Away(why) if was_connected || why.is_some());
        if is_there && self.marked().is_some_and(|device| is_trouble(device.state)) {
            self.said.clear();
        }
        true
    }

    fn marked(&self) -> Option<&Device> {
        self.devices.get(self.list.cursor)
    }

    /// Marks the device with this address, if it is there.
    fn mark(&mut self, address: u64) -> bool {
        let row = self.devices.iter().position(|device| device.address == address);
        if let Some(row) = row {
            self.list.cursor = row;
        }
        row.is_some()
    }

    fn is_on(&self) -> bool {
        self.status.adapter == Adapter::On
    }

    /// Looks for devices from now on, for a while.
    fn look(&mut self) {
        let now = time::uptime_ms();
        (self.look_until, self.look_next) = (now + LOOK_FOR_MS, now);
        self.keep_looking();
    }

    fn keep_looking(&mut self) {
        let now = time::uptime_ms();
        if self.is_on() && now >= self.look_next && now < self.look_until {
            // If it cannot be done now, it can in a moment.
            let is_begun = bluetooth::scan().is_ok();
            self.look_next = now + if is_begun { LOOK_AGAIN_MS } else { REFRESH_MS };
        }
    }

    fn is_looking(&self) -> bool {
        self.status.is_scanning || time::uptime_ms() < self.look_until
    }

    /// The search is over, for something else is to be heard now.
    fn stop_looking(&mut self) {
        self.look_until = 0;
        let _ = bluetooth::stop_scan();
    }

    // --- Layout ---------------------------------------------------------------

    /// The part of the page below the switch.
    fn below(area: Rect) -> Rect {
        Rect::new(area.x, area.y + SWITCH_ROW, area.w, (area.h - SWITCH_ROW).max(0))
    }

    fn label(&self, button: Part) -> &'static str {
        tr(match button {
            Part::Remove => t!("Remove"),
            Part::Look => t!("Look again"),
            _ => match self.marked().map(|device| device.state) {
                Some(State::Connected | State::Connecting) => DISCONNECT,
                Some(State::Away(_)) => CONNECT,
                _ => PAIR,
            },
        })
    }

    /// The buttons, side by side at the lower edge.
    fn button_rects(area: Rect) -> [Rect; BUTTONS.len()] {
        // The first one is as wide as it is at its widest, so that nothing moves.
        let main = [PAIR, CONNECT, DISCONNECT].map(|label| widgets::button_width(tr(label))).into_iter().max();
        let mut x = area.x;
        [main.unwrap_or(0), widgets::button_width(tr("Remove")), widgets::button_width(tr("Look again"))].map(|width| {
            let rect = Rect::new(x, area.bottom() - theme::CONTROL_HEIGHT, width, theme::CONTROL_HEIGHT);
            x = rect.right() + BUTTON_GAP;
            rect
        })
    }

    /// The lines about the marked device, or about what was done.
    fn words_rect(area: Rect) -> Rect {
        let height = LINES as i32 * LINE;
        Rect::new(area.x, area.bottom() - theme::CONTROL_HEIGHT - GAP - height, area.w, height)
    }

    fn list_rect(area: Rect) -> Rect {
        let top = Self::below(area).y;
        let rows = ((Self::words_rect(area).y - GAP - top - 2) / ROW).max(1);
        Rect::new(area.x, top, area.w, List::height_of(rows as usize))
    }

    /// Why there is no list.
    fn no_adapter(&self) -> String {
        let status = &self.status;
        let name = if status.name.is_empty() { tr("The Bluetooth adapter") } else { &status.name };
        match status.adapter {
            Adapter::None => String::from(tr("This computer has no Bluetooth adapter that DuffOS knows.")),
            Adapter::Off => String::from(tr("Bluetooth is off. Devices that are paired stay paired and are not connected.")),
            Adapter::Starting | Adapter::On => String::from(tr("Bluetooth is starting...")),
            Adapter::NeedsFile => {
                tf!("{adapter} needs a file of its maker to work, and DuffOS does not have it.", adapter = name)
            }
            Adapter::LowEnergy => {
                tf!("{adapter} only speaks Bluetooth Low Energy, which DuffOS does not know yet.", adapter = name)
            }
            Adapter::Failed => {
                tf!("{adapter} does not answer as it should. Pull it out and plug it in again.", adapter = name)
            }
            Adapter::SafeMode => String::from(tr("In safe mode Bluetooth is not started.")),
        }
    }

    fn words(&self) -> String {
        if !self.is_on() {
            return self.no_adapter();
        }
        if !self.said.is_empty() {
            return self.said.clone();
        }
        let Some(device) = self.marked() else {
            return String::from(if self.is_looking() {
                tr("Looking for devices. One that is new has to be told to show itself: most have a button for it, to be held down.")
            } else {
                tr("Nothing was found. Hold down the button of the device with which it shows itself, and look again.")
            });
        };
        let name = name(device);
        match device.state {
            State::Connected => tf!("{name} is paired and connected.", name = name),
            State::Connecting => tf!("{name} is being called. A key or a click on it helps.", name = name),
            State::Away(Some(why)) => tf!("{name} is not connected: {why}.", name = name, why = because(why)),
            State::Away(None) => tf!("{name} is paired. It comes back by itself when it is used.", name = name),
            State::LowEnergy => {
                tf!("{name} only speaks Bluetooth Low Energy, which DuffOS does not know yet.", name = name)
            }
            State::Nearby if device.kind == Kind::Other => {
                tf!("{name} does not say that it is a keyboard or a mouse. DuffOS can use nothing else by Bluetooth.", name = name)
            }
            State::Nearby => tf!("{name} is near. Once it is paired, this computer can be used with it.", name = name),
        }
    }

    // --- What can be done -------------------------------------------------------

    fn can(&self, part: Part) -> bool {
        match part {
            Part::Switch => !matches!(self.status.adapter, Adapter::None | Adapter::SafeMode),
            Part::Devices => self.is_on(),
            Part::Main => self.is_on() && self.marked().is_some_and(|device| device.state != State::LowEnergy),
            Part::Remove => self.is_on() && self.marked().is_some_and(Device::is_paired),
            Part::Look => self.is_on() && !self.is_looking(),
            Part::Row(_) => true,
        }
    }

    /// Takes the keyboard away from what is of no use any more: to the list, or to the switch.
    fn leave_part(&self, place: &mut Place<'_>) {
        if place.focus().is_some_and(|part| !self.can(part)) {
            place.focus_on(if self.is_on() { Part::Devices } else { Part::Switch });
        }
    }

    /// Draws the page as it is without the panel that has just been answered: the system may
    /// ask something over it now.
    fn show_page(&mut self, place: &mut Place<'_>) {
        place.redraw();
        place.draw(self);
    }

    /// Says why the system has not done something, unless it is the user who has not allowed it.
    fn refused(&mut self, place: &mut Place<'_>, title: &str, error: Error) {
        if error == Error::Cancelled {
            test_line!("settings", "no administrator has allowed it");
            return;
        }
        test_line!("settings", "not done: {error}");
        let text = match error {
            Error::NoSuchDevice => String::from(tr("The device is not there any more. Look for it again.")),
            Error::Busy => String::from(tr("Another device is being paired. Try again in a moment.")),
            error => tf!("This could not be done: {why}.", why = shown(&error)),
        };
        place.tell(self, Dialog::message(title, &text).warning());
    }

    fn flip(&mut self, place: &mut Place<'_>) {
        let connected = self.devices.iter().filter(|device| device.state == State::Connected).count();
        if place.settings().bluetooth && connected != 0 {
            let text = tr("Keyboards and mice that are connected by Bluetooth stop working. To switch it on again takes others.");
            let question = Dialog::confirm(tr("Switch Bluetooth off"), text, &[tr("Switch off"), tr("Cancel")]).warning();
            if place.tell(self, question) != 0 {
                return;
            }
            self.show_page(place);
        }
        switch::flip(SWITCHES[0], self, place);
        self.said.clear();
        self.look();
    }

    /// Pairs the marked device.
    fn pair(&mut self, place: &mut Place<'_>) {
        let Some(device) = self.marked().cloned() else { return };
        self.stop_looking();
        let reason = said!("Pair the Bluetooth device {name}", name = Plain(name(&device)));
        if let Err(error) = rights::with_administrator(&reason, || bluetooth::pair(device.address)) {
            return self.refused(place, tr("Pair a device"), error);
        }
        test_line!("settings", "pairing {}", name(&device));
        self.follow(place, &device);
        self.read_all();
        self.mark(device.address);
        self.list.show_cursor();
        place.redraw();
    }

    /// Shows how far the pairing with a device is, until it is over or the user does not want
    /// it any more.
    fn follow(&mut self, place: &mut Place<'_>, device: &Device) {
        let (title, name, address) = (tr("Pair a device"), name(device), device.address);
        let step_now = || match bluetooth::status().ok()?.pairing {
            Some(Pairing { address: now, step }) if now == address => Some(step),
            _ => None,
        };
        loop {
            // Another program may have begun something else. That is not for this one to say.
            let Some(step) = step_now() else { return };
            let mut dialog = match step {
                Step::Begun => {
                    let text = tf!("Talking to {name}...", name = name);
                    Dialog::confirm(title, &text, &[tr("Cancel")])
                }
                Step::Compare(code) => {
                    let text = tf!("Does {name} show the number {code}?", name = name, code = number(code));
                    // Whoever has just pressed Enter has not looked yet.
                    Dialog::confirm(title, &text, &[tr("Yes"), tr("No")]).careful()
                }
                Step::Type(code) => {
                    let text = tf!("Type {code} on {name}, and then Enter.", name = name, code = number(code));
                    Dialog::confirm(title, &text, &[tr("Cancel")])
                }
                Step::Unproven => {
                    let text = tf!(
                        "{name} can neither show a number nor take one. So nobody can tell whether it is your device or that of somebody nearby who pretends to be it, and who could type on this computer then. Pair it all the same?",
                        name = name
                    );
                    Dialog::confirm(title, &text, &[tr("Pair"), tr("Cancel")]).warning().careful()
                }
                Step::Done => {
                    test_line!("settings", "paired {name}");
                    self.said = tf!("{name} was paired.", name = name);
                    return;
                }
                Step::Failed(Why::ByUser) => return,
                Step::Failed(why) => {
                    test_line!("settings", "not paired: {why:?}");
                    let text = tf!("{name} was not paired: {why}.", name = name, why = because(why));
                    place.tell(self, Dialog::message(title, &text).warning());
                    return;
                }
            };
            let since = time::uptime_ms();
            let mut is_the_same = || {
                let share = (time::uptime_ms() - since) * 1000 / STEP_MS;
                (step_now() == Some(step)).then_some(share.min(1000) as u32)
            };
            let answer = place.ask(self, |window, behind| dialog.run_while(window, behind, &mut is_the_same));
            let is_yes = answer == Some(0) && matches!(step, Step::Compare(_) | Step::Unproven);
            self.show_page(place);
            let result = match answer {
                None => Ok(()),
                Some(_) if is_yes => {
                    let reason = said!("Pair the Bluetooth device {name}", name = Plain(name));
                    rights::with_administrator(&reason, || bluetooth::confirm(address))
                }
                Some(_) => bluetooth::refuse(address),
            };
            match result {
                // It was over just before the answer: the next look says how it has ended.
                Ok(()) | Err(Error::NotFound) => {}
                // The adapter is gone, and with it what was not wanted.
                Err(Error::NoSuchDevice) if !is_yes => {}
                Err(error) => {
                    let _ = bluetooth::refuse(address);
                    return self.refused(place, title, error);
                }
            }
            if answer.is_some() && !is_yes {
                self.said = tf!("{name} was not paired.", name = name);
                return;
            }
        }
    }

    /// Connects the marked device, or ends its connection.
    fn connect(&mut self, place: &mut Place<'_>, device: &Device) {
        self.stop_looking();
        let (result, title) = match device.state {
            State::Away(_) => (bluetooth::connect(device.address), tr("Connect")),
            _ => (bluetooth::disconnect(device.address), tr("Disconnect")),
        };
        self.said.clear();
        self.read_all();
        place.redraw();
        if let Err(error) = result {
            self.refused(place, title, error);
        }
    }

    fn remove(&mut self, place: &mut Place<'_>) {
        let Some(device) = self.marked().cloned() else { return };
        let (title, name) = (tr("Remove a device"), name(&device));
        let text = tf!("Remove {name}? This computer does not know it any more then, and it has to be paired again to be used here.", name = name);
        if place.tell(self, Dialog::confirm(title, &text, &[tr("Remove"), tr("Cancel")])) != 0 {
            return;
        }
        self.show_page(place);
        let reason = said!("Remove the Bluetooth device {name}", name = Plain(name));
        if let Err(error) = rights::with_administrator(&reason, || bluetooth::forget(device.address)) {
            return self.refused(place, title, error);
        }
        test_line!("settings", "removed {name}");
        // The kernel needs a moment for it, and the row goes when it is done.
        self.read_all();
        self.said = tf!("{name} was removed.", name = name);
        place.redraw();
    }
}

impl page::Page for BluetoothPage {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        let picture = |description| Icon::from_description(description).unwrap_or(Icon::Computer);
        let nothing =
            Status { adapter: Adapter::None, name: String::new(), place: String::new(), is_scanning: false, pairing: None };
        let mut this = Self {
            status: nothing,
            devices: Vec::new(),
            list: List::new(),
            look_until: 0,
            look_next: 0,
            said: String::new(),
            icon: picture(ICON),
            pictures: [KEYBOARD, MOUSE, BOTH, OTHER_INPUT, OTHER].map(picture),
        };
        this.read_all();
        this
    }

    fn title(&self) -> &'static str {
        t!("Bluetooth")
    }

    fn icon(&self) -> Icon {
        self.icon
    }

    fn about(&self) -> &'static str {
        t!("Devices that are used without a cable.")
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.said.clear();
        self.read_all();
        self.look();
        self.list.cursor = 0;
        self.list.show_cursor();
        place.redraw();
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.read_all() {
            self.leave_part(place);
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, place: &mut Place<'_>) -> bool {
        let was_looking = self.is_looking();
        self.keep_looking();
        let is_new = self.read_all() | (was_looking != self.is_looking());
        if is_new {
            self.leave_part(place);
        }
        is_new
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let all = [Part::Switch, Part::Devices, Part::Main, Part::Remove, Part::Look];
        all.into_iter().filter(|&part| self.can(part)).collect()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let area = place.area();
        if switch::at(&SWITCHES, area, x, y).is_some() {
            return Some(Part::Switch).filter(|&part| self.can(part));
        }
        if !self.is_on() {
            return None;
        }
        if let Some(spot) = self.list.at(x, y) {
            return Some(Part::Row(spot));
        }
        let mut buttons = BUTTONS.into_iter().zip(Self::button_rects(area));
        buttons.find(|(button, rect)| rect.contains(x, y) && self.can(*button)).map(|(button, _)| button)
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        self.list.arrange(Self::list_rect(place.area()), self.devices.len());
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let touch = place.touch(Part::Switch).disabled(!self.can(Part::Switch));
        switch::paint(painter, &SWITCHES, area, place.settings(), |_| touch);
        let columns = (area.w.max(0) as usize / font::CELL_W).max(1);
        let lines = widgets::wrap(&self.words(), columns);
        if !self.is_on() {
            for (at, line) in lines.iter().enumerate() {
                painter.text(area.x, Self::below(area).y + at as i32 * LINE, line, theme::TEXT);
            }
            return;
        }
        let marks = Marks {
            focused: place.keyboard_on() == Some(Part::Devices),
            over: place.over(|part| match part {
                Part::Row(spot) => Some(spot),
                _ => None,
            }),
            chosen: None,
        };
        self.list.paint(painter, &marks, |painter, row, area| {
            let device = &self.devices[row];
            // The picture stands where other lists have the mark of what is chosen.
            let (x, y) = (area.x - 8 - icons::SMALL as i32, area.y + (area.h - icons::SMALL as i32) / 2);
            painter.icon(self.pictures[picture_of(device.kind)], icons::SMALL, x, y, theme::TEXT);
            // The one the buttons are for shows also while the keyboard is somewhere else.
            let weight = if row == self.list.cursor { Weight::Bold } else { Weight::Regular };
            let state = state_of(device);
            let state_x = area.right() - font::text_width(state);
            painter.text_fitted(area.x, text_y(area), name(device), state_x - 12 - area.x, theme::TEXT, weight);
            painter.text(state_x, text_y(area), state, theme::TEXT_MUTED);
        });
        let words = Self::words_rect(area);
        for (at, line) in lines.iter().take(LINES).enumerate() {
            painter.text(words.x, words.y + at as i32 * LINE, line, theme::TEXT_MUTED);
        }
        for (button, rect) in BUTTONS.into_iter().zip(Self::button_rects(area)) {
            widgets::button(painter, rect, self.label(button), Look::Plain, place.touch(button).disabled(!self.can(button)));
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let devices: Vec<String> =
            self.devices.iter().map(|device| format!("{} ({:?}, {:?})", device.name, device.kind, device.state)).collect();
        format!(
            "Bluetooth: on {}, adapter {:?}, devices {}, marked {}, looking {}, keyboard on {}; {}",
            yes_no(place.settings().bluetooth),
            self.status.adapter,
            if devices.is_empty() { String::from("none") } else { devices.join(" | ") },
            self.marked().map_or("nothing", |device| &device.name),
            yes_no(self.is_on() && self.is_looking()),
            place.keyboard_told(),
            self.words(),
        )
    }

    fn is_button(&self, part: Part) -> bool {
        BUTTONS.contains(&part)
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        if !self.can(part) {
            return;
        }
        match (part, self.marked().cloned()) {
            (Part::Switch, _) => self.flip(place),
            (Part::Remove, _) => self.remove(place),
            (Part::Look, _) => {
                self.said.clear();
                self.look();
            }
            (Part::Main, Some(device)) if device.is_paired() => self.connect(place, &device),
            // Enter in the list begins something, and never ends a connection.
            (Part::Devices, Some(device)) if matches!(device.state, State::Away(_)) => self.connect(place, &device),
            (Part::Main | Part::Devices, Some(device)) if device.state == State::Nearby => self.pair(place),
            _ => {}
        }
        self.leave_part(place);
        place.redraw();
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match part {
            Part::Devices if self.list.key(&key) => {
                self.said.clear();
                place.redraw();
            }
            Part::Devices if key.key == Key::Delete => self.act(place, Part::Remove),
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Row(Spot::Row(row)) => {
                place.focus_on(Part::Devices);
                self.list.cursor = row;
                self.said.clear();
                if press.clicks == 2 {
                    self.act(place, Part::Devices);
                }
            }
            Part::Row(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Switch => {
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
