//! What the mouse does in the window.

use alloc::string::String;
use alloc::vec::Vec;
use core::mem;
use core::ops::Range;

use duffos_sdk::clipboard::MAX_TEXT_BYTES;
use duffos_sdk::drag::{self, Carried};
use duffos_sdk::files as fs;
use duffos_sdk::gui::window::{Cursor, MouseButton};
use duffos_sdk::lang::{t, tr};
use duffos_sdk::test_line;

use super::document::Letter;
use super::{COPY, Focus, Held, STEP, Spotted, Viewer};

/// What is marked goes over so many pages at most.
const MOST_MARKED: usize = 64;
/// What is said to whoever wants more.
const TOO_MANY: &str = t!("No more than 64 pages can be marked at once.");

/// Whether both can be marked together with all that is between them.
fn goes_with(from: Letter, to: Letter) -> bool {
    to.0.abs_diff(from.0) < MOST_MARKED
}

impl Viewer {
    pub fn mouse_down(&mut self, x: i32, y: i32, button: MouseButton, clicks: u8, extends: bool) {
        self.pointer = (x, y);
        let spotted = self.spotted_at(x, y);
        self.stale |= self.message.take().is_some();
        if button == MouseButton::Right {
            return match spotted {
                Spotted::Pages => self.window.popup_menu(x, y, self.menu()),
                Spotted::PageField => self.window.popup_menu(x, y, self.page_field.menu_items()),
                Spotted::FindField => {
                    if let Some(find) = &self.find {
                        self.window.popup_menu(x, y, find.field.menu_items());
                    }
                }
                _ => {}
            };
        }
        if button != MouseButton::Left {
            return;
        }
        self.stale = true;
        self.hover = spotted;
        match spotted {
            Spotted::Button(command) => self.held = Held::Button(command),
            Spotted::PageField => {
                self.held = Held::Field;
                if self.focus == Focus::PageField {
                    self.page_field.press(x, clicks, extends);
                } else {
                    // The first click marks the number, so that another one can be typed.
                    self.set_focus(Focus::PageField);
                }
            }
            Spotted::FindField => {
                self.held = Held::Field;
                self.set_focus(Focus::Find);
                if let Some(find) = &mut self.find {
                    find.field.press(x, clicks, extends);
                }
            }
            Spotted::Heading(line) => {
                self.set_focus(Focus::Side);
                self.go_to_heading(line);
            }
            Spotted::Down => {
                self.held = Held::Down;
                let top = self.down.press(x, y);
                self.scroll_to(None, top);
            }
            Spotted::Across => {
                self.held = Held::Across;
                let left = self.across.press(x, y);
                self.scroll_to(left, None);
            }
            Spotted::Side => {
                self.held = Held::Side;
                self.first = self.side.press(x, y).unwrap_or(self.first);
            }
            Spotted::Pages => self.press_page(clicks, extends),
            Spotted::Nothing => {}
        }
    }

    /// The mouse button went down on the pages: on a link, on text, or on none.
    pub fn press_page(&mut self, clicks: u8, extends: bool) {
        let room = self.areas.room;
        self.set_focus(Focus::Pages);
        self.pressed = self.link.clone();
        let Some(document) = &mut self.document else { return };
        let Some(letter) = document.letter_at(self.pointer, room) else {
            self.held = Held::Moving(self.pointer.0, self.pointer.1);
            return;
        };
        self.held = Held::Marking;
        let text = &document.texts[&letter.0].0;
        let on_page = |range: Range<usize>| Some(((letter.0, range.start), (letter.0, range.end)));
        document.marked = match (clicks, document.marked) {
            (2, _) => on_page(text.word(letter.1)),
            (3.., _) => on_page(text.line(letter.1)),
            (_, Some((from, to))) if extends => Some((from, if goes_with(from, letter) { letter } else { to })),
            _ => Some((letter, letter)),
        };
        if document.marked.is_some_and(|(from, _)| !goes_with(from, letter)) {
            self.message = Some(String::from(tr(TOO_MANY)));
        }
        if clicks > 1 {
            // Moving the pointer a little does not take the word away again.
            self.held = Held::Nothing;
            self.tell_marked();
        }
        // The text of the pages in between is needed as well.
        self.order();
    }

    pub fn scroll_to(&mut self, left: Option<usize>, top: Option<usize>) {
        if let Some(document) = &mut self.document
            && (left.is_some() || top.is_some())
        {
            document.left = left.map_or(document.left, |left| left as i32);
            document.top = top.map_or(document.top, |top| top as i64);
            self.scrolled();
        }
    }

    pub fn mouse_move(&mut self, x: i32, y: i32) {
        self.pointer = (x, y);
        match self.held {
            Held::Down => {
                let top = self.down.drag(x, y);
                return self.scroll_to(None, top);
            }
            Held::Across => {
                let left = self.across.drag(x, y);
                return self.scroll_to(left, None);
            }
            Held::Side => {
                if let Some(first) = self.side.drag(x, y) {
                    (self.first, self.stale) = (first, true);
                }
                return;
            }
            Held::Moving(from_x, from_y) => {
                self.held = Held::Moving(x, y);
                return self.move_by(from_x - x, from_y - y);
            }
            Held::Marking => return self.mark_to_pointer(),
            Held::Field => {
                self.stale = true;
                match (self.focus, &mut self.find) {
                    (Focus::Find, Some(find)) => find.field.drag(x),
                    _ => self.page_field.drag(x),
                }
                return;
            }
            Held::Button(_) | Held::Nothing => {}
        }
        let hover = self.spotted_at(x, y);
        self.stale |= hover != self.hover;
        self.hover = hover;
        self.look_at_link();
    }

    /// Something was marked: one line for the tests.
    fn tell_marked(&self) {
        if let Some(document) = &self.document
            && self.can(COPY)
        {
            test_line!("pdf", "marked \"{}\"", document.marked_text(MAX_TEXT_BYTES).replace('\n', "|"));
        }
    }

    /// Marks the text up to where the pointer is.
    pub fn mark_to_pointer(&mut self) {
        let room = self.areas.room;
        let Some(document) = &mut self.document else { return };
        let Some((from, before)) = document.marked else { return };
        let Some(to) = document.letter_at(self.pointer, room) else { return };
        if !goes_with(from, to) {
            self.stale |= self.message.is_none();
            self.message = Some(String::from(tr(TOO_MANY)));
        } else if to != before {
            document.marked = Some((from, to));
            // The link was only where it was begun.
            self.pressed = None;
            self.stale = true;
            self.order();
        }
    }

    /// Finds out which link is under the pointer, and which form that has.
    pub fn look_at_link(&mut self) {
        let room = self.areas.room;
        let (x, y) = self.pointer;
        let is_over = self.hover == Spotted::Pages && room.contains(x, y);
        let document = self.document.as_ref().filter(|_| is_over);
        let link = document.and_then(|document| document.link_at((x, y), room)).cloned();
        self.stale |= link != self.link;
        let is_text = document.is_some_and(|document| {
            document.at((x, y), room).is_some_and(|(page, x, y)| document.texts.get(&page).is_some_and(|(text, _)| text.is_at(x, y)))
        });
        let is_field = matches!(self.hover, Spotted::PageField | Spotted::FindField);
        self.window.set_cursor(if is_field || is_text && link.is_none() { Cursor::Text } else { Cursor::Arrow });
        self.link = link;
    }

    pub fn mouse_up(&mut self, x: i32, y: i32) {
        self.stale = true;
        self.down.release();
        self.across.release();
        self.side.release();
        self.page_field.release();
        if let Some(find) = &mut self.find {
            find.field.release();
        }
        let held = mem::replace(&mut self.held, Held::Nothing);
        let pressed = self.pressed.take();
        self.hover = self.spotted_at(x, y);
        match held {
            Held::Button(command) if self.hover == Spotted::Button(command) => self.command(command),
            Held::Marking | Held::Moving(..) if pressed.is_some() && pressed == self.link => {
                if let Some(document) = &mut self.document {
                    document.marked = None;
                }
                if let Some(way) = pressed {
                    self.follow(way);
                }
            }
            Held::Marking => self.tell_marked(),
            _ => {}
        }
    }

    pub fn wheel(&mut self, x: i32, y: i32, delta: i32) {
        if self.areas.side.contains(x, y) {
            let count = self.document.as_ref().and_then(|document| document.outline.as_ref()).map_or(0, Vec::len);
            let last = count.saturating_sub(self.lines()) as i32;
            self.first = (self.first as i32 + 3 * delta).clamp(0, last) as usize;
            self.stale = true;
        } else {
            self.move_by(0, delta.saturating_mul(STEP));
        }
    }

    /// The file that is carried over the window: one thing, and not a folder.
    pub fn carried() -> Option<String> {
        match drag::carried()? {
            Carried::Files(paths) if paths.len() == 1 => {
                paths.into_iter().next().filter(|one| fs::metadata(one).is_ok_and(|found| !found.is_dir))
            }
            _ => None,
        }
    }
}
