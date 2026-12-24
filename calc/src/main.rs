//! Calculator: a term is typed or put together with keys, and its result is
//! shown below it while it grows.
//!
//! There are three of them in one window. Standard has the keys of a pocket
//! calculator, Scientific adds functions, and Programmer has whole numbers of 64
//! bits, which it shows in four bases at once. The button at the upper left
//! changes between them. The button at the upper right opens the list of the
//! terms before, at the right.
//!
//! Everything can be done with the keyboard:
//!
//! ```text
//! Enter, =         work the term out            Esc         take it away
//! Up, Down         the terms before             Ctrl+C      copy the result
//! Alt+1, 2, 3      Standard, Scientific, Programmer
//! F3, F4           angles in degrees, in radians
//! F5, F6, F7, F8   hexadecimal, decimal, octal, binary
//! F9               turn the sign                Ctrl+H      the list of terms
//! Ctrl+M, R, L     store in the memory, recall it, clear it
//! Ctrl+P, Q        add to the memory, take away from it
//! F10, Shift+F10   the menu of the calculator, the menu of the term
//! ```
//!
//! What the numbers are and what the keys do is in the crate `duffos-calc`, with
//! its tests. This program has the text field, the window and the mouse;
//! `paint.rs` draws.

#![no_std]
#![no_main]

extern crate alloc;

mod paint;

use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::{format, vec};

use duffos_calc::Angle;
use duffos_calc::pad::{self, Key as Press, Memory, Mode, Pad, Put, Shown, Value, Worked};
use duffos_calc::programmer::Base;
use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::menu::MenuItem;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{MENU_PASTE, Scrollbar, TextField};
use duffos_sdk::gui::window::{Cursor, MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{t, tr};
use duffos_sdk::registry::{self, Value as Stored};
use duffos_sdk::{clipboard, env, println, test_line};

duffos_sdk::program! {
    main: main,
    id: "calc",
    name: "Calculator",
    version: env!("CARGO_PKG_VERSION"),
    window: "372x500",
    window_min: "372x400",
    icon: "calculator",
    about: "Calculates: for everyday, for science and for programmers.",
}

// --- Measures ----------------------------------------------------------------------

/// The least width of the calculator itself: the 32 digits of half a binary
/// number fit, in groups of four.
const LEAST_WIDTH: i32 = 372;
/// Width of the list of terms at its right.
const LIST_WIDTH: i32 = 236;
/// Blank space at the edges.
const MARGIN: i32 = 10;
/// Height of the bar at the top.
const BAR: i32 = 40;
/// Height of the result.
const RESULT: i32 = 40;
/// Height of the keys of the memory.
const MEMORY: i32 = 26;
/// Height of a number in one of the bases; a binary one takes two lines.
const BASE_ROW: i32 = 18;
/// Blank space between two keys.
const GAP: i32 = 4;
/// Height of a term in the list, with its result below it.
const TERM_ROW: i32 = 46;
/// Terms the wheel of the mouse goes by at a notch.
const WHEEL_TERMS: isize = 2;

// --- Where the settings are kept ----------------------------------------------------

const KEY_MODE: &str = "apps/calc/mode";
const KEY_ANGLE: &str = "apps/calc/angle";
const KEY_BASE: &str = "apps/calc/base";

/// The kinds of calculators: what they are called, here and in the registry.
const MODES: [(Mode, &str, &str); 3] = [
    (Mode::Standard, t!("Standard"), "standard"),
    (Mode::Scientific, t!("Scientific"), "scientific"),
    (Mode::Programmer, t!("Programmer"), "programmer"),
];
/// What angles are measured in: what it is called, here, on the button and in the
/// registry.
const ANGLES: [(Angle, &str, &str, &str); 2] = [
    (Angle::Degrees, t!("Degrees"), "DEG", "degrees"),
    (Angle::Radians, t!("Radians"), "RAD", "radians"),
];
/// The bases, in the order of [`Base::ALL`]: what they are called, here, in front
/// of a number and in the registry.
const BASES: [(Base, &str, &str, &str); 4] = [
    (Base::Hexadecimal, t!("Hexadecimal"), "HEX", "hexadecimal"),
    (Base::Decimal, t!("Decimal"), "DEC", "decimal"),
    (Base::Octal, t!("Octal"), "OCT", "octal"),
    (Base::Binary, t!("Binary"), "BIN", "binary"),
];
/// The keys of the memory.
const MEMORY_KEYS: [(&str, MemoryKey); 5] = [
    ("MC", MemoryKey::Change(Memory::Clear)),
    ("MR", MemoryKey::Recall),
    ("M+", MemoryKey::Change(Memory::Plus)),
    ("M\u{2013}", MemoryKey::Change(Memory::Minus)),
    ("MS", MemoryKey::Change(Memory::Store)),
];

/// What a key of the memory does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MemoryKey {
    Change(Memory),
    Recall,
}

// --- The items of the menus ------------------------------------------------------------

/// The first of the calculators; the others follow.
const MENU_MODE: u16 = 1;
const MENU_ANGLE: u16 = 10;
const MENU_BASE: u16 = 20;
const MENU_LIST: u16 = 30;
const MENU_COPY_RESULT: u16 = 31;
const MENU_BRING_BACK: u16 = 32;
const MENU_COPY_OTHER: u16 = 33;

/// Something in the window that the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Nothing,
    /// The button that says which calculator it is.
    Mode,
    /// The button that says what angles are measured in.
    Angle,
    /// The button of the list of terms.
    List,
    Term,
    Result,
    /// A number in one of the bases.
    Base(usize),
    Memory(usize),
    /// A key: its row and its place there.
    Key(usize, usize),
    /// The button that empties the list.
    Forget,
    /// A term of the list, counted from the top.
    Earlier(usize),
    Scroll,
}

struct Calculator {
    window: Rc<Window>,
    size: (i32, i32),
    pad: Pad,
    field: TextField,
    /// Whether the list of terms is to be shown, if there is room.
    wants_list: bool,
    scroll: Scrollbar,
    /// The first term of the list that shows, from the top.
    top: usize,
    /// The term a menu was opened on.
    asked: usize,
    focused: bool,
    /// Where the pointer is in the window, and what is below it.
    pointer: Option<(i32, i32)>,
    hover: Part,
    pressed: Part,
    /// The window shows something else than what is here.
    stale: bool,
    /// What the tests were told last.
    told: String,
}

impl Calculator {
    fn new(window: Rc<Window>) -> Self {
        let (width, height) = window.size();
        let mut pad = Pad::new();
        let stored = |key: &str| registry::read_text(key).unwrap_or_default();
        let (mode, angle, base) = (stored(KEY_MODE), stored(KEY_ANGLE), stored(KEY_BASE));
        // What is not there, or says nothing, leaves the first of each.
        let mode = MODES.iter().find(|(_, _, name)| *name == mode).unwrap_or(&MODES[0]);
        let angle = ANGLES.iter().find(|(.., name)| *name == angle).unwrap_or(&ANGLES[0]);
        let base = BASES.iter().find(|(.., name)| *name == base).unwrap_or(&BASES[1]);
        pad.set_mode(mode.0, "");
        pad.set_angle(angle.0);
        pad.set_base(base.0, "");
        Self {
            window,
            size: (width as i32, height as i32),
            pad,
            field: TextField::new(""),
            wants_list: false,
            scroll: Scrollbar::new(true),
            top: 0,
            asked: 0,
            focused: true,
            pointer: None,
            hover: Part::Nothing,
            pressed: Part::Nothing,
            stale: true,
            told: String::new(),
        }
    }

    // --- Where things are --------------------------------------------------------------

    fn shows_list(&self) -> bool {
        self.wants_list && self.size.0 >= LEAST_WIDTH + LIST_WIDTH
    }

    /// Width of the calculator, without the list.
    fn width(&self) -> i32 {
        self.size.0 - if self.shows_list() { LIST_WIDTH } else { 0 }
    }

    fn list_rect(&self) -> Rect {
        Rect::new(self.width(), 0, self.size.0 - self.width(), self.size.1)
    }

    /// The part of the list that the terms are in.
    fn terms_rect(&self) -> Rect {
        let list = self.list_rect();
        Rect::new(list.x + 1, BAR, list.w - 1, (list.h - BAR).max(TERM_ROW))
    }

    fn visible_terms(&self) -> usize {
        (self.terms_rect().h / TERM_ROW).max(1) as usize
    }

    fn mode_label(&self) -> &'static str {
        MODES.iter().find(|(mode, ..)| *mode == self.pad.mode()).map_or("", |(_, label, _)| tr(label))
    }

    /// Everything the pointer can be over, with its place.
    fn parts(&self) -> Vec<(Part, Rect)> {
        let width = self.width();
        let inner = width - 2 * MARGIN;
        let button_y = (BAR - theme::CONTROL_HEIGHT) / 2;
        let button = |x: i32, w: i32| Rect::new(x, button_y, w, theme::CONTROL_HEIGHT);
        let mode_width = font::text_width(self.mode_label()) + icons::SMALL as i32 + 22;
        let list_x = width - MARGIN - theme::CONTROL_HEIGHT;
        let mut parts = vec![
            (Part::Mode, button(MARGIN - 4, mode_width)),
            (Part::List, button(list_x, theme::CONTROL_HEIGHT)),
        ];
        if self.pad.mode() == Mode::Scientific {
            parts.push((Part::Angle, button(list_x - 4 - 44, 44)));
        }
        let mut y = BAR;
        parts.push((Part::Term, Rect::new(MARGIN, y, inner, theme::CONTROL_HEIGHT)));
        y += theme::CONTROL_HEIGHT + 2;
        parts.push((Part::Result, Rect::new(MARGIN, y, inner, RESULT)));
        y += RESULT + 2;
        if self.pad.mode() == Mode::Programmer {
            for (index, base) in Base::ALL.into_iter().enumerate() {
                let height = if base == Base::Binary { 2 * BASE_ROW } else { BASE_ROW };
                parts.push((Part::Base(index), Rect::new(MARGIN, y, inner, height)));
                y += height;
            }
        } else {
            // Behind them there is room for what the memory holds.
            let key = 44;
            for index in 0..MEMORY_KEYS.len() {
                parts.push((Part::Memory(index), Rect::new(MARGIN + index as i32 * key, y, key - GAP, MEMORY)));
            }
            y += MEMORY;
        }
        y += GAP;
        let rows = pad::layout(self.pad.mode());
        let height = (self.size.1 - MARGIN + GAP - y).max(0);
        // The lines between the keys, so that what a division leaves over is
        // spread among them.
        let columns = rows[0].len() as i32;
        let row_y = |row: i32| y + row * height / rows.len() as i32;
        let column_x = |column: i32| MARGIN + column * (inner + GAP) / columns;
        for (row, keys) in rows.iter().enumerate() {
            for column in 0..keys.len() {
                let end = if column + 1 == keys.len() { columns } else { column as i32 + 1 };
                let (left, top) = (column_x(column as i32), row_y(row as i32));
                let rect = Rect::new(left, top, column_x(end) - GAP - left, row_y(row as i32 + 1) - GAP - top);
                parts.push((Part::Key(row, column), rect));
            }
        }
        if self.shows_list() {
            let list = self.list_rect();
            let forget = font::text_width(tr("Clear")) + 20;
            parts.push((Part::Forget, button(list.right() - MARGIN - forget, forget)));
            let terms = self.terms_rect();
            let bar = if self.scroll.needed() { theme::SCROLLBAR } else { 0 };
            if bar > 0 {
                parts.push((Part::Scroll, Rect::new(terms.right() - bar, terms.y, bar, terms.h)));
            }
            let count = self.pad.terms().count().saturating_sub(self.top).min(self.visible_terms());
            parts.extend((0..count).map(|row| {
                let y = terms.y + row as i32 * TERM_ROW;
                (Part::Earlier(self.top + row), Rect::new(terms.x, y, terms.w - bar, TERM_ROW))
            }));
        }
        parts
    }

    fn part_at(&self, x: i32, y: i32) -> Part {
        self.parts().into_iter().find(|(_, rect)| rect.contains(x, y)).map_or(Part::Nothing, |(part, _)| part)
    }

    /// Brings the field and the scroll bar up to date with the size of the window
    /// and with the number of terms.
    fn arrange(&mut self) {
        if let Some((_, rect)) = self.parts().into_iter().find(|(part, _)| *part == Part::Term) {
            self.field.place(rect);
        }
        self.field.set_focused(self.focused);
        let terms = self.terms_rect();
        let (count, visible) = (self.pad.terms().count(), self.visible_terms());
        self.top = self.top.min(count.saturating_sub(visible));
        let bar = Rect::new(terms.right() - theme::SCROLLBAR, terms.y, theme::SCROLLBAR, terms.h);
        self.scroll.set(bar, count, visible, self.top);
        // Other keys can have come to where the pointer rests.
        self.point_at(self.pointer);
    }

    // --- Doing things -------------------------------------------------------------------

    /// Changes the line as the pad says.
    fn put(&mut self, put: Option<Put>) {
        if let Some(put) = put {
            self.field.replace(put.range.clone(), &put.text);
            if put.caret != put.range.start + put.text.len() {
                self.field.replace(put.caret..put.caret, "");
            }
        }
        self.stale = true;
    }

    fn press(&mut self, key: Press<'_>) {
        let put = self.pad.press(key, &self.field.text(), self.field.selected());
        self.put(put);
    }

    /// Keeps a setting for the next time. Without it the calculator works as
    /// well, so nobody is told when it cannot be kept.
    fn keep(key: &str, name: &str) {
        let _ = registry::write(key, &Stored::Text(String::from(name)));
    }

    fn set_mode(&mut self, index: usize) {
        let Some((mode, _, name)) = MODES.get(index) else { return };
        let put = self.pad.set_mode(*mode, &self.field.text());
        self.put(put);
        self.top = 0;
        Self::keep(KEY_MODE, name);
    }

    fn set_angle(&mut self, index: usize) {
        let Some((angle, .., name)) = ANGLES.get(index) else { return };
        self.pad.set_angle(*angle);
        self.stale = true;
        Self::keep(KEY_ANGLE, name);
    }

    fn set_base(&mut self, index: usize) {
        let Some((base, .., name)) = BASES.get(index) else { return };
        let put = self.pad.set_base(*base, &self.field.text());
        self.put(put);
        Self::keep(KEY_BASE, name);
    }

    fn change_memory(&mut self, key: MemoryKey) {
        match key {
            MemoryKey::Recall => self.press(Press::Recall),
            MemoryKey::Change(what) => {
                self.pad.remember_value(what, &self.field.text());
                self.stale = true;
            }
        }
    }

    /// Goes to a term before the one on the line, or to one after it.
    fn step(&mut self, earlier: bool) {
        let put = self.pad.step(earlier, &self.field.text());
        self.put(put);
    }

    /// The term that stands at a place of the list: the last one is at the top.
    fn earlier(&self, row: usize) -> Option<&Worked> {
        self.pad.terms().rev().nth(row)
    }

    fn bring_back(&mut self, row: usize) {
        if let Some(index) = self.pad.terms().count().checked_sub(row + 1) {
            let put = self.pad.bring_back(index, &self.field.text());
            self.put(put);
        }
    }

    fn forget_terms(&mut self) {
        self.pad.forget_terms();
        self.top = 0;
        self.stale = true;
    }

    /// Opens the list at the right, and makes room for it, or closes it.
    fn toggle_list(&mut self) {
        let (width, height) = self.size;
        let shown = self.shows_list();
        self.wants_list = !shown;
        if shown {
            self.window.ask_size((width - LIST_WIDTH) as usize, height as usize);
        } else if !self.shows_list() {
            self.window.ask_size((width + LIST_WIDTH) as usize, height as usize);
        }
        self.stale = true;
    }

    /// The value of the line, whether `=` was pressed or not.
    fn value(&self) -> Option<Value> {
        match self.pad.shown(&self.field.text()) {
            Shown::Preview(value) | Shown::Result(value) => Some(value),
            Shown::Nothing | Shown::Error(_) => None,
        }
    }

    fn copy_result(&mut self) {
        if let Some(value) = self.value() {
            clipboard::set_text(&self.pad.written(value));
        }
    }

    fn paste(&mut self) {
        if let Some(text) = clipboard::text() {
            self.press(Press::Pasted(&text));
        }
    }

    // --- Menus ----------------------------------------------------------------------------

    /// The menu of the button at the upper left: everything that can be chosen.
    fn open_menu(&mut self) {
        let choice = |id: u16, index: usize, label: &'static str, keys: &str, chosen: bool| {
            let item = MenuItem::new(id + index as u16, tr(label)).shortcut(keys);
            if chosen { item.icon(Icon::Check) } else { item }
        };
        let modes = MODES.iter().enumerate().map(|(index, (mode, label, _))| {
            choice(MENU_MODE, index, label, &format!("Alt+{}", index + 1), *mode == self.pad.mode())
        });
        let mut items: Vec<MenuItem> = modes.collect();
        items.push(MenuItem::separator());
        if self.pad.mode() == Mode::Programmer {
            items.extend(BASES.iter().enumerate().map(|(index, (base, label, ..))| {
                choice(MENU_BASE, index, label, &format!("F{}", index + 5), *base == self.pad.base())
            }));
        } else {
            items.extend(ANGLES.iter().enumerate().map(|(index, (angle, label, ..))| {
                choice(MENU_ANGLE, index, label, &format!("F{}", index + 3), *angle == self.pad.angle())
            }));
        }
        items.push(MenuItem::separator());
        items.push(choice(MENU_LIST, 0, t!("History"), "Ctrl+H", self.shows_list()));
        self.window.popup_menu(MARGIN - 4, BAR - 4, items);
    }

    fn open_menu_of_term(&mut self, x: i32, y: i32) {
        self.window.popup_menu(x, y, self.field.menu_items());
    }

    fn open_menu_of_result(&mut self, x: i32, y: i32) {
        let items = vec![
            MenuItem::new(MENU_COPY_RESULT, tr("Copy")).shortcut("Ctrl+C").enabled(self.value().is_some()),
            MenuItem::new(MENU_PASTE, tr("Paste")).shortcut("Ctrl+V").enabled(clipboard::has_text()),
        ];
        self.window.popup_menu(x, y, items);
    }

    fn open_menu_of_earlier(&mut self, row: usize, x: i32, y: i32) {
        self.asked = row;
        let items = vec![
            MenuItem::new(MENU_BRING_BACK, tr("Bring back")),
            MenuItem::new(MENU_COPY_OTHER, tr("Copy the result")),
        ];
        self.window.popup_menu(x, y, items);
    }

    fn chosen(&mut self, id: u16) {
        match id {
            MENU_PASTE => self.paste(),
            MENU_LIST => self.toggle_list(),
            MENU_COPY_RESULT => self.copy_result(),
            MENU_BRING_BACK => self.bring_back(self.asked),
            MENU_COPY_OTHER => {
                if let Some(worked) = self.earlier(self.asked) {
                    clipboard::set_text(&worked.result());
                }
            }
            MENU_BASE..MENU_LIST => self.set_base((id - MENU_BASE) as usize),
            MENU_ANGLE..MENU_BASE => self.set_angle((id - MENU_ANGLE) as usize),
            MENU_MODE..MENU_ANGLE => self.set_mode((id - MENU_MODE) as usize),
            _ => {
                self.field.menu(id);
            }
        }
        self.stale = true;
    }

    // --- Keyboard and mouse -----------------------------------------------------------------

    fn key(&mut self, key: KeyEvent) {
        self.stale = true;
        if key.modifiers.alt {
            if let Key::Character(digit @ '1'..='3') = key.key {
                self.set_mode(digit as usize - '1' as usize);
            }
            return;
        }
        if key.modifiers.ctrl {
            match key.key {
                Key::Character('h') => self.toggle_list(),
                Key::Character('m') => self.change_memory(MemoryKey::Change(Memory::Store)),
                Key::Character('p') => self.change_memory(MemoryKey::Change(Memory::Plus)),
                Key::Character('q') => self.change_memory(MemoryKey::Change(Memory::Minus)),
                Key::Character('l') => self.change_memory(MemoryKey::Change(Memory::Clear)),
                Key::Character('r') => self.change_memory(MemoryKey::Recall),
                Key::Character('v') => self.paste(),
                // With nothing chosen, the result is meant.
                Key::Character('c') | Key::Insert if self.field.selected().is_empty() => self.copy_result(),
                _ => self.edit(&key),
            }
            return;
        }
        match key.key {
            Key::Enter => self.press(Press::Equals),
            Key::Escape => self.press(Press::Clear),
            Key::Up => self.step(true),
            Key::Down => self.step(false),
            Key::Insert if key.modifiers.shift => self.paste(),
            Key::Function(number @ 3..=4) => self.set_angle(usize::from(number) - 3),
            Key::Function(number @ 5..=8) if self.pad.mode() == Mode::Programmer => self.set_base(usize::from(number) - 5),
            Key::Function(9) => self.press(Press::Negate),
            Key::Function(10) if key.modifiers.shift => {
                let rect = self.field.rect();
                self.open_menu_of_term(rect.x, rect.bottom());
            }
            Key::Function(10) => self.open_menu(),
            Key::Character(_) => match key.character {
                Some('=') => self.press(Press::Equals),
                Some(ch) if !ch.is_control() => self.press(Press::Typed(ch)),
                _ => {}
            },
            _ => self.edit(&key),
        }
    }

    /// Gives a key to the field: those that move in the line, and those that take
    /// something away from it.
    fn edit(&mut self, key: &KeyEvent) {
        self.field.key(key);
        self.pad.changed(&self.field.text());
    }

    fn mouse_down(&mut self, x: i32, y: i32, clicks: u8, shift: bool) {
        self.pressed = self.part_at(x, y);
        self.stale = true;
        match self.pressed {
            Part::Term => self.field.press(x, clicks, shift),
            Part::Scroll => self.top = self.scroll.press(x, y).unwrap_or(self.top),
            _ => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        if self.field.is_selecting() {
            self.field.drag(x);
            self.stale = true;
            return;
        }
        if self.scroll.dragging() {
            self.top = self.scroll.drag(x, y).unwrap_or(self.top);
            self.stale = true;
            return;
        }
        self.point_at(Some((x, y)));
    }

    fn point_at(&mut self, pointer: Option<(i32, i32)>) {
        self.pointer = pointer;
        let part = pointer.map_or(Part::Nothing, |(x, y)| self.part_at(x, y));
        if part != self.hover {
            self.window.set_cursor(if part == Part::Term { Cursor::Text } else { Cursor::Arrow });
            self.hover = part;
            self.stale = true;
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        self.field.release();
        self.scroll.release();
        self.stale = true;
        let pressed = core::mem::replace(&mut self.pressed, Part::Nothing);
        if pressed != self.part_at(x, y) {
            return;
        }
        match pressed {
            Part::Mode => self.open_menu(),
            Part::Angle => {
                let index = ANGLES.iter().position(|(angle, ..)| *angle == self.pad.angle()).unwrap_or(0);
                self.set_angle((index + 1) % ANGLES.len());
            }
            Part::List => self.toggle_list(),
            Part::Base(index) => self.set_base(index),
            Part::Memory(index) => self.change_memory(MEMORY_KEYS[index].1),
            Part::Key(row, column) => {
                let (_, key) = pad::layout(self.pad.mode())[row][column];
                if self.pad.is_usable(key) {
                    self.press(key);
                }
            }
            Part::Forget => self.forget_terms(),
            Part::Earlier(row) => self.bring_back(row),
            Part::Nothing | Part::Term | Part::Result | Part::Scroll => {}
        }
        // Another calculator has other keys at the same place.
        self.point_at(Some((x, y)));
    }

    /// The right button of the mouse.
    fn menu_at(&mut self, x: i32, y: i32) {
        match self.part_at(x, y) {
            Part::Term => self.open_menu_of_term(x, y),
            Part::Result => self.open_menu_of_result(x, y),
            Part::Earlier(row) => self.open_menu_of_earlier(row, x, y),
            _ => {}
        }
    }

    /// Takes an event. `false` if it ends the program.
    fn handle(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return false,
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, clicks, modifiers } => {
                self.mouse_down(x, y, clicks, modifiers.shift);
            }
            WindowEvent::MouseDown { x, y, button: MouseButton::Right, .. } => self.menu_at(x, y),
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp { x, y, button: MouseButton::Left } => self.mouse_up(x, y),
            WindowEvent::MouseLeave => self.point_at(None),
            WindowEvent::Wheel { x, y, delta } => {
                if self.shows_list() && self.list_rect().contains(x, y) {
                    let last = self.pad.terms().count().saturating_sub(self.visible_terms());
                    self.top = self.top.saturating_add_signed(delta as isize * WHEEL_TERMS).min(last);
                    self.stale = true;
                }
            }
            WindowEvent::Menu(Some(id)) => self.chosen(id),
            // Nothing is done with these: nothing can be dropped here, and how
            // things are to look comes as `Resized`.
            WindowEvent::Key(_)
            | WindowEvent::MouseDown { .. }
            | WindowEvent::MouseUp { .. }
            | WindowEvent::Menu(None)
            | WindowEvent::DragOver { .. }
            | WindowEvent::DragLeave
            | WindowEvent::Drop { .. }
            | WindowEvent::DragEnd { .. }
            | WindowEvent::Again
            | WindowEvent::Posted(_)
            | WindowEvent::Media(_)
            | WindowEvent::Appearance => {}
        }
        true
    }

    // --- What shows -----------------------------------------------------------------------------

    /// Draws the window again if something changed.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.arrange();
        self.stale = false;
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            let told = self.in_words();
            if told != self.told {
                test_line!("calc", "{told}");
                self.told = told;
            }
        }
    }

    /// What the window shows, for the tests: in English, whatever the language is.
    fn in_words(&self) -> String {
        let plain = |value: Value| match value {
            Value::Number(number) => number.to_string(),
            Value::Whole(number) => self.pad.base().written(number),
        };
        let line = self.field.text();
        let below = match self.pad.shown(&line) {
            Shown::Nothing => String::from("nothing below it"),
            Shown::Preview(value) => format!("would be {}", plain(value)),
            Shown::Result(value) => format!("= {}", plain(value)),
            Shown::Error(error) => format!("wrong at {}: {}", error.at, error.what),
        };
        let measured = match self.pad.mode() {
            Mode::Standard => String::new(),
            Mode::Scientific => format!(" in {:?}", self.pad.angle()),
            Mode::Programmer => format!(" in {:?}", self.pad.base()),
        };
        let memory = self.pad.held().map_or_else(String::new, |value| format!("; memory {}", plain(value)));
        let list = if self.shows_list() {
            format!("; {} terms from {} on", self.pad.terms().count(), self.top)
        } else {
            String::new()
        };
        format!("{:?}{measured}: \"{line}\" {below}{memory}{list}", self.pad.mode())
    }
}

/// The program: shows the window and lets the user calculate until it is closed.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("{}", tr("The Calculator shows itself in a window, and the system has given it none."));
        return 1;
    };
    let mut calculator = Calculator::new(window);
    loop {
        calculator.refresh();
        // Everything that has piled up, before the window is drawn again.
        let mut next = Some(calculator.window.next_event());
        while let Some(event) = next {
            if !calculator.handle(event) {
                return 0;
            }
            next = calculator.window.poll_event();
        }
    }
}
