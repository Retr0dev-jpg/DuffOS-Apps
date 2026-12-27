//! The page about the computer: the name it has on the network.

use alloc::string::String;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::TextField;
use duffos_sdk::lang::{Plain, said, tf, tr};
use duffos_sdk::net::{DEFAULT_COMPUTER_NAME, MAX_COMPUTER_NAME, computer_name_of};
use duffos_sdk::registry::network;
use duffos_sdk::users;

use crate::guide::{Guide, stored_network};
use crate::page::{Page, Press, Way};
use crate::view;

/// Width of the field.
const WIDTH: i32 = 360;
const GAP: i32 = 12;

pub struct Computer {
    area: Rect,
    field: TextField,
    /// What was put into the field and is not the user's own word.
    proposed: String,
}

impl Computer {
    pub fn new() -> Self {
        Self { area: Rect::new(0, 0, 0, 0), field: TextField::new(""), proposed: String::new() }
    }
}

impl Page for Computer {
    fn name(&self) -> &'static str {
        "computer"
    }

    fn heading(&self) -> &'static str {
        tr("What is this computer called?")
    }

    fn about(&self) -> &'static str {
        tr("By this name it is found on the network.")
    }

    fn enter(&mut self, guide: &mut Guide) {
        // What the user has typed himself stays, wherever he has been in the meantime.
        if self.field.text() == self.proposed {
            let stored = stored_network().computer_name;
            // His account may have been made before the guide was put off, or the power failed.
            let user = users::signed_in().filter(|_| guide.can_answer && stored == DEFAULT_COMPUTER_NAME);
            self.proposed = user.and_then(|user| computer_name_of(&user.name)).unwrap_or(stored);
            self.field.set_text(&self.proposed);
        }
        self.field.select_all();
    }

    fn stops(&self) -> usize {
        1
    }

    fn stop_told(&self, _: usize) -> &'static str {
        "the name"
    }

    fn arrange(&mut self, area: Rect, focus: Option<usize>) {
        self.area = area;
        self.field.place(Rect::new(area.x, area.y, area.w.min(WIDTH), theme::CONTROL_HEIGHT));
        self.field.set_hint(tr("Name"));
        self.field.set_focused(focus.is_some());
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, _: &Guide, _: Option<(i32, i32)>, _: Option<usize>) {
        self.field.paint(painter);
        let area = Rect::new(self.area.x, self.field.rect().bottom() + GAP, self.area.w, self.area.h);
        view::paragraph(painter, area, tr("Letters, digits and - between them."), theme::TEXT_MUTED);
    }

    fn field(&mut self) -> Option<&mut TextField> {
        Some(&mut self.field)
    }

    fn key(&mut self, guide: &mut Guide, _: usize, key: &KeyEvent) -> bool {
        let types = !matches!(key.key, Key::Enter | Key::Up | Key::Down);
        if types {
            let before = self.field.text();
            let _ = self.field.key(key);
            if self.field.text() != before {
                guide.trouble = None;
            }
        }
        types
    }

    fn press(&mut self, _: &mut Guide, press: Press) -> Option<usize> {
        self.field.contains(press.x, press.y).then(|| {
            self.field.press(press.x, press.clicks, press.shift);
            0
        })
    }

    fn keep(&mut self, guide: &mut Guide, way: Way) -> bool {
        // A name that is being typed is not chosen yet.
        if way != Way::Next {
            return true;
        }
        let name = self.field.text();
        let name = name.trim();
        if name == stored_network().computer_name {
            return true;
        }
        if name.len() > MAX_COMPUTER_NAME {
            guide.say(tf!("A name has {most} letters at most.", most = MAX_COMPUTER_NAME));
            return false;
        }
        let Some(value) = network::name_value(name) else {
            guide.say(tr("A computer cannot be called that: only letters and digits, and - between them.").into());
            return false;
        };
        let is_done = guide.change_computer(&said!("Call this computer {name}", name = Plain(name)), value);
        if !is_done && guide.trouble.is_none() {
            // Nobody has allowed another name, so the page goes back to the one there is.
            self.proposed = stored_network().computer_name;
            self.field.set_text(&self.proposed);
        }
        is_done
    }

    fn told(&self, _: &Guide) -> String {
        self.field.text()
    }
}
