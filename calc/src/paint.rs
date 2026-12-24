//! What the window of the Calculator looks like.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_calc::Angle;
use duffos_calc::pad::{self, Key as Press, Memory, Mode, Shown, Value};
use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::color::Color;
use duffos_sdk::gui::font::{self, CELL_H, CELL_W, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Look, Touch};
use duffos_sdk::lang::tr;

use super::{ANGLES, BAR, BASE_ROW, BASES, Calculator, GAP, MARGIN, MEMORY, MEMORY_KEYS, MemoryKey, Part};

/// Width of a character.
const CELL: i32 = CELL_W as i32;
/// Heights a result can have, the largest first. The font is made for them, and
/// the last one is that of all other text.
const RESULT_HEIGHTS: [usize; 4] = [32, 24, 20, CELL_H];

/// Characters of half a binary number: 32 digits in groups of four.
const HALF_BINARY: usize = 32 + 7;

/// Text that ends at `right`, cut to a width with dots at its end.
fn text_to(painter: &mut Painter<'_, '_>, right: i32, y: i32, text: &str, width: i32, color: Color, weight: Weight) {
    let shown = font::text_width(text).min(width);
    painter.text_fitted(right - shown, y, text, shown, color, weight);
}

impl Calculator {
    fn touch(&self, part: Part) -> Touch {
        Touch::new(self.hover == part, self.pressed == part)
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        if self.shows_list() {
            self.paint_list(&mut painter);
        }
        let line = self.field.text();
        let shown = self.pad.shown(&line);
        for (part, rect) in self.parts() {
            match part {
                Part::Mode => self.paint_mode(&mut painter, rect),
                Part::Angle => {
                    let label = ANGLES.iter().find(|(angle, ..)| *angle == self.pad.angle()).map_or("", |(_, _, label, _)| label);
                    widgets::button(&mut painter, rect, label, Look::Quiet, self.touch(part));
                }
                Part::List => widgets::icon_button(&mut painter, rect, Icon::History, self.touch(part)),
                Part::Term => self.field.paint(&mut painter),
                Part::Result => self.paint_result(&mut painter, rect, line.is_empty(), shown),
                Part::Base(index) => self.paint_base(&mut painter, rect, index, shown),
                Part::Memory(index) => {
                    let (label, key) = MEMORY_KEYS[index];
                    let usable = match key {
                        MemoryKey::Recall | MemoryKey::Change(Memory::Clear) => self.pad.held().is_some(),
                        MemoryKey::Change(_) => matches!(shown, Shown::Preview(_) | Shown::Result(_)),
                    };
                    widgets::button(&mut painter, rect, label, Look::Quiet, self.touch(part).disabled(!usable));
                }
                Part::Key(row, column) => {
                    let key = &pad::layout(self.pad.mode())[row][column];
                    self.paint_key(&mut painter, rect, key, self.touch(part).disabled(!self.pad.is_usable(key.1)));
                }
                Part::Forget => {
                    let touch = self.touch(part).disabled(self.pad.terms().next().is_none());
                    widgets::button(&mut painter, rect, tr("Clear"), Look::Quiet, touch);
                }
                Part::Earlier(row) => self.paint_earlier(&mut painter, rect, row),
                Part::Scroll => self.scroll.paint(&mut painter, self.hover == part),
                Part::Nothing => {}
            }
        }
        self.paint_memory(&mut painter);
    }

    /// The button that says which calculator it is, with an arrow: it opens a
    /// menu.
    fn paint_mode(&self, painter: &mut Painter<'_, '_>, rect: Rect) {
        widgets::button(painter, rect, "", Look::Quiet, self.touch(Part::Mode));
        let x = painter.bold(rect.x + 8, text_y(rect), self.mode_label(), theme::TEXT);
        let side = icons::SMALL as i32;
        painter.icon(Icon::ChevronDown, icons::SMALL, x + 6, rect.y + (rect.h - side) / 2, theme::TEXT_MUTED);
    }

    /// The result, as large as it fits; faint while the term is being typed, and
    /// what is wrong in its place.
    fn paint_result(&self, painter: &mut Painter<'_, '_>, rect: Rect, is_empty: bool, shown: Shown) {
        let (text, color) = match shown {
            Shown::Nothing if is_empty => (String::from("0"), theme::TEXT_FAINT),
            Shown::Nothing => return,
            Shown::Preview(value) => (self.pad.written(value), theme::TEXT_MUTED),
            Shown::Result(value) => (self.pad.written(value), theme::TEXT),
            Shown::Error(error) => {
                text_to(painter, rect.right(), text_y(rect), tr(error.what.text()), rect.w, theme::DANGER, Weight::Regular);
                return;
            }
        };
        let count = text.chars().count() as i32;
        let fits = |height: &&usize| count * (**height as i32 / 2) <= rect.w;
        if let Some(&height) = RESULT_HEIGHTS.iter().find(fits) {
            let y = rect.y + (rect.h - height as i32) / 2;
            painter.tall_text(rect.right() - count * (height as i32 / 2), y, &text, height, color);
            return;
        }
        // A binary number: what does not fit on the line stands above it.
        let columns = (rect.w / CELL) as usize;
        let (upper, lower) = text.split_at(text.len().saturating_sub(columns));
        let y = rect.y + (rect.h - 2 * BASE_ROW) / 2;
        text_to(painter, rect.right(), y, upper, rect.w, color, Weight::Regular);
        text_to(painter, rect.right(), y + BASE_ROW, lower, rect.w, color, Weight::Regular);
    }

    /// The value in one of the four bases. The one that is typed in stands out.
    fn paint_base(&self, painter: &mut Painter<'_, '_>, rect: Rect, index: usize, shown: Shown) {
        let (base, _, label, _) = BASES[index];
        let part = Part::Base(index);
        if self.hover == part {
            let fill = if self.pressed == part { theme::PRESSED } else { theme::HOVER };
            painter.round(Rect::new(rect.x - 4, rect.y, rect.w + 8, rect.h), theme::RADIUS_CONTROL, fill);
        }
        let y = rect.y + 1;
        if base == self.pad.base() {
            painter.bold(rect.x, y, label, theme::ACCENT_MARK);
        } else {
            painter.text(rect.x, y, label, theme::TEXT_MUTED);
        }
        let (Shown::Preview(Value::Whole(value)) | Shown::Result(Value::Whole(value))) = shown else { return };
        let digits = base.grouped(value);
        let color = if base == self.pad.base() { theme::TEXT } else { theme::TEXT_MUTED };
        // The other half of a binary number stands above the lower one.
        match digits.len().checked_sub(HALF_BINARY) {
            Some(rest) if rest > 0 => {
                text_to(painter, rect.right(), y, digits[..rest].trim_end(), rect.w, color, Weight::Regular);
                text_to(painter, rect.right(), y + BASE_ROW, &digits[rest..], rect.w, color, Weight::Regular);
            }
            _ => text_to(painter, rect.right(), y, &digits, rect.w, color, Weight::Regular),
        }
    }

    /// What the memory holds, behind its keys.
    fn paint_memory(&self, painter: &mut Painter<'_, '_>) {
        let last = Part::Memory(MEMORY_KEYS.len() - 1);
        let (Some((_, rect)), Some(value)) = (self.parts().into_iter().find(|(part, _)| *part == last), self.pad.held()) else {
            return;
        };
        let right = self.width() - MARGIN;
        let area = Rect::new(rect.right() + 8, rect.y, right - rect.right() - 8, MEMORY);
        text_to(painter, right, text_y(area), &self.pad.written(value), area.w, theme::TEXT_MUTED, Weight::Regular);
    }

    /// A key: the digits with a line around them, `=` in the accent, and the
    /// others on a ground of their own.
    fn paint_key(&self, painter: &mut Painter<'_, '_>, rect: Rect, key: &pad::Labelled, touch: Touch) {
        let look = match key.1 {
            Press::Digit(_) | Press::Point | Press::Negate => Look::Plain,
            Press::Equals => Look::Primary,
            _ => {
                painter.round(rect, theme::RADIUS_CONTROL, theme::CHROME);
                Look::Quiet
            }
        };
        if key.1 == Press::Back {
            widgets::icon_button(painter, rect, Icon::Backspace, touch);
        } else {
            widgets::button(painter, rect, &pad::label(key), look, touch);
        }
    }

    /// The terms before, the last one at the top.
    fn paint_list(&self, painter: &mut Painter<'_, '_>) {
        let list = self.list_rect();
        painter.fill(list, theme::CHROME);
        painter.fill(Rect::new(list.x, 0, 1, list.h), theme::DIVIDER);
        let bar = Rect::new(list.x, 0, list.w, BAR);
        painter.bold(list.x + MARGIN + GAP, text_y(bar), tr("History"), theme::TEXT);
        if self.pad.terms().next().is_none() {
            let columns = (list.w - 2 * (MARGIN + GAP)) / CELL;
            let lines: Vec<String> = widgets::wrap(tr("What you calculate is kept here."), columns as usize);
            for (index, line) in lines.iter().enumerate() {
                painter.text(list.x + MARGIN + GAP, BAR + 8 + index as i32 * 20, line, theme::TEXT_MUTED);
            }
        }
    }

    /// A term of the list, and its result below it.
    fn paint_earlier(&self, painter: &mut Painter<'_, '_>, rect: Rect, row: usize) {
        let Some(worked) = self.earlier(row) else { return };
        let part = Part::Earlier(row);
        if self.hover == part {
            let fill = if self.pressed == part { theme::PRESSED } else { theme::HOVER_CHROME };
            painter.round(rect.inset(2), theme::RADIUS_CONTROL, fill);
        }
        let (right, width) = (rect.right() - MARGIN, rect.w - 2 * MARGIN);
        // The result is another one in other angles, or in another base.
        let measure = match self.pad.mode() {
            Mode::Programmer => BASES.iter().find(|(base, ..)| *base == worked.base).map(|(_, _, label, _)| *label),
            _ if worked.angle != Angle::Degrees && worked.has_angles() => Some(ANGLES[1].2),
            _ => None,
        };
        let term = match measure {
            Some(measure) => alloc::format!("{measure}  {}", worked.term),
            None => worked.term.clone(),
        };
        text_to(painter, right, rect.y + 5, &term, width, theme::TEXT_MUTED, Weight::Regular);
        let result = alloc::format!("= {}", worked.result());
        text_to(painter, right, rect.y + 24, &result, width, theme::TEXT, Weight::Regular);
    }
}
