//! The last page: what was chosen, and the button that begins.

use alloc::string::String;
use alloc::vec::Vec;

use choices::{languages, looks, store, zones};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::{CELL_W, Weight};
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::registry::first_start;
use duffos_sdk::registry::system::layout_title;
use duffos_sdk::{registry, users};

use crate::guide::{Guide, stored_network};
use crate::page::{Page, Press, Way};
use crate::view;

/// Height of a line of what was chosen, and the room between a name and its value.
const LINE: i32 = 24;
const GAP: i32 = 24;

pub struct Ready {
    area: Rect,
    /// What there is to say of each thing that was asked.
    lines: Vec<(&'static str, String)>,
    /// It could not be written down that everything was asked, and the user knows it.
    was_told: bool,
}

impl Ready {
    pub fn new() -> Self {
        Self { area: Rect::new(0, 0, 0, 0), lines: Vec::new(), was_told: false }
    }
}

/// How things are now, a name and a value each. The names are those of the pages of
/// Settings, where all of it can be changed.
fn lines() -> Vec<(&'static str, String)> {
    let (settings, network) = (store::settings(), stored_network());
    let language = languages::all().into_iter().find(|offered| offered.language == settings.language);
    let user = users::signed_in().map(|user| user.name).unwrap_or_else(|| String::from(tr("without accounts")));
    Vec::from([
        (tr("Language"), language.map_or_else(String::new, |offered| String::from(offered.name()))),
        (tr("Keyboard"), String::from(tr(layout_title(settings.keyboard.layout)))),
        (tr("Time zone"), zones::name(network.zone)),
        (tr("User"), user),
        (tr("Computer"), network.computer_name),
        (tr("Theme"), String::from(looks::theme_name(settings.theme))),
    ])
}

impl Page for Ready {
    fn name(&self) -> &'static str {
        "ready"
    }

    fn heading(&self) -> &'static str {
        tr("DuffOS is ready.")
    }

    fn about(&self) -> &'static str {
        tr("Everything can be changed in Settings at any time.")
    }

    fn enter(&mut self, _: &mut Guide) {
        self.lines = lines();
        self.was_told = false;
    }

    fn stops(&self) -> usize {
        0
    }

    fn stop_told(&self, _: usize) -> &'static str {
        "nothing"
    }

    fn arrange(&mut self, area: Rect, _: Option<usize>) {
        self.area = area;
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, _: &Guide, _: Option<(i32, i32)>, _: Option<usize>) {
        let longest = self.lines.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0);
        let x = self.area.x + (longest * CELL_W) as i32 + GAP;
        for (index, (name, value)) in self.lines.iter().enumerate() {
            let y = self.area.y + index as i32 * LINE;
            painter.text(self.area.x, y, name, theme::TEXT_MUTED);
            painter.text_fitted(x, y, value, self.area.right() - x, theme::TEXT, Weight::Regular);
        }
        let below = self.area.y + self.lines.len() as i32 * LINE + 8;
        let area = Rect::new(self.area.x, below, self.area.w, view::LINE);
        view::paragraph(painter, area, tr("The Menu at the lower left has all programs."), theme::TEXT_MUTED);
    }

    fn key(&mut self, _: &mut Guide, _: usize, _: &KeyEvent) -> bool {
        false
    }

    fn press(&mut self, _: &mut Guide, _: Press) -> Option<usize> {
        None
    }

    /// *Start* takes the key away for which the system opens the guide.
    fn keep(&mut self, guide: &mut Guide, way: Way) -> bool {
        // Told once it is known, and nobody is held up here for it.
        if way != Way::Next || self.was_told || !guide.can_answer {
            return true;
        }
        match registry::remove(first_start::KEY) {
            Ok(_) => true,
            Err(error) => {
                guide.say(tf!("It could not be written down, so the next start asks again: {error}.", error = shown(&error)));
                self.was_told = true;
                false
            }
        }
    }

    fn told(&self, _: &Guide) -> String {
        let values: Vec<&str> = self.lines.iter().map(|(_, value)| value.as_str()).collect();
        values.join(" | ")
    }
}
