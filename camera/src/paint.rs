//! What the window of Camera looks like: the picture, and below it, not on it, a bar.

use alloc::string::String;

use duffos_sdk::Error;
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::{shown, tf, tr};
use duffos_uvc::Size;

use super::eye::Now;
use super::{AGAIN, Front, MENU, TAKE};

/// Width of a character, and height of a line of text.
const CELL: i32 = CELL_W as i32;
const LINE: i32 = 20;
/// Height of the bar.
const BAR: i32 = 56;
/// Blank space at the edges, and between two things.
const EDGE: i32 = 14;
const GAP: i32 = 6;
/// Width of a button with a sign on it.
const BUTTON: i32 = 34;
/// Longest line of words where the picture would be, in characters: a longer one is tiring to read.
const COLUMNS: i32 = 56;

/// Where everything is.
pub(super) struct Layout {
    /// The room for the picture.
    pub(super) room: Rect,
    bar: Rect,
    /// The two lines about the camera.
    words: Rect,
    pub(super) menu: Rect,
    take: Rect,
}

/// How large a picture is.
pub(super) fn size_words((width, height): Size) -> String {
    tf!("{width} x {height}", width = width, height = height)
}

impl Front {
    pub(super) fn layout(&self) -> Layout {
        let (width, height) = self.size;
        let bar = Rect::new(0, height - BAR, width, BAR);
        let y = bar.y + (BAR - theme::CONTROL_HEIGHT) / 2;
        let take = widgets::button_width(tr("Take a picture"));
        let take = Rect::new(width - EDGE - take, y, take, theme::CONTROL_HEIGHT);
        let menu = Rect::new(take.x - GAP - BUTTON, y, BUTTON, theme::CONTROL_HEIGHT);
        let words = Rect::new(EDGE, bar.y + (BAR - 2 * LINE) / 2, menu.x - 2 * EDGE, 2 * LINE);
        Layout { room: Rect::new(0, 0, width, bar.y.max(1)), bar, words, menu, take }
    }

    /// Whether the user can say that it is to be tried again: what is wrong does not go away by itself.
    pub(super) fn asks_again(&self) -> bool {
        matches!(self.seen.now, Now::NoPicture { .. } | Now::Refuses | Now::Wrong(_))
    }

    /// What is said where the picture would be, and whether something is wrong.
    fn words(&self) -> Option<(String, bool)> {
        let name = self.seen.camera.as_ref().map_or("", |camera| camera.name.as_str());
        Some(match &self.seen.now {
            Now::Unknown | Now::On if self.is_live() || self.is_soon() => return None,
            Now::Unknown => (tr("Looking for a camera...").into(), false),
            Now::On => (tf!("{name} is being switched on...", name = name), false),
            Now::Nothing(None) => (tr("No camera is connected. The picture comes by itself when you plug one in.").into(), false),
            Now::Nothing(Some(gone)) => {
                (tf!("{name} was pulled out. The picture comes back when you plug it in again.", name = gone), true)
            }
            Now::InUse(program) => {
                let program = duffos_sdk::lang::tr_name(program);
                let words = tf!("{name} is in use by {program}. The picture comes when that program lets go of it.", name = name, program = program);
                (words, true)
            }
            Now::NoPicture { damaged: true } => {
                (tf!("What {name} sends arrives damaged. Another cable or another USB port may help.", name = name), true)
            }
            Now::NoPicture { damaged: false } => {
                (tf!("{name} is on, but sends no picture. Is there a cover in front of it, or a switch?", name = name), true)
            }
            Now::Unreadable(forms) if forms.is_empty() => {
                (tf!("{name} does not say how it sends its pictures, so DuffOS cannot show them.", name = name), true)
            }
            Now::Unreadable(forms) => {
                let forms = forms.join(", ");
                (tf!("{name} sends its pictures only as {forms}, which DuffOS cannot read.", name = name, forms = forms), true)
            }
            Now::Refuses => (tf!("{name} does not answer as a camera does.", name = name), true),
            Now::Wrong(Error::NotAllowed) => (tf!("This program is not allowed to use {name}.", name = name), true),
            Now::Wrong(error) => (tf!("{name} could not be switched on: {why}.", name = name, why = shown(error)), true),
        })
    }

    /// The lines of what is said, and where the button below them is.
    fn paint_words(&self, painter: &mut Painter<'_, '_>, room: Rect) {
        let Some((words, is_bad)) = self.words() else { return };
        let mut y = Self::words_top(&words, room);
        let icon = if is_bad { Icon::Warning } else { Icon::Camera };
        let side = icons::HUGE as i32;
        painter.icon(icon, icons::HUGE, room.x + (room.w - side) / 2, y - side - 12, theme::TEXT_MUTED);
        for line in widgets::wrap(&words, Self::columns(room)) {
            painter.text(room.x + (room.w - font::text_width(&line)) / 2, y, &line, theme::TEXT);
            y += LINE;
        }
    }

    fn columns(room: Rect) -> usize {
        ((room.w - 2 * EDGE) / CELL).clamp(1, COLUMNS) as usize
    }

    /// Where the first line of what is said is: all of it is in the middle, the sign above it too.
    fn words_top(words: &str, room: Rect) -> i32 {
        let lines = widgets::wrap(words, Self::columns(room)).len() as i32;
        room.y + (room.h - lines * LINE + icons::HUGE as i32 + 12) / 2
    }

    /// The button that has it tried again, if there is one.
    fn again_button(&self) -> Option<Rect> {
        let (words, _) = self.words().filter(|_| self.asks_again())?;
        let room = self.layout().room;
        let lines = widgets::wrap(&words, Self::columns(room)).len() as i32;
        let width = widgets::button_width(tr("Try again"));
        let y = Self::words_top(&words, room) + lines * LINE + GAP;
        Some(Rect::new((room.w - width) / 2, y, width, theme::CONTROL_HEIGHT))
    }

    pub(super) fn button_at(&self, x: i32, y: i32) -> Option<u16> {
        let layout = self.layout();
        let buttons = [(TAKE, Some(layout.take)), (MENU, Some(layout.menu)), (AGAIN, self.again_button())];
        buttons.into_iter().find(|(_, rect)| rect.is_some_and(|rect| rect.contains(x, y))).map(|(command, _)| command)
    }

    // --- Drawing -------------------------------------------------------------------------

    fn touch(&self, command: u16) -> Touch {
        Touch::new(self.hover == Some(command), self.pressed == Some(command)).disabled(!self.can(command))
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_>) {
        let layout = self.layout();
        let painter = &mut Painter::new(canvas);
        painter.fill(layout.room, theme::CHROME);
        if self.is_live() {
            self.paint_picture(painter);
        } else {
            self.paint_words(painter, layout.room);
            if let Some(button) = self.again_button() {
                widgets::button(painter, button, tr("Try again"), Look::Plain, self.touch(AGAIN));
            }
        }
        self.paint_bar(painter, &layout);
    }

    pub(super) fn paint_picture(&self, painter: &mut Painter<'_, '_>) {
        painter.image(self.drawn_at.x, self.drawn_at.y, &self.drawn, self.drawn_at.w as usize);
    }

    fn paint_bar(&self, painter: &mut Painter<'_, '_>, layout: &Layout) {
        painter.fill(layout.bar, theme::CHROME_INACTIVE);
        painter.fill(Rect::new(0, layout.bar.y, layout.bar.w, 1), theme::DIVIDER);
        widgets::icon_button(painter, layout.menu, Icon::Gear, self.touch(MENU));
        widgets::button(painter, layout.take, tr("Take a picture"), Look::Primary, self.touch(TAKE));

        let words = layout.words;
        let (title, line, color) = self.lines();
        painter.text_fitted(words.x, words.y + 2, title, words.w, theme::TEXT, Weight::Bold);
        painter.text_fitted(words.x, words.y + LINE + 2, &line, words.w, color, Weight::Regular);
    }

    /// The two lines in the bar: the camera and how large its picture is, or what the button does that the
    /// pointer is over; and for a while what has become of a picture that was taken.
    fn lines(&self) -> (&str, String, Color) {
        if self.keeping.is_some() {
            return (tr("Saving the picture..."), String::new(), theme::TEXT_MUTED);
        }
        if let Some(message) = &self.message {
            let color = if message.is_bad { theme::DANGER } else { theme::TEXT };
            return (message.title, message.words.clone(), color);
        }
        let name = self.seen.camera.as_ref().map_or(tr("No camera"), |camera| camera.name.as_str());
        let muted = |words: String| (name, words, theme::TEXT_MUTED);
        match self.hover {
            Some(TAKE) if self.can(TAKE) => muted(tr("Take a picture (Space)").into()),
            Some(MENU) => muted(tr("Camera, size, mirror (F10)").into()),
            _ if !self.is_live() => muted(String::new()),
            _ if self.seen.is_torn => (name, tr("Many pictures arrive damaged").into(), theme::DANGER),
            _ => {
                let size = size_words(self.seen.size);
                muted(tf!("{size}, {count} a second", size = size, count = self.seen.a_second))
            }
        }
    }
}
