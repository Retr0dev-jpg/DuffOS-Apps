//! The page "Mouse and touchpad" of Settings: how far the pointer goes for the
//! hand, which hand that is, and what a touchpad makes of the fingers.
//!
//! All of it is the user's own, and in use at once: the pointer that moves the
//! knob of a speed goes with the new one already. Of a touchpad there is only
//! something to choose if the computer has one that DuffOS knows. One can be plugged
//! in, so the page looks again every second.
//!
//! Where the window is too low for all of it, the page scrolls by whole blocks, and
//! the keyboard brings into view what it comes to.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, CELL_W};
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{Scrollbar, Slider, wrap};
use duffos_sdk::lang::{t, tr};
use duffos_sdk::registry::system::{Settings, Speed};
use duffos_sdk::system;

use crate::page::{self, Page, Press, activates};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

/// A mouse with its wheel, from above.
const ICON: &str = "tint outline 16 6 32 52 16 5, line 32 17 32 26 5";
/// How often the page looks whether there is a touchpad.
const LOOK_MS: u64 = 1000;
/// Height of a heading, of a line of text, and the room between a block and the next one.
const HEADING: i32 = 24;
const LINE: i32 = 20;
const GAP: i32 = 12;
/// The marks below a slider, one for each speed: how long they are.
const MARKS: i32 = 5;
/// How long a slider is at most, and the room between it and the words at its ends.
const SLIDER: i32 = 300;
const WORD_GAP: i32 = 14;
/// The last place on a slider. The speeds begin with one, and the places with zero.
const LAST: u64 = (Speed::FASTEST.number() - Speed::SLOWEST.number()) as u64;

const LEFT_HANDED: Switch = Switch {
    name: "LeftHanded",
    label: t!("Left-handed: swap the two buttons"),
    hint: t!("The right one is then the main one."),
    is_on: |settings| settings.left_handed,
    set: |settings, on| settings.left_handed = on,
};
const TAP: Switch = Switch {
    name: "TapToClick",
    label: t!("Tap to click"),
    hint: t!("With two fingers it is a right click."),
    is_on: |settings| settings.touchpad.tap,
    set: |settings, on| settings.touchpad.tap = on,
};
const NATURAL: Switch = Switch {
    name: "NaturalScrolling",
    label: t!("Natural scrolling"),
    hint: t!("The page follows your two fingers."),
    is_on: |settings| settings.touchpad.natural,
    set: |settings, on| settings.touchpad.natural = on,
};
const TYPING: Switch = Switch {
    name: "IgnoreWhileTyping",
    label: t!("Ignore while typing"),
    hint: t!("Brushing the pad then does nothing."),
    is_on: |settings| settings.touchpad.ignore_while_typing,
    set: |settings, on| settings.touchpad.ignore_while_typing = on,
};

/// What has a speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Mouse,
    Touchpad,
}

impl Device {
    const ALL: [Device; 2] = [Device::Mouse, Device::Touchpad];

    /// The heading, in the language in use.
    fn words(self) -> &'static str {
        match self {
            Device::Mouse => tr("Mouse"),
            Device::Touchpad => tr("Touchpad"),
        }
    }

    fn speed(self, settings: &Settings) -> Speed {
        match self {
            Device::Mouse => settings.mouse_speed,
            Device::Touchpad => settings.touchpad.speed,
        }
    }

    fn set_speed(self, settings: &mut Settings, speed: Speed) {
        match self {
            Device::Mouse => settings.mouse_speed = speed,
            Device::Touchpad => settings.touchpad.speed = speed,
        }
    }
}

/// What there is one below the other on the page.
#[derive(Clone, Copy, PartialEq)]
enum Block {
    /// A heading, and the speed below it.
    Speed(Device),
    Switch(Switch),
    /// The heading, and that there is none.
    NoTouchpad,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Speed(Device),
    Switch(Switch),
    Bar,
}

impl core::fmt::Debug for Part {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Part::Speed(device) => write!(f, "{device:?}Speed"),
            Part::Switch(switch) => write!(f, "{switch:?}"),
            Part::Bar => f.write_str("Bar"),
        }
    }
}

type Place<'a> = page::Place<'a, Part>;

pub struct Pointer {
    has_touchpad: bool,
    /// In the order of [`Device::ALL`].
    sliders: [Slider; 2],
    /// The first block that shows, and how high the part of the window is that
    /// the page has.
    top: usize,
    height: i32,
    bar: Scrollbar,
}

/// The slider in the block of a speed, between the words at its ends.
fn slider_rect(block: Rect) -> Rect {
    let [slow, fast] = [tr("Slow"), tr("Fast")].map(|word| font::text_width(word) + WORD_GAP);
    Rect::new(block.x + slow, block.y + HEADING, SLIDER.min(block.w - slow - fast), Slider::HEIGHT)
}

/// The line that says that there is no touchpad, as wide as the page is.
fn no_touchpad(width: i32) -> Vec<String> {
    wrap(tr("This computer has no touchpad that DuffOS knows."), width as usize / CELL_W)
}

impl Pointer {
    /// Looks whether there is a touchpad. Says whether that is different.
    fn look(&mut self, place: &mut Place<'_>) -> bool {
        let has_touchpad = system::touchpads() > 0;
        if core::mem::replace(&mut self.has_touchpad, has_touchpad) == has_touchpad {
            return false;
        }
        // The keyboard may have been on something that is there no more.
        if place.focus().is_some_and(|part| !self.stops(place).contains(&part)) {
            place.focus_on(Part::Speed(Device::Mouse));
            self.come_to(Part::Speed(Device::Mouse));
        }
        true
    }

    fn blocks(&self) -> Vec<Block> {
        let mut blocks = alloc::vec![Block::Speed(Device::Mouse), Block::Switch(LEFT_HANDED)];
        if self.has_touchpad {
            blocks.push(Block::Speed(Device::Touchpad));
            blocks.extend([TAP, NATURAL, TYPING].map(Block::Switch));
        } else {
            blocks.push(Block::NoTouchpad);
        }
        blocks
    }

    /// How high a block is, without the room below it.
    fn height_of(block: Block, width: i32) -> i32 {
        match block {
            Block::Speed(_) => HEADING + Slider::HEIGHT + MARKS,
            // The rows of the switches have the room below them already.
            Block::Switch(_) => SWITCH_ROW - GAP,
            Block::NoTouchpad => HEADING + no_touchpad(width).len() as i32 * LINE,
        }
    }

    /// How many of `blocks` have room, one below the other. The first one always has.
    fn fitting(&self, blocks: impl Iterator<Item = Block>, width: i32) -> usize {
        let mut bottom = 0;
        let fits = |&block: &Block| {
            let fits = bottom + Self::height_of(block, width) <= self.height;
            bottom += Self::height_of(block, width) + GAP;
            fits
        };
        blocks.take_while(fits).count().max(1)
    }

    /// The blocks that show, and where.
    fn in_view(&self, area: Rect) -> Vec<(Block, Rect)> {
        let blocks = self.blocks();
        let shown = blocks.get(self.top..).unwrap_or_default();
        let place = |y: &mut i32, &block: &Block| {
            let rect = Rect::new(area.x, *y, area.w, Self::height_of(block, area.w));
            *y = rect.bottom() + GAP;
            Some((block, rect))
        };
        shown.iter().take(self.fitting(shown.iter().copied(), area.w)).scan(area.y, place).collect()
    }

    /// How many blocks show when the last one does.
    fn last_ones(&self, width: i32) -> usize {
        self.fitting(self.blocks().into_iter().rev(), width)
    }

    /// Begins with another block, as far down as there is something below it.
    fn scroll_to(&mut self, top: usize, width: i32) {
        self.top = top.min(self.blocks().len() - self.last_ones(width));
    }

    /// The speed of a device is to be the one at this place of its slider.
    fn set_speed(&mut self, place: &mut Place<'_>, device: Device, at: Option<u64>) {
        let Some(speed) = at.and_then(|at| Speed::new(at as i64 + i64::from(Speed::SLOWEST.number()))) else {
            return;
        };
        place.change(self, |settings| device.set_speed(settings, speed));
        place.redraw();
    }

    fn paint_speed(&self, painter: &mut Painter<'_, '_>, area: Rect, device: Device, place: &Place<'_>) {
        painter.bold(area.x, area.y, device.words(), theme::TEXT_MUTED);
        let track = slider_rect(area);
        painter.text(area.x, text_y(track), tr("Slow"), theme::TEXT);
        painter.text(track.right() + WORD_GAP, text_y(track), tr("Fast"), theme::TEXT);
        for speed in 0..=LAST as i32 {
            // The knob does not leave the line at its ends: its middle is half of it further in.
            let half = Slider::HEIGHT / 2 - 3;
            let x = track.x + half + (track.w - 2 * half) * speed / LAST as i32;
            painter.round(Rect::new(x, track.bottom(), 1, MARKS), 0, theme::TEXT_MUTED);
        }
        self.sliders[device as usize].paint(painter, place.touch(Part::Speed(device)));
    }
}

impl Page for Pointer {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        // Whether there is a touchpad is looked for when the user comes to the page.
        Self { has_touchpad: false, sliders: [Slider::new(), Slider::new()], top: 0, height: 0, bar: Scrollbar::new(true) }
    }

    fn title(&self) -> &'static str {
        t!("Mouse and touchpad")
    }

    fn name_in_list(&self) -> &'static str {
        t!("Mouse/touchpad")
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Settings)
    }

    fn about(&self) -> &'static str {
        t!("How the pointer follows your hand.")
    }

    fn arrange(&mut self, place: &mut Place<'_>) {
        let area = place.area();
        self.height = area.h;
        self.scroll_to(self.top, area.w);
        // It stands in the empty edge of the window, and takes no room away.
        let track = Rect::new(area.right() + 6, area.y, theme::SCROLLBAR, area.h);
        self.bar.set(track, self.blocks().len(), self.last_ones(area.w), self.top);
        let in_view = self.in_view(area);
        for (slider, device) in self.sliders.iter_mut().zip(Device::ALL) {
            let at = in_view.iter().find(|(block, _)| *block == Block::Speed(device));
            let speed = device.speed(place.settings()).number() - Speed::SLOWEST.number();
            match at {
                Some(&(_, area)) => slider.set(slider_rect(area), speed.into(), LAST),
                // Nobody can touch one that does not show.
                None => slider.set(Rect::new(0, 0, 0, 0), speed.into(), LAST),
            }
        }
    }

    fn enter(&mut self, place: &mut Place<'_>) {
        self.top = 0;
        self.look(place);
    }

    fn read(&mut self, place: &mut Place<'_>) {
        if self.look(place) {
            place.redraw();
        }
    }

    fn every_ms(&self) -> Option<u64> {
        Some(LOOK_MS)
    }

    fn tick(&mut self, place: &mut Place<'_>) -> bool {
        self.look(place)
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let stop = |block| match block {
            Block::Speed(device) => Some(Part::Speed(device)),
            Block::Switch(switch) => Some(Part::Switch(switch)),
            Block::NoTouchpad => None,
        };
        self.blocks().into_iter().filter_map(stop).collect()
    }

    /// The part the keyboard has come to is brought into view.
    fn come_to(&mut self, part: Part) {
        let blocks = self.blocks();
        let is_it = |block: &Block| match (*block, part) {
            (Block::Speed(device), Part::Speed(other)) => device == other,
            (Block::Switch(switch), Part::Switch(other)) => switch == other,
            _ => false,
        };
        let Some(at) = blocks.iter().position(is_it) else {
            return;
        };
        // How wide the page is matters for the line about no touchpad alone, and to that nobody
        // comes.
        let first = at + 1 - self.fitting(blocks[..=at].iter().rev().copied(), 0);
        self.top = self.top.clamp(first, at);
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        if self.bar.needed() && self.bar.contains(x, y) {
            return Some(Part::Bar);
        }
        self.in_view(place.area()).into_iter().find_map(|(block, area)| match block {
            Block::Speed(device) => self.sliders[device as usize].contains(x, y).then_some(Part::Speed(device)),
            Block::Switch(switch) => switch::at(&[switch], area, x, y).map(Part::Switch),
            Block::NoTouchpad => None,
        })
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        for (block, area) in self.in_view(place.area()) {
            match block {
                Block::Speed(device) => self.paint_speed(painter, area, device, place),
                Block::Switch(switch) => {
                    switch::paint(painter, &[switch], area, place.settings(), |switch| place.touch(Part::Switch(switch)));
                }
                Block::NoTouchpad => {
                    painter.bold(area.x, area.y, Device::Touchpad.words(), theme::TEXT_MUTED);
                    for (line, words) in no_touchpad(area.w).iter().enumerate() {
                        painter.text(area.x, area.y + HEADING + line as i32 * LINE, words, theme::TEXT);
                    }
                }
            }
        }
        if self.bar.needed() {
            self.bar.paint(painter, place.is_over(Part::Bar));
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        let settings = place.settings();
        let pad = settings.touchpad;
        let mut told = format!("Mouse and touchpad: speed {}, left-handed {}, ", settings.mouse_speed.number(), yes_no(settings.left_handed));
        told.push_str(&if self.has_touchpad {
            let [tap, natural, typing] = [pad.tap, pad.natural, pad.ignore_while_typing].map(yes_no);
            format!("pad speed {}, tap {tap}, natural {natural}, ignored while typing {typing}, ", pad.speed.number())
        } else {
            String::from("no touchpad, ")
        });
        if self.top > 0 {
            told.push_str(&format!("from block {} on, ", self.top));
        }
        told + "keyboard on " + &place.keyboard_told()
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        if let Part::Switch(switch) = part {
            switch::flip(switch, self, place);
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        if let Part::Speed(device) = part {
            let at = self.sliders[device as usize].key(&key, 1);
            self.set_speed(place, device, at);
        } else if activates(&key) {
            self.act(place, part);
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, press: Press) {
        match part {
            Part::Speed(device) => {
                place.focus_on(part);
                let at = self.sliders[device as usize].press(press.x);
                self.set_speed(place, device, at);
            }
            Part::Switch(_) => {
                place.focus_on(part);
                self.act(place, part);
            }
            Part::Bar => {
                if let Some(top) = self.bar.press(press.x, press.y) {
                    self.scroll_to(top, place.area().w);
                }
            }
        }
    }

    fn drag(&mut self, place: &mut Place<'_>, x: i32, y: i32) -> bool {
        for device in Device::ALL {
            let slider = &mut self.sliders[device as usize];
            if slider.is_held() {
                let at = slider.drag(x);
                self.set_speed(place, device, at);
                return true;
            }
        }
        if !self.bar.dragging() {
            return false;
        }
        if let Some(top) = self.bar.drag(x, y) {
            self.scroll_to(top, place.area().w);
            place.redraw();
        }
        true
    }

    fn release(&mut self) {
        for slider in &mut self.sliders {
            slider.release();
        }
        self.bar.release();
    }

    fn wheel(&mut self, place: &mut Place<'_>, _: i32, _: i32, rows: isize) {
        let before = self.top;
        self.scroll_to(self.top.saturating_add_signed(rows.signum()), place.area().w);
        if self.top != before {
            place.redraw();
        }
    }
}
