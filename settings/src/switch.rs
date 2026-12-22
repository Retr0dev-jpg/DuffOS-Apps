//! A setting that is either on or off, as a row of a page: its name, a line
//! about it, and the switch at the right end. The pages say which switches
//! they have, each in its own file.

use core::fmt;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Touch};
use duffos_sdk::registry::system::Settings;

use crate::page::{Page, Place};

/// Height of a setting that is switched on or off, with its explanation.
pub const SWITCH_ROW: i32 = 62;

#[derive(Clone, Copy)]
pub struct Switch {
    /// What the tests call it. No two switches of a page have one name.
    pub name: &'static str,
    pub label: &'static str,
    /// The line below the label.
    pub hint: &'static str,
    pub is_on: fn(&Settings) -> bool,
    pub set: fn(&mut Settings, bool),
}

impl PartialEq for Switch {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl fmt::Debug for Switch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// The row of the switch with this place among those of a page.
fn row(area: Rect, index: usize) -> Rect {
    Rect::new(area.x - 8, area.y + index as i32 * SWITCH_ROW, area.w + 16, SWITCH_ROW - 10)
}

/// Which of the switches of a page is at a point of the window.
pub fn at(switches: &[Switch], area: Rect, x: i32, y: i32) -> Option<Switch> {
    let index = (0..switches.len()).find(|&index| row(area, index).contains(x, y))?;
    switches.get(index).copied()
}

/// Paints the switches of a page, from its top down. `touch` says how each
/// of them stands.
pub fn paint(
    painter: &mut Painter<'_, '_>,
    switches: &[Switch],
    area: Rect,
    settings: &Settings,
    touch: impl Fn(Switch) -> Touch,
) {
    for (index, switch) in switches.iter().enumerate() {
        switch.paint(painter, row(area, index), (switch.is_on)(settings), touch(*switch));
    }
}

/// Turns a switch round.
pub fn flip<Part>(switch: Switch, page: &mut dyn Page<Part = Part>, place: &mut Place<'_, Part>)
where
    Part: Copy + PartialEq + fmt::Debug,
{
    let on = !(switch.is_on)(place.settings());
    place.change(page, |settings| (switch.set)(settings, on));
}

impl Switch {
    fn paint(&self, painter: &mut Painter<'_, '_>, row: Rect, on: bool, touch: Touch) {
        if touch.hovered {
            painter.round(row, theme::RADIUS_CONTROL, theme::HOVER);
        }
        let (width, height) = widgets::SWITCH_SIZE;
        let knob = Rect::new(row.right() - 8 - width, row.y + (row.h - height) / 2, width, height);
        let word = if on { "On" } else { "Off" };
        let word_x = knob.x - 10 - font::text_width(word);
        painter.text(word_x, text_y(knob), word, theme::TEXT_MUTED);
        // The words at the left end where the ones at the right begin.
        let room = word_x - 12 - (row.x + 8);
        painter.text_fitted(row.x + 8, row.y + 8, self.label, room, theme::TEXT, font::Weight::Regular);
        painter.text_fitted(row.x + 8, row.y + 8 + 20, self.hint, room, theme::TEXT_MUTED, font::Weight::Regular);
        widgets::switch(painter, knob, on, touch);
    }
}

/// "yes" or "no": for the automated tests.
pub fn yes_no(flag: bool) -> &'static str {
    if flag { "yes" } else { "no" }
}
