//! The page "Desktop" of Settings: whether there are icons, the colour
//! behind the windows, and the icons of a new desktop put back.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_desk::{shortcut, standard};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, CELL_H};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Look};
use duffos_sdk::lang::{t, tf, tr};
use duffos_sdk::registry::system::{Backdrop, Settings};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::test_line;
use files::Disk;

use crate::page::{self, Press, activates};
use crate::switch::{self, SWITCH_ROW, Switch, yes_no};

/// Size of a sample of a colour of the desktop.
const SWATCH: (i32, i32) = (56, 36);
const SWATCH_GAP: i32 = 12;
/// The button that puts back the icons of a new desktop.
const PUT_BACK: &str = t!("Put the standard icons back");
/// What stands above that button until it was pressed.
const PUT_BACK_HINT: &str = t!("For the icons of a new desktop that are gone.");

const SWITCHES: [Switch; 1] = [Switch {
    name: "DesktopIcons",
    label: t!("Icons on the desktop"),
    hint: t!("Shortcuts to folders and programs."),
    is_on: |settings| settings.desktop_icons,
    set: |settings, on| settings.desktop_icons = on,
}];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Switch(Switch),
    /// The row of colours.
    Colours,
    /// One of them, under the pointer.
    Colour(Backdrop),
    /// The button that puts the standard icons back.
    PutBack,
}

type Place<'a> = page::Place<'a, Part>;

/// What a colour of the desktop is called, in the language in use.
fn name_of(backdrop: Backdrop) -> &'static str {
    match backdrop {
        Backdrop::Mist => tr("Mist"),
        Backdrop::Sand => tr("Sand"),
        Backdrop::Sage => tr("Sage"),
        Backdrop::Lilac => tr("Lilac"),
        Backdrop::Slate => tr("Slate"),
    }
}

pub struct Desktop {
    /// What putting the standard icons back did, in a sentence.
    said: String,
}

impl Desktop {
    fn swatch_rect(area: Rect, backdrop: Backdrop) -> Rect {
        let index = Backdrop::ALL.iter().position(|other| *other == backdrop).unwrap_or(0) as i32;
        Rect::new(area.x + index * (SWATCH.0 + SWATCH_GAP), area.y + SWITCH_ROW + 30, SWATCH.0, SWATCH.1)
    }

    /// The button that puts the standard icons back, at the foot of the
    /// page.
    fn put_back_rect(area: Rect) -> Rect {
        Rect::new(
            area.x,
            area.bottom() - theme::CONTROL_HEIGHT,
            widgets::button_width(tr(PUT_BACK)),
            theme::CONTROL_HEIGHT,
        )
    }

    /// Puts back the icons of a new desktop that are gone from this one.
    fn put_back(&mut self, place: &mut Place<'_>) {
        place.redraw();
        match standard::put_back(&mut Disk) {
            Ok(written) if written.is_empty() => {
                test_line!("settings", "no standard icon is missing");
                self.said = String::from(tr("None of the seven is missing."));
            }
            Ok(written) => {
                let labels: Vec<&str> = written.iter().map(|link| shortcut::label(link)).collect();
                let listed = labels.join(", ");
                let count = match labels.len() {
                    1 => String::from("1 standard icon"),
                    more => format!("{more} standard icons"),
                };
                let _ = system::write_log(LogLevel::Ok, &format!("Put {count} back on the desktop ({listed})"));
                test_line!("settings", "put back on the desktop: {}", written.join(", "));
                // The line has room for three names; more are counted.
                self.said = match labels.len() {
                    1..=3 => tf!("Put back: {listed}.", listed = listed),
                    count => tf!("{count} standard icons were put back.", count = count),
                };
            }
            Err(error) => {
                test_line!("settings", "could not put the standard icons back: {}", widgets::explain_in_english(error));
                let text = tf!("The standard icons could not be put back. {error}", error = widgets::explain(error));
                place.tell(self, Dialog::message(tr("Desktop"), &text).warning());
            }
        }
    }
}

impl page::Page for Desktop {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Self { said: String::new() }
    }

    fn title(&self) -> &'static str {
        t!("Desktop")
    }

    fn icon(&self) -> Icon {
        Icon::Pictures
    }

    fn about(&self) -> &'static str {
        t!("What is behind the windows.")
    }

    fn enter(&mut self, _: &mut Place<'_>) {
        self.said.clear();
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        let mut stops = SWITCHES.map(Part::Switch).to_vec();
        stops.extend(vec![Part::Colours, Part::PutBack]);
        stops
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let area = place.area();
        if let Some(switch) = switch::at(&SWITCHES, area, x, y) {
            return Some(Part::Switch(switch));
        }
        if let Some(backdrop) = Backdrop::ALL.into_iter().find(|&backdrop| Self::swatch_rect(area, backdrop).contains(x, y)) {
            return Some(Part::Colour(backdrop));
        }
        Self::put_back_rect(area).contains(x, y).then_some(Part::PutBack)
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let content = place.area();
        switch::paint(painter, &SWITCHES, content, place.settings(), |switch| place.touch(Part::Switch(switch)));
        let first = Self::swatch_rect(content, Backdrop::ALL[0]);
        painter.text(content.x, first.y - 26, tr("Colour of the desktop"), theme::TEXT);
        for backdrop in Backdrop::ALL {
            let area = Self::swatch_rect(content, backdrop);
            let chosen = backdrop == place.settings().backdrop;
            painter.panel(area, theme::RADIUS_CONTROL, theme::backdrop(backdrop), theme::BORDER);
            if chosen {
                painter.stroke(area.inset(-2), theme::RADIUS_CONTROL + 2, theme::ACCENT_MARK);
                painter.stroke(area.inset(-3), theme::RADIUS_CONTROL + 3, theme::ACCENT_MARK);
                painter.icon_centred(Icon::Check, icons::SMALL, area, theme::ACCENT_MARK);
            } else if place.is_over(Part::Colour(backdrop)) {
                painter.stroke(area.inset(-2), theme::RADIUS_CONTROL + 2, theme::BORDER);
            }
            let name = name_of(backdrop);
            let color = if chosen { theme::TEXT } else { theme::TEXT_MUTED };
            painter.text(area.x + (area.w - font::text_width(name)) / 2, area.bottom() + 8, name, color);
        }
        if place.keyboard_on() == Some(Part::Colours) {
            let row = Rect::new(
                first.x - 8,
                first.y - 8,
                Backdrop::ALL.len() as i32 * (SWATCH.0 + SWATCH_GAP) - SWATCH_GAP + 16,
                SWATCH.1 + 16 + 8 + CELL_H as i32,
            );
            painter.stroke(row, theme::RADIUS_CONTROL + 2, theme::ACCENT_MARK);
        }

        // The icons of a new desktop, for where they are gone.
        let button = Self::put_back_rect(content);
        let said = if self.said.is_empty() { tr(PUT_BACK_HINT) } else { self.said.as_str() };
        let muted = theme::TEXT_MUTED;
        painter.text_fitted(content.x, button.y - 12 - CELL_H as i32, said, content.w, muted, font::Weight::Regular);
        widgets::button(painter, button, tr(PUT_BACK), Look::Plain, place.touch(Part::PutBack));
    }

    fn told(&self, place: &Place<'_>) -> String {
        format!(
            "Desktop: icons {}, colour {}, keyboard on {}",
            yes_no(place.settings().desktop_icons),
            place.settings().backdrop.name(),
            place.keyboard_told()
        )
    }

    fn is_button(&self, part: Part) -> bool {
        part == Part::PutBack
    }

    fn act(&mut self, place: &mut Place<'_>, part: Part) {
        match part {
            Part::Switch(switch) => switch::flip(switch, self, place),
            Part::PutBack => self.put_back(place),
            Part::Colours | Part::Colour(_) => {}
        }
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        match (part, key.key) {
            (Part::Colours, Key::Left | Key::Right) => {
                let all = Backdrop::ALL;
                let at = all.iter().position(|other| *other == place.settings().backdrop).unwrap_or(0);
                let next = if key.key == Key::Right { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) };
                place.change(self, |settings| settings.backdrop = all[next]);
            }
            _ if activates(&key) => self.act(place, part),
            _ => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        match part {
            Part::Colour(backdrop) => {
                place.focus_on(Part::Colours);
                place.change(self, |settings| settings.backdrop = backdrop);
            }
            Part::Switch(switch) => {
                place.focus_on(part);
                switch::flip(switch, self, place);
            }
            Part::Colours | Part::PutBack => place.focus_on(part),
        }
    }
}
