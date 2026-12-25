//! How the parts of the window look that no other program has: the heading, the marks of the
//! choices and the plan. A disk is drawn by [`drives::picture`]. Where things are and what a
//! click on them means is in `pages.rs` and `main.rs`.

use alloc::string::String;
use alloc::vec::Vec;

use drives::picture::{LINE, columns};
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font::CELL_H;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets;

/// Height of the picture of a disk.
pub const BAR: i32 = 26;
/// The narrowest piece in it.
pub const LEAST_PIECE: u32 = 6;

/// The mark before one of several things of which one is chosen.
pub fn round_mark(painter: &mut Painter<'_, '_>, x: i32, y: i32, chosen: bool, usable: bool) {
    let rect = Rect::new(x, y, 16, 16);
    if chosen {
        painter.panel(rect, 8, theme::ACCENT, theme::ACCENT);
        painter.round(rect.inset(5), 3, theme::ON_ACCENT);
    } else {
        painter.panel(rect, 8, theme::SURFACE, if usable { theme::TEXT_MUTED } else { theme::BORDER });
    }
}

/// A line of the plan, which is longer than the window as a rule.
pub struct PlanLine {
    pub text: String,
    /// It begins a sentence, and has a mark in front.
    pub begins: bool,
    /// It says what is lost.
    pub is_loss: bool,
}

/// Room for the marks before the sentences of a plan.
const MARK: i32 = 16;

/// Breaks the sentences of a plan into lines.
pub fn plan_lines(sentences: &[(String, bool)], width: i32) -> Vec<PlanLine> {
    let mut lines = Vec::new();
    for (sentence, is_loss) in sentences {
        for (row, text) in widgets::wrap(sentence, columns(width - MARK)).into_iter().enumerate() {
            lines.push(PlanLine { text, begins: row == 0, is_loss: *is_loss });
        }
    }
    lines
}

/// Draws those lines of a plan that are in view.
pub fn plan(painter: &mut Painter<'_, '_>, area: Rect, lines: &[PlanLine], top: usize) {
    let mut y = area.y;
    for line in lines.iter().skip(top).take((area.h / LINE).max(1) as usize) {
        if line.begins {
            let color = if line.is_loss { theme::DANGER } else { theme::TEXT_MUTED };
            painter.round(Rect::new(area.x + 3, y + CELL_H as i32 / 2 - 2, 5, 5), 2, color);
        }
        if line.is_loss {
            painter.bold(area.x + MARK, y, &line.text, theme::DANGER);
        } else {
            painter.text(area.x + MARK, y, &line.text, theme::TEXT);
        }
        y += LINE;
    }
}
