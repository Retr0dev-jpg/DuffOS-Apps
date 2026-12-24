//! The page "Power" of Settings: how full the battery is, how bright the
//! screen, what the computer does when its button is pressed or its lid is
//! closed, and how warm it is.
//!
//! Each of these is a block of its own, and there is one for what the computer
//! has: a computer on a desk shows the button alone. Where the window is too
//! low for all blocks, the page scrolls by whole ones.
//!
//! The brightness is not a setting that is written here: the system is asked
//! for it, does what the screen can, and keeps in the registry what came out.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_sdk::Error;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, CELL_H, Weight};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{Dialog, Scrollbar};
use duffos_sdk::lang::{shown, t, tf, tr};
use duffos_sdk::power::{self, Battery, Contents, Degrees, Level, Status};
use duffos_sdk::registry::system::{PowerAction, Settings};

use crate::page::{self, Page, Press, beside};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

/// How often the page looks at the battery and the brightness: a key of the
/// keyboard can change the brightness as well.
const REFRESH_MS: u64 = 1000;
/// Height of a line of text, with the room below it.
const LINE: i32 = 20;
/// Room between a block and the next one.
const GAP: i32 = 12;
/// The bar that is as full as the battery.
const BATTERY_BAR: (i32, i32) = (220, 18);
/// Width of the track of the brightness where there is room for it, its height,
/// and the side of what moves along it.
const TRACK: (i32, i32) = (220, 6);
const KNOB: i32 = 16;
/// Room for the per cent behind the track.
const PERCENT: i32 = 60;
/// Room at the left and at the right of a word to choose.
const WORD_ROOM: i32 = 18;

const BESIDE_THE_SIGN: [Switch; 1] = [Switch {
    name: "BatteryPercentage",
    label: t!("Battery level in per cent by the sign"),
    hint: t!("The sign is at the left of the clock."),
    is_on: |settings| settings.battery_percentage,
    set: |settings, on| settings.battery_percentage = on,
}];

/// What there is one below the other on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Battery,
    Brightness,
    /// What happens to the computer, and what it does then.
    Event(Event),
    Percentage,
    Temperature,
}

/// What a user does to a computer without the keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Button,
    Lid,
}

impl Event {
    /// In English.
    fn words(self) -> &'static str {
        match self {
            Event::Button => t!("When the power button is pressed"),
            Event::Lid => t!("When the lid is closed"),
        }
    }

    fn action(self, settings: &Settings) -> PowerAction {
        match self {
            Event::Button => settings.power_button,
            Event::Lid => settings.lid,
        }
    }

    fn set(self, settings: &mut Settings, action: PowerAction) {
        match self {
            Event::Button => settings.power_button = action,
            Event::Lid => settings.lid = action,
        }
    }
}

impl core::fmt::Debug for Event {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Event::Button => "Button",
            Event::Lid => "Lid",
        })
    }
}

/// What the computer can do then, in the language in use.
fn action_words(action: PowerAction) -> &'static str {
    match action {
        PowerAction::ShutDown => tr("Shut down"),
        PowerAction::Nothing => tr("Nothing"),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Brightness,
    /// The words to choose from for an event.
    Actions(Event),
    /// One of them, under the pointer.
    Action(Event, PowerAction),
    Switch(Switch),
    Bar,
}

impl core::fmt::Debug for Part {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Part::Brightness => f.write_str("Brightness"),
            Part::Actions(event) | Part::Action(event, _) => write!(f, "{event:?}"),
            Part::Switch(switch) => write!(f, "{switch:?}"),
            Part::Bar => f.write_str("Bar"),
        }
    }
}

type Place<'a> = page::Place<'a, Part>;

pub struct Power {
    status: Status,
    batteries: Vec<Battery>,
    /// The first block that shows, and how high the part of the window is that
    /// the page has.
    top: usize,
    height: i32,
    bar: Scrollbar,
    /// The pointer moves the brightness, and what was asked for last with it: a
    /// screen has only a few levels.
    asked: Option<u8>,
}

/// The track of the brightness, in its block.
fn track_rect(block: Rect) -> Rect {
    let left = font::text_width(tr("Brightness")) + 16;
    let width = TRACK.0.min(block.w - left - PERCENT);
    Rect::new(block.x + left, block.y + (theme::CONTROL_HEIGHT - TRACK.1) / 2, width, TRACK.1)
}

/// The words for an event, each with its place in the block.
fn action_rects(block: Rect) -> impl Iterator<Item = (PowerAction, Rect)> {
    PowerAction::ALL.into_iter().scan(block.x, move |x, action| {
        let width = font::text_width(action_words(action)) + 2 * WORD_ROOM;
        let rect = Rect::new(*x, block.y + LINE + 4, width, theme::CONTROL_HEIGHT);
        *x = rect.right();
        Some((action, rect))
    })
}

impl Power {
    /// Asks the system how things stand. Says whether something is different.
    fn look(&mut self) -> bool {
        let (status, batteries) = (power::status(), power::batteries());
        let changed = (&status, &batteries) != (&self.status, &self.batteries);
        (self.status, self.batteries) = (status, batteries);
        changed
    }

    /// What there is on the page of this computer.
    fn blocks(&self) -> Vec<Block> {
        let all = [
            (Block::Battery, self.status.has_battery),
            (Block::Brightness, self.status.has_brightness),
            (Block::Event(Event::Button), self.status.has_button),
            (Block::Event(Event::Lid), self.status.lid_closed.is_some()),
            (Block::Percentage, self.status.has_battery),
            (Block::Temperature, self.status.temperature.is_some()),
        ];
        all.into_iter().filter_map(|(block, is_there)| is_there.then_some(block)).collect()
    }

    /// How high a block is, without the room below it.
    fn height_of(&self, block: Block) -> i32 {
        match block {
            Block::Battery => LINE + 4 + BATTERY_BAR.1 + 8 + self.batteries.len() as i32 * LINE,
            Block::Brightness => theme::CONTROL_HEIGHT,
            Block::Event(_) => LINE + 4 + theme::CONTROL_HEIGHT,
            // The rows of the switches have the room below them already.
            Block::Percentage => SWITCH_ROW - GAP,
            Block::Temperature => CELL_H as i32,
        }
    }

    /// How many of `blocks` have room, one below the other.
    fn fitting(&self, blocks: impl Iterator<Item = Block>) -> usize {
        let mut bottom = 0;
        let fits = |&block: &Block| {
            let fits = bottom + self.height_of(block) <= self.height;
            bottom += self.height_of(block) + GAP;
            fits
        };
        blocks.take_while(fits).count()
    }

    /// The blocks that show, and where. The first one always does.
    fn in_view(&self, area: Rect) -> Vec<(Block, Rect)> {
        let blocks = self.blocks();
        let shown = blocks.get(self.top..).unwrap_or_default();
        let count = self.fitting(shown.iter().copied()).max(1);
        let place = |y: &mut i32, &block: &Block| {
            let rect = Rect::new(area.x, *y, area.w, self.height_of(block));
            *y = rect.bottom() + GAP;
            Some((block, rect))
        };
        shown.iter().take(count).scan(area.y, place).collect()
    }

    /// Begins with another block, as far down as there is something below it.
    fn scroll_to(&mut self, top: usize) {
        let blocks = self.blocks();
        let last_ones = self.fitting(blocks.iter().rev().copied()).max(1);
        self.top = top.min(blocks.len().saturating_sub(last_ones));
    }

    /// Makes the screen as bright as the pointer on the track says.
    fn follow(&mut self, place: &mut Place<'_>, x: i32) {
        let Some((_, block)) = self.in_view(place.area()).into_iter().find(|(block, _)| *block == Block::Brightness) else {
            return;
        };
        let track = track_rect(block);
        // What moves does not leave the track at the ends, so its middle has less of a way.
        let way = (track.w - KNOB).max(1);
        let percent = (((x - track.x - KNOB / 2).clamp(0, way) * 100 + way / 2) / way) as u8;
        if self.asked.replace(percent) != Some(percent) {
            self.changed_brightness(place, power::set_brightness(percent));
        }
    }

    /// The system was asked for another brightness: shows what came of it.
    fn changed_brightness(&mut self, place: &mut Place<'_>, result: Result<(), Error>) {
        self.look();
        place.redraw();
        if let Err(error) = result {
            self.asked = None;
            let text = tf!("The brightness could not be changed: {error}.", error = shown(&error));
            place.tell(self, Dialog::message(tr("Settings"), &text).warning());
        }
    }

    // --- Painting ---------------------------------------------------------------

    fn paint_battery(&self, painter: &mut Painter<'_, '_>, area: Rect) {
        let mut line = |y: i32, text: &str, color| {
            painter.text_fitted(area.x, y, text, area.w, color, Weight::Regular);
        };
        line(area.y, &shown(&Level(self.status)).to_string(), theme::TEXT);
        let bar = Rect::new(area.x, area.y + LINE + 4, BATTERY_BAR.0, BATTERY_BAR.1);
        let mut y = bar.bottom() + 8;
        for battery in &self.batteries {
            line(y, &format!("{}: {}", battery.name, shown(&Contents(battery))), theme::TEXT_MUTED);
            y += LINE;
        }
        painter.panel(bar, theme::RADIUS_CONTROL, theme::CHROME, theme::BORDER);
        let inside = bar.inset(3);
        let full = inside.w * i32::from(self.status.percent.unwrap_or(0)) / 100;
        let color = if self.status.is_low() { theme::DANGER } else { theme::ACCENT_MARK };
        painter.round(Rect::new(inside.x, inside.y, full, inside.h), 2, color);
    }

    fn paint_brightness(&self, painter: &mut Painter<'_, '_>, area: Rect, place: &Place<'_>) {
        let touch = place.touch(Part::Brightness);
        let percent = i32::from(self.status.brightness.unwrap_or(0));
        let track = track_rect(area);
        painter.text(area.x, text_y(area), tr("Brightness"), theme::TEXT);
        painter.round(track, TRACK.1 / 2, theme::BORDER);
        painter.round(Rect::new(track.x, track.y, track.w * percent / 100, track.h), TRACK.1 / 2, theme::ACCENT_MARK);
        // It does not leave the track at the ends.
        let x = track.x + (track.w - KNOB) * percent / 100;
        let knob = Rect::new(x, track.y + (track.h - KNOB) / 2, KNOB, KNOB);
        painter.round(knob, KNOB / 2, theme::ACCENT_MARK);
        let hole = if touch.hovered || touch.pressed { 5 } else { 4 };
        painter.round(knob.inset(hole), KNOB / 2 - hole, theme::SURFACE);
        if touch.focused {
            painter.stroke(knob.inset(-3), KNOB / 2 + 3, theme::ACCENT_MARK);
        }
        if let Some(percent) = self.status.brightness {
            painter.text(track.right() + 12, text_y(area), &format!("{percent} %"), theme::TEXT_MUTED);
        }
    }

    fn paint_event(&self, painter: &mut Painter<'_, '_>, area: Rect, event: Event, place: &Place<'_>) {
        painter.text_fitted(area.x, area.y, tr(event.words()), area.w, theme::TEXT, Weight::Regular);
        let chosen = event.action(place.settings());
        let right = action_rects(area).last().map_or(area.x, |(_, rect)| rect.right());
        let group = Rect::new(area.x, area.y + LINE + 4, right - area.x, theme::CONTROL_HEIGHT);
        painter.panel(group, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
        for (action, rect) in action_rects(area) {
            let color = if action == chosen {
                painter.round(rect.inset(2), theme::RADIUS_CONTROL - 1, theme::ACCENT);
                theme::ON_ACCENT
            } else {
                if place.is_over(Part::Action(event, action)) {
                    painter.round(rect.inset(2), theme::RADIUS_CONTROL - 1, theme::HOVER);
                }
                theme::TEXT
            };
            painter.text(rect.x + WORD_ROOM, text_y(rect), action_words(action), color);
        }
        if place.keyboard_on() == Some(Part::Actions(event)) {
            painter.stroke(group.inset(-3), theme::RADIUS_CONTROL + 3, theme::ACCENT_MARK);
        }
    }
}

impl Page for Power {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Self {
            status: power::status(),
            batteries: power::batteries(),
            top: 0,
            height: 0,
            bar: Scrollbar::new(true),
            asked: None,
        }
    }

    fn title(&self) -> &'static str {
        t!("Power")
    }

    fn icon(&self) -> Icon {
        Icon::Power
    }

    fn about(&self) -> &'static str {
        t!("The power, and what switches it off.")
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        let area = place.area();
        self.height = area.h;
        self.scroll_to(self.top);
        let blocks = self.blocks();
        let last_ones = self.fitting(blocks.iter().rev().copied()).max(1);
        // It stands in the empty edge of the window, and takes no room away.
        let track = Rect::new(area.right() + 6, area.y, theme::SCROLLBAR, area.h);
        self.bar.set(track, blocks.len(), last_ones, self.top);
    }

    fn enter(&mut self, _: &mut Place<'_>) {
        self.top = 0;
        self.look();
    }

    fn read(&mut self, _: &mut Place<'_>) {
        self.look();
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn tick(&mut self, _: &mut Place<'_>) -> bool {
        self.look()
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let stop = |block| match block {
            Block::Brightness => Some(Part::Brightness),
            Block::Event(event) => Some(Part::Actions(event)),
            Block::Percentage => Some(Part::Switch(BESIDE_THE_SIGN[0])),
            Block::Battery | Block::Temperature => None,
        };
        self.blocks().into_iter().filter_map(stop).collect()
    }

    /// The part the keyboard has come to is brought into view.
    fn come_to(&mut self, part: Part) {
        let blocks = self.blocks();
        let of = |block: &Block| match (block, part) {
            (Block::Brightness, Part::Brightness) | (Block::Percentage, Part::Switch(_)) => true,
            (Block::Event(event), Part::Actions(other)) => *event == other,
            _ => false,
        };
        let Some(at) = blocks.iter().position(of) else {
            return;
        };
        let first = at + 1 - self.fitting(blocks[..=at].iter().rev().copied()).max(1);
        // Nobody can go to the battery with the keyboard. It is shown together with
        // the first setting, where there is room for both.
        let last = if first == 0 && blocks[..at] == [Block::Battery] { 0 } else { at };
        self.scroll_to(self.top.clamp(first, last));
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if self.bar.needed() && self.bar.contains(x, y) {
            return Some(Part::Bar);
        }
        self.in_view(place.area()).into_iter().find_map(|(block, area)| match block {
            Block::Brightness => {
                let track = track_rect(area);
                let reach = Rect::new(track.x - 6, area.y, track.w + 12, area.h);
                reach.contains(x, y).then_some(Part::Brightness)
            }
            Block::Event(event) => {
                let found = action_rects(area).find(|(_, rect)| rect.contains(x, y));
                found.map(|(action, _)| Part::Action(event, action))
            }
            Block::Percentage => switch::at(&BESIDE_THE_SIGN, area, x, y).map(Part::Switch),
            Block::Battery | Block::Temperature => None,
        })
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let blocks = self.in_view(place.area());
        for &(block, area) in &blocks {
            match block {
                Block::Battery => self.paint_battery(painter, area),
                Block::Brightness => self.paint_brightness(painter, area, place),
                Block::Event(event) => self.paint_event(painter, area, event, place),
                Block::Percentage => {
                    switch::paint(painter, &BESIDE_THE_SIGN, area, place.settings(), |switch| place.touch(Part::Switch(switch)));
                }
                Block::Temperature => {
                    let words = tf!("Temperature: {degrees}", degrees = shown(&Degrees(self.status.temperature.unwrap_or_default())));
                    painter.text(area.x, area.y, &words, theme::TEXT_MUTED);
                }
            }
        }
        if blocks.is_empty() {
            painter.text_fitted(
                place.area().x,
                place.area().y,
                tr("There is nothing to set on this computer."),
                place.area().w,
                theme::TEXT_MUTED,
                Weight::Regular,
            );
        }
        if self.bar.needed() {
            self.bar.paint(painter, place.is_over(Part::Bar));
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let settings = place.settings();
        let mut told = String::from("Power: ");
        for block in self.blocks() {
            told.push_str(&match block {
                Block::Battery => match self.status.percent {
                    Some(percent) => format!("battery {percent} %, "),
                    None => String::from("battery without values, "),
                },
                Block::Brightness => format!("brightness {} %, ", self.status.brightness.unwrap_or(0)),
                Block::Event(event) => {
                    format!("{} {}, ", format!("{event:?}").to_ascii_lowercase(), event.action(settings).name())
                }
                Block::Percentage => format!("per cent beside the sign {}, ", yes_no(settings.battery_percentage)),
                Block::Temperature => format!("{}, ", Degrees(self.status.temperature.unwrap_or_default())),
            });
        }
        let first = self.in_view(place.area()).first().map(|&(block, _)| block);
        if let Some(first) = first.filter(|_| self.top > 0) {
            told.push_str(&format!("from {first:?} on, "));
        }
        told + "keyboard on " + &place.keyboard_told()
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        if let Part::Switch(switch) = part {
            switch::flip(switch, self, place);
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        let forward = match key.key {
            Key::Right | Key::Down => true,
            Key::Left | Key::Up => false,
            _ => {
                if page::activates(&key) {
                    self.act(place, part);
                }
                return;
            }
        };
        match part {
            // What is higher up is brighter.
            Part::Brightness => {
                let brighter = matches!(key.key, Key::Right | Key::Up);
                self.changed_brightness(place, power::step_brightness(brighter));
            }
            Part::Actions(event) => {
                let action = beside(&PowerAction::ALL, event.action(place.settings()), forward);
                place.change(self, |settings| event.set(settings, action));
            }
            Part::Action(..) | Part::Switch(_) | Part::Bar => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Brightness => {
                place.focus_on(part);
                self.asked = None;
                self.follow(place, press.x);
            }
            Part::Action(event, action) => {
                place.focus_on(Part::Actions(event));
                place.change(self, |settings| event.set(settings, action));
            }
            Part::Switch(_) => {
                place.focus_on(part);
                self.act(place, part);
            }
            Part::Bar => {
                if let Some(top) = self.bar.press(press.x, press.y) {
                    self.scroll_to(top);
                }
            }
            Part::Actions(_) => {}
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        if self.asked.is_some() {
            self.follow(place, x);
            return true;
        }
        if !self.bar.dragging() {
            return false;
        }
        if let Some(top) = self.bar.drag(x, y) {
            self.scroll_to(top);
            place.redraw();
        }
        true
    }

    fn release(&mut self) {
        self.asked = None;
        self.bar.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, _: i32, _: i32, rows: isize) {
        let before = self.top;
        self.scroll_to(self.top.saturating_add_signed(rows.signum()));
        if self.top != before {
            place.redraw();
        }
    }
}
