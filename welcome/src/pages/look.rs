//! The page about the look: light or dark, each as a small desktop to click on.

use alloc::string::String;

use choices::looks;
use choices::store;
use duffos_sdk::appearance;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{self, CELL_H};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::lang::tr;
use duffos_sdk::registry::system::Theme;

use crate::guide::Guide;
use crate::page::{Page, Press, beside};

/// Room around the small desktops for the line that marks one, and the line that says
/// that the keyboard is on them.
const MARGIN: i32 = 10;

pub struct Look {
    area: Rect,
    theme: Theme,
}

impl Look {
    pub fn new() -> Self {
        Self { area: Rect::new(0, 0, 0, 0), theme: Theme::Light }
    }

    fn sample(&self, theme: Theme) -> Rect {
        looks::sample_rect(self.area.x + MARGIN, self.area.y + MARGIN, theme)
    }

    fn at(&self, x: i32, y: i32) -> Option<Theme> {
        Theme::ALL.into_iter().find(|&theme| self.sample(theme).contains(x, y))
    }

    fn take(&mut self, guide: &mut Guide, theme: Theme) {
        if theme != self.theme {
            guide.change(|settings| settings.theme = theme);
            self.theme = store::settings().theme;
            // The window would hear of it as an event. It is to look that way at once.
            appearance::refresh();
        }
    }
}

impl Page for Look {
    fn name(&self) -> &'static str {
        "look"
    }

    fn heading(&self) -> &'static str {
        tr("Light or dark?")
    }

    fn about(&self) -> &'static str {
        tr("Settings has more colours.")
    }

    fn enter(&mut self, _: &mut Guide) {
        self.theme = store::settings().theme;
    }

    fn stops(&self) -> usize {
        1
    }

    fn stop_told(&self, _: usize) -> &'static str {
        "the themes"
    }

    fn arrange(&mut self, area: Rect, _: Option<usize>) {
        self.area = area;
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, _: &Guide, pointer: Option<(i32, i32)>, focus: Option<usize>) {
        let settings = store::settings();
        let over = pointer.and_then(|(x, y)| self.at(x, y));
        for theme in Theme::ALL {
            let sample = self.sample(theme);
            let is_chosen = theme == self.theme;
            looks::paint_sample(painter, sample, theme, &settings);
            looks::paint_ring(painter, sample, theme::RADIUS_CONTROL, is_chosen, over == Some(theme));
            let name = looks::theme_name(theme);
            let color = if is_chosen { theme::TEXT } else { theme::TEXT_MUTED };
            painter.text(sample.x + (sample.w - font::text_width(name)) / 2, sample.bottom() + 8, name, color);
        }
        if focus.is_some() {
            let (first, last) = (self.sample(Theme::Light), self.sample(Theme::Dark));
            let group = Rect::new(first.x, first.y, last.right() - first.x, first.h + 8 + CELL_H as i32);
            painter.stroke(group.inset(-7), theme::RADIUS_CONTROL + 2, theme::ACCENT_MARK);
        }
    }

    fn over(&self, x: i32, y: i32) -> Option<usize> {
        self.at(x, y).and_then(|theme| Theme::ALL.iter().position(|other| *other == theme))
    }

    fn key(&mut self, guide: &mut Guide, _: usize, key: &KeyEvent) -> bool {
        let forward = match key.key {
            Key::Right | Key::Down => true,
            Key::Left | Key::Up => false,
            _ => return false,
        };
        self.take(guide, beside(&Theme::ALL, self.theme, forward));
        true
    }

    fn press(&mut self, guide: &mut Guide, press: Press) -> Option<usize> {
        let theme = self.at(press.x, press.y)?;
        self.take(guide, theme);
        Some(0)
    }

    fn told(&self, _: &Guide) -> String {
        String::from(self.theme.name())
    }
}
