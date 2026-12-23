//! The page "Appearance" of Settings: light or dark, and the colour that
//! stands out.
//!
//! What there is to choose from is shown as it looks: a small window in either
//! theme, with the accent in use, and a disc of every accent. A click puts it
//! to use everywhere, in this window as well.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, CELL_H};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::lang::{t, tf, tr};
use duffos_sdk::registry::system::{Accent, Settings, Theme};

use crate::page::{self, Press};

/// The picture of the page: a disc that is dark at one side.
const ICON: &str = "tint disc 32 32 24, -block 6 6 26 52 0, ring 32 32 25 5";
/// Size of the small window that shows a theme.
const SAMPLE: (i32, i32) = (132, 78);
const SAMPLE_GAP: i32 = 22;
/// Room for the heading of a group, with what is below it.
const HEADING: i32 = 28;
/// Side of the disc of an accent, and the room between two.
const DISC: i32 = 32;
const DISC_GAP: i32 = 14;
/// Where the group of the accents begins, below the names of the themes.
const ACCENTS_TOP: i32 = HEADING + SAMPLE.1 + 8 + CELL_H as i32 + 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The two themes.
    Themes,
    /// One of them, under the pointer.
    Theme(Theme),
    /// The row of accents.
    Accents,
    /// One of them, under the pointer.
    Accent(Accent),
}

type Place<'a> = page::Place<'a, Part>;

pub struct Appearance;

/// What a theme is called, in the language in use.
fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Light => tr("Light"),
        Theme::Dark => tr("Dark"),
    }
}

/// What an accent is called, in the language in use.
fn accent_name(accent: Accent) -> &'static str {
    match accent {
        Accent::Blue => tr("Blue"),
        Accent::Teal => tr("Teal"),
        Accent::Green => tr("Green"),
        Accent::Violet => tr("Violet"),
        Accent::Rose => tr("Rose"),
        Accent::Amber => tr("Amber"),
        Accent::Graphite => tr("Graphite"),
    }
}

fn sample_rect(area: Rect, theme: Theme) -> Rect {
    let index = Theme::ALL.iter().position(|other| *other == theme).unwrap_or(0) as i32;
    Rect::new(area.x + index * (SAMPLE.0 + SAMPLE_GAP), area.y + HEADING, SAMPLE.0, SAMPLE.1)
}

fn disc_rect(area: Rect, accent: Accent) -> Rect {
    let index = accent.place() as i32;
    Rect::new(area.x + index * (DISC + DISC_GAP), area.y + ACCENTS_TOP + HEADING, DISC, DISC)
}

/// Paints a desktop with a window on it, in a theme that need not be in use.
fn paint_sample(painter: &mut Painter<'_, '_>, area: Rect, theme: Theme, settings: &Settings) {
    let of = |color| theme::shown_in(color, theme, settings.accent);
    painter.panel(area, theme::RADIUS_CONTROL, of(theme::backdrop(settings.backdrop)), theme::BORDER);

    let window = Rect::new(area.x + 14, area.y + 10, area.w - 28, area.h - 18);
    painter.panel(window, 4, of(theme::SURFACE), of(theme::BORDER));
    painter.fill(Rect::new(window.x + 1, window.y + 4, window.w - 2, 8), of(theme::CHROME));
    painter.round(Rect::new(window.x + 6, window.y + 6, 26, 4), 2, of(theme::TEXT));

    // Three lines of a list, the middle one selected, and a button.
    let row = |index: i32| Rect::new(window.x + 6, window.y + 17 + index * 9, window.w - 12, 8);
    painter.round(row(1), 2, of(theme::SELECTION));
    for (index, width, color) in [(0, 46, theme::TEXT), (1, 58, theme::TEXT), (2, 38, theme::TEXT_MUTED)] {
        let line = row(index);
        painter.round(Rect::new(line.x + 4, line.y + 3, width, 3), 1, of(color));
    }
    painter.round(Rect::new(window.right() - 32, window.bottom() - 13, 26, 8), 2, of(theme::ACCENT));
}

/// Paints the line around what is chosen, or around what the pointer is over.
fn paint_ring(painter: &mut Painter<'_, '_>, area: Rect, radius: i32, chosen: bool, over: bool) {
    if chosen {
        painter.stroke(area.inset(-2), radius + 2, theme::ACCENT_MARK);
        painter.stroke(area.inset(-3), radius + 3, theme::ACCENT_MARK);
    } else if over {
        painter.stroke(area.inset(-2), radius + 2, theme::BORDER);
    }
}

/// The one after or before another in a row, which ends at its ends.
fn beside<T: Copy + PartialEq>(all: &[T], now: T, forward: bool) -> T {
    let at = all.iter().position(|other| *other == now).unwrap_or(0);
    all[if forward { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) }]
}

impl page::Page for Appearance {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        Appearance
    }

    fn title(&self) -> &'static str {
        t!("Appearance")
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Pictures)
    }

    fn about(&self) -> &'static str {
        t!("How the windows and the desktop look.")
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        [Part::Themes, Part::Accents].to_vec()
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let area = place.area();
        let theme = Theme::ALL.into_iter().find(|&theme| sample_rect(area, theme).contains(x, y));
        let accent = || Accent::ALL.into_iter().find(|&accent| disc_rect(area, accent).contains(x, y));
        theme.map(Part::Theme).or_else(|| accent().map(Part::Accent))
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let area = place.area();
        let settings = place.settings();
        painter.text(area.x, area.y, tr("Theme"), theme::TEXT);
        for theme in Theme::ALL {
            let sample = sample_rect(area, theme);
            let chosen = theme == settings.theme;
            paint_sample(painter, sample, theme, settings);
            paint_ring(painter, sample, theme::RADIUS_CONTROL, chosen, place.is_over(Part::Theme(theme)));
            let name = theme_name(theme);
            let color = if chosen { theme::TEXT } else { theme::TEXT_MUTED };
            painter.text(sample.x + (sample.w - font::text_width(name)) / 2, sample.bottom() + 8, name, color);
        }

        // The name of the accent the pointer is over, or of the one in use.
        let pointed = place.over(|part| match part {
            Part::Accent(accent) => Some(accent),
            _ => None,
        });
        let words = tf!("Accent: {name}", name = accent_name(pointed.unwrap_or(settings.accent)));
        painter.text(area.x, area.y + ACCENTS_TOP, &words, theme::TEXT);
        for accent in Accent::ALL {
            let disc = disc_rect(area, accent);
            let chosen = accent == settings.accent;
            painter.round(disc, DISC / 2, theme::shown_in(theme::ACCENT, settings.theme, accent));
            paint_ring(painter, disc, DISC / 2, chosen, pointed == Some(accent));
            if chosen {
                painter.icon_centred(Icon::Check, icons::SMALL, disc, theme::ON_ACCENT);
            }
        }

        // The line around the group that has the keyboard.
        let group = match place.keyboard_on() {
            Some(Part::Themes) => {
                let (first, last) = (sample_rect(area, Theme::Light), sample_rect(area, Theme::Dark));
                Rect::new(first.x, first.y, last.right() - first.x, first.h + 8 + CELL_H as i32)
            }
            Some(Part::Accents) => {
                let (first, last) = (disc_rect(area, Accent::Blue), disc_rect(area, Accent::Graphite));
                Rect::new(first.x, first.y, last.right() - first.x, first.h)
            }
            _ => return,
        };
        painter.stroke(group.inset(-7), theme::RADIUS_CONTROL + 2, theme::ACCENT_MARK);
    }

    fn told(&self, place: &Place<'_>) -> String {
        let Settings { theme, accent, .. } = place.settings();
        format!("Appearance: theme {}, accent {}, keyboard on {}", theme.name(), accent.name(), place.keyboard_told())
    }

    fn key(&mut self, place: &mut Place<'_>, part: Part, key: KeyEvent) {
        let forward = match key.key {
            Key::Right | Key::Down => true,
            Key::Left | Key::Up => false,
            _ => return,
        };
        let Settings { theme, accent, .. } = *place.settings();
        match part {
            Part::Themes => place.change(self, |settings| settings.theme = beside(&Theme::ALL, theme, forward)),
            Part::Accents => place.change(self, |settings| settings.accent = beside(&Accent::ALL, accent, forward)),
            Part::Theme(_) | Part::Accent(_) => {}
        }
    }

    fn press(&mut self, place: &mut Place<'_>, part: Part, _: Press) {
        match part {
            Part::Theme(theme) => {
                place.focus_on(Part::Themes);
                place.change(self, |settings| settings.theme = theme);
            }
            Part::Accent(accent) => {
                place.focus_on(Part::Accents);
                place.change(self, |settings| settings.accent = accent);
            }
            Part::Themes | Part::Accents => {}
        }
    }
}
