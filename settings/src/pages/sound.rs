//! The page "Sound" of Settings: what the sound comes out of, how loud it is, and two tones
//! to hear whether the loudspeakers are where they should be.
//!
//! All of it can change while the page shows: something is plugged in, a key of the keyboard
//! makes it louder, the panel in the taskbar does. So the page looks again twice a second.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look, Slider, stepped};
use duffos_sdk::lang::{shown, t, tf, tr};
use duffos_sdk::registry::system::{DeviceName, Settings, Sound};
use duffos_sdk::sound::tone::{self, Note, Shape, Side};
use duffos_sdk::sound::{self, Gain, Kind, Output, RATE, Source, device};
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::time;

use crate::frame::stored_settings;
use crate::list::{List, Marks, Spot};
use crate::page::{self, Press, activates};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

const MUTE: Switch = Switch {
    name: "Mute",
    label: t!("Mute"),
    hint: t!("Nothing is heard until it is switched off."),
    is_on: |settings| settings.sound.muted,
    set: |settings, on| settings.sound.muted = on,
};

/// Height of the heading above the list, and of the one above the slider.
const HEADING: i32 = 24;
/// Blank space below the list, and below the slider.
const GAP: i32 = 16;
/// How often the page looks what has changed, in milliseconds.
const LOOK_MS: u64 = 500;
/// How often it does something while the slider is held: the registry is on the disk, and
/// not every point the pointer passes belongs there.
const HELD_MS: u64 = 150;
/// The two tones of the test: how high, in hundredths of a hertz, and how long.
const TONES: [(u32, Side); 2] = [(44_000, Side::Left), (55_000, Side::Right)];
const TONE_MS: u16 = 600;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The list of the devices.
    Outputs,
    /// A row of it, under the pointer, or its scroll bar.
    Output(Spot),
    Volume,
    Switch(Switch),
    Test,
}

type Place<'a> = page::Place<'a, Part>;

/// A row of the list: what can be chosen for the sound to come out of.
#[derive(PartialEq)]
struct Row {
    /// `None` for whatever the system takes.
    output: Option<DeviceName>,
    /// In the language in use.
    name: String,
    /// What stands at the right of it.
    note: &'static str,
    /// It can play now.
    is_ready: bool,
}

pub struct SoundPage {
    /// How it stands. Ahead of the registry while the slider is held.
    sound: Sound,
    devices: Vec<Source>,
    /// Empty if there is nothing to choose.
    rows: Vec<Row>,
    list: List,
    slider: Slider,
    /// The volume is another one than the registry has, and when that was told one last.
    is_ahead: bool,
    written: u64,
    /// The test that plays.
    test: Option<JoinHandle<()>>,
}

impl SoundPage {
    /// Looks what there is and how it stands. Returns whether anything is different.
    fn look(&mut self) -> bool {
        let sound = if self.is_ahead { self.sound } else { stored_settings().sound };
        let sources = sound::list().unwrap_or_default();
        let devices: Vec<Source> = sources.into_iter().filter(|source| source.kind == Kind::Plays).collect();
        let is_over = self.test.as_ref().is_some_and(JoinHandle::is_finished);
        if is_over && let Some(test) = self.test.take() {
            test.join();
        }
        if !is_over && sound == self.sound && devices == self.devices {
            return false;
        }
        self.sound = sound;
        self.devices = devices;
        true
    }

    /// The rows of the list, for what there is.
    fn rows(&self) -> Vec<Row> {
        let chosen = self.sound.output;
        let is_there = |output: &DeviceName| self.devices.iter().any(|device| output.is_of(&device.name));
        let missing = chosen.filter(|output| !is_there(output));
        if self.devices.is_empty() || (self.devices.len() == 1 && missing.is_none()) {
            return Vec::new();
        }
        let automatic = Row { output: None, name: tr("Automatic").into(), note: tr("the system chooses"), is_ready: true };
        let mut rows = alloc::vec![automatic];
        rows.extend(self.devices.iter().map(|device| Row {
            output: DeviceName::new(&device.name),
            name: device::shown(&device.name),
            note: match (device.is_in_use, device.is_empty) {
                (true, _) => tr("in use"),
                (_, true) => tr("nothing plugged in"),
                _ => "",
            },
            is_ready: device.is_in_use || !device.is_empty,
        }));
        rows.extend(missing.map(|output| Row {
            output: Some(output),
            name: device::shown(output.as_str()),
            note: tr("not there now"),
            is_ready: false,
        }));
        rows
    }

    fn chosen_row(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.output == self.sound.output)
    }

    /// The volume is that for headphones now.
    fn has_headphones(&self) -> bool {
        self.devices.iter().any(|device| device.is_in_use && device.is_headphones)
    }

    fn percent(&self) -> u8 {
        self.sound.level(self.has_headphones())
    }

    fn list_rect(&self, area: Rect) -> Rect {
        let below = 2 * GAP + HEADING + Slider::HEIGHT + SWITCH_ROW + theme::CONTROL_HEIGHT;
        let height = List::height_of(self.rows.len()).min(area.h - HEADING - below).max(List::height_of(2));
        Rect::new(area.x, area.y + HEADING, area.w, height)
    }

    /// The slider with the percent behind it, below the heading "Volume".
    fn volume_rect(&self, area: Rect) -> Rect {
        let top = if self.rows.is_empty() { area.y } else { self.list_rect(area).bottom() + GAP };
        Rect::new(area.x, top + HEADING, area.w, Slider::HEIGHT)
    }

    fn slider_rect(&self, area: Rect) -> Rect {
        let Rect { x, y, w, h } = self.volume_rect(area);
        Rect::new(x, y, w - 6 * font::CELL_W as i32, h)
    }

    /// What is below the slider: the switch and the button.
    fn below(&self, area: Rect) -> Rect {
        let top = self.volume_rect(area).bottom() + GAP;
        Rect::new(area.x, top, area.w, area.bottom() - top)
    }

    fn test_button(&self, area: Rect) -> Rect {
        let below = self.below(area);
        Rect::new(below.x, below.y + SWITCH_ROW, widgets::button_width(tr("Test")), theme::CONTROL_HEIGHT)
    }

    /// Lets the sound come out of what stands in a row.
    fn take(&mut self, place: &mut Place<'_>, row: usize) {
        let Some(output) = self.rows.get(row).map(|row| row.output) else {
            return;
        };
        self.list.cursor = row;
        self.list.show_cursor();
        self.sound.output = output;
        self.keep(place);
    }

    /// It is to be so loud. The registry is told now, or in a moment while the slider is
    /// held ([`SoundPage::keep_if_due`]).
    fn set_volume(&mut self, place: &mut Place<'_>, percent: u64) {
        self.sound.set_level(self.has_headphones(), percent as u8);
        self.is_ahead = true;
        self.keep_if_due(place);
        place.redraw();
    }

    fn keep_if_due(&mut self, place: &mut Place<'_>) {
        if self.is_ahead && (!self.slider.is_held() || time::uptime_ms() >= self.written + HELD_MS) {
            self.keep(place);
        }
    }

    /// Writes down how it stands.
    fn keep(&mut self, place: &mut Place<'_>) {
        let sound = self.sound;
        self.is_ahead = false;
        self.written = time::uptime_ms();
        place.change(self, |settings| settings.sound = sound);
        self.sound = place.settings().sound;
        place.redraw();
    }

    /// Plays a tone at the left and one at the right. A thread does it: the window waits
    /// for nobody.
    fn play_test(&mut self, place: &mut Place<'_>) {
        let started = Output::open(RATE, 2).and_then(|mut output| {
            thread::spawn("test of the sound", move || {
                let quiet = Note { pitch: 0, ms: 100, loudness: Gain::SILENT, shape: Shape::Held, side: Side::Both };
                let tone = |(pitch, side)| Note { pitch, ms: TONE_MS, loudness: Gain::new(1 << 14), shape: Shape::Struck, side };
                let mut frames = Vec::new();
                tone::play(&[tone(TONES[0]), quiet, tone(TONES[1])], &mut frames);
                // If the system ends it, there is nobody left to tell.
                let _ = output.write_frames(&frames).and_then(|()| output.finish());
            })
        });
        match started {
            Ok(test) => self.test = Some(test),
            Err(error) => {
                let words = tf!("The test cannot be played: {error}.", error = shown(&error));
                place.tell(self, Dialog::message(tr("Sound"), &words).warning());
            }
        }
    }
}

impl page::Page for SoundPage {
    type Part = Part;

    fn new(settings: &Settings) -> Self {
        // The devices are looked for when the user comes to the page.
        Self {
            sound: settings.sound,
            devices: Vec::new(),
            rows: Vec::new(),
            list: List::new(),
            slider: Slider::new(),
            is_ahead: false,
            written: 0,
            test: None,
        }
    }

    fn title(&self) -> &'static str {
        t!("Sound")
    }

    fn icon(&self) -> Icon {
        Icon::SoundMiddle
    }

    fn about(&self) -> &'static str {
        t!("How loud it is, and what it comes out of.")
    }

    fn enter(&mut self, _: &mut Place<'_>) {
        self.look();
        self.rows = self.rows();
        self.list.cursor = self.chosen_row().unwrap_or(0);
        self.list.show_cursor();
    }

    fn read(&mut self, _: &mut Place<'_>) {
        self.look();
    }

    fn every_ms(&self) -> Option<u64> {
        Some(if self.is_ahead { HELD_MS } else { LOOK_MS })
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        self.look() || self.is_ahead
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        if self.devices.is_empty() {
            return Vec::new();
        }
        let list = (!self.rows.is_empty()).then_some(Part::Outputs);
        list.into_iter().chain([Part::Volume, Part::Switch(MUTE), Part::Test]).collect()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if self.devices.is_empty() {
            return None;
        }
        let area = place.area();
        if !self.rows.is_empty()
            && let Some(spot) = self.list.at(x, y)
        {
            return Some(Part::Output(spot));
        }
        if self.slider.contains(x, y) {
            return Some(Part::Volume);
        }
        if self.test_button(area).contains(x, y) {
            return Some(Part::Test);
        }
        switch::at(&[MUTE], self.below(area), x, y).map(Part::Switch)
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        self.keep_if_due(place);
        let rows = self.rows();
        if rows != self.rows {
            self.rows = rows;
            self.list.cursor = self.list.cursor.min(self.rows.len().saturating_sub(1));
        }
        let area = place.area();
        self.list.arrange(self.list_rect(area), self.rows.len());
        self.slider.set(self.slider_rect(area), self.percent().into(), 100);
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        if self.devices.is_empty() {
            let words = tr("DuffOS has found nothing here that it can play sound with.");
            for (line, words) in widgets::wrap(words, area.w as usize / font::CELL_W).iter().enumerate() {
                painter.text(area.x, area.y + line as i32 * 20, words, theme::TEXT);
            }
            return;
        }

        if !self.rows.is_empty() {
            let chosen = self.chosen_row();
            let marks = Marks {
                focused: place.keyboard_on() == Some(Part::Outputs),
                over: place.over(|part| match part {
                    Part::Output(spot) => Some(spot),
                    _ => None,
                }),
                chosen,
            };
            painter.bold(area.x, area.y, tr("Output"), theme::TEXT_MUTED);
            self.list.paint(painter, &marks, |painter, index, room| {
                let row = &self.rows[index];
                let note = room.right() - font::text_width(row.note);
                let weight = if Some(index) == chosen { font::Weight::Bold } else { font::Weight::Regular };
                let color = if row.is_ready { theme::TEXT } else { theme::TEXT_MUTED };
                painter.text_fitted(room.x, text_y(room), &row.name, note - 12 - room.x, color, weight);
                painter.text(note, text_y(room), row.note, theme::TEXT_MUTED);
            });
        }

        let volume = self.volume_rect(area);
        painter.bold(area.x, volume.y - HEADING, tr("Volume"), theme::TEXT_MUTED);
        self.slider.paint(painter, place.touch(Part::Volume));
        let percent = format!("{} %", self.percent());
        let color = if self.sound.muted { theme::TEXT_MUTED } else { theme::TEXT };
        painter.text(volume.right() - font::text_width(&percent), text_y(volume), &percent, color);

        let row = switch::row(self.below(area), 0);
        switch::paint_row(painter, row, tr(MUTE.label), tr(MUTE.hint), self.sound.muted, place.touch(Part::Switch(MUTE)));

        let button = self.test_button(area);
        widgets::button(painter, button, tr("Test"), Look::Plain, place.touch(Part::Test).disabled(self.test.is_some()));
        let x = button.right() + 14;
        let words = tr("A tone left, then one right.");
        painter.text_fitted(x, text_y(button), words, area.right() - x, theme::TEXT_MUTED, font::Weight::Regular);
    }

    fn told(&self, place: &Place<'_>) -> String {
        if self.devices.is_empty() {
            return format!("Sound: no device, keyboard on {}", place.keyboard_told());
        }
        let rows: Vec<String> = self.rows.iter().map(|row| format!("{} ({})", row.name, row.note)).collect();
        let chosen = self.sound.output.as_ref().map_or("automatic", DeviceName::as_str);
        format!(
            "Sound: {} %, muted {}, output {chosen} of {}, on {}, keyboard on {}",
            self.percent(),
            yes_no(self.sound.muted),
            if rows.is_empty() { self.devices[0].name.clone() } else { rows.join(" | ") },
            self.list.cursor,
            place.keyboard_told()
        )
    }

    fn is_button(&self, part: Part) -> bool {
        part == Part::Test
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Outputs => self.take(place, self.list.cursor),
            Part::Switch(_) => {
                self.sound.muted = !self.sound.muted;
                self.keep(place);
            }
            Part::Test if self.test.is_none() => self.play_test(place),
            _ => {}
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        if part == Part::Outputs && self.list.key(&key) {
            place.redraw();
        } else if part == Part::Volume
            && let Some(percent) = self.slider.key(&key, Sound::STEP.into())
        {
            self.set_volume(place, percent);
        } else if activates(&key) {
            self.act(place, part);
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Output(Spot::Row(row)) => {
                place.focus_on(Part::Outputs);
                self.take(place, row);
            }
            Part::Output(Spot::Bar) => self.list.press_bar(press.x, press.y),
            Part::Volume => {
                place.focus_on(Part::Volume);
                if let Some(percent) = self.slider.press(press.x) {
                    self.set_volume(place, percent);
                }
            }
            Part::Switch(_) => {
                place.focus_on(part);
                self.act(place, part);
            }
            Part::Test => place.focus_on(part),
            Part::Outputs => {}
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        if self.slider.is_held() {
            if let Some(percent) = self.slider.drag(x) {
                self.set_volume(place, percent);
            }
            return true;
        }
        let moves = self.list.drag(x, y);
        if moves {
            place.redraw();
        }
        moves
    }

    fn release(&mut self) {
        // What is not written down yet is when the window is drawn next.
        self.slider.release();
        self.list.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, x: i32, y: i32, rows: isize) {
        if self.slider.contains(x, y) {
            let percent = stepped(self.percent().into(), 100, Sound::STEP.into(), -rows.signum() as i64);
            self.set_volume(place, percent);
        } else if self.list.wheel(x, y, rows) {
            place.redraw();
        }
    }
}
