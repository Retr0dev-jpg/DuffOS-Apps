//! What a page of the guide is.

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::keyboard::KeyEvent;
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::widgets::TextField;

use alloc::string::String;

use choices::list::List;

use crate::guide::Guide;

/// The way out of a page: one of the buttons at the lower right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// To the page behind this one; on the last page to the desktop.
    Next,
    Back,
    /// The program ends, and the next start asks again.
    Later,
}

impl Way {
    /// How the button is called in the lines for the tests.
    pub fn told(self) -> &'static str {
        match self {
            Way::Next => "Next",
            Way::Back => "Back",
            Way::Later => "Later",
        }
    }
}

/// A click of the left button of the mouse.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    pub x: i32,
    pub y: i32,
    /// How many in quick succession, this one included.
    pub clicks: u8,
    pub shift: bool,
}

/// A page of the guide. What the keyboard can go to on it are its *stops*, which it
/// numbers from 0 in the order of the Tab key.
pub trait Page {
    /// What the page is about, in a word for the tests.
    fn name(&self) -> &'static str;

    /// The question, and a line below it, both in the language in use.
    fn heading(&self) -> &'static str;
    fn about(&self) -> &'static str;

    /// The page comes into view: it looks at how things are.
    fn enter(&mut self, _: &mut Guide) {}

    fn stops(&self) -> usize;

    /// The stop the keyboard goes to when *Next* could not be done.
    fn first_stop(&self) -> usize {
        0
    }

    /// The name of a stop in the lines for the tests.
    fn stop_told(&self, stop: usize) -> &'static str;

    /// Puts what the page consists of into its part of the window. `focus` is the stop
    /// with the keyboard.
    fn arrange(&mut self, area: Rect, focus: Option<usize>);

    fn paint(&self, painter: &mut Painter<'_, '_>, guide: &Guide, pointer: Option<(i32, i32)>, focus: Option<usize>);

    /// What is at a point of the window: a number for each thing that looks another way
    /// while the pointer is over it.
    fn over(&self, _x: i32, _y: i32) -> Option<usize> {
        None
    }

    /// The list and the field of the page, if it has them: they follow the mouse.
    fn list(&mut self) -> Option<&mut List> {
        None
    }

    fn field(&mut self) -> Option<&mut TextField> {
        None
    }

    /// A key for the stop with the keyboard. `false` if the page has no use for it.
    fn key(&mut self, guide: &mut Guide, stop: usize, key: &KeyEvent) -> bool;

    /// The left button went down somewhere on the page. Returns the stop the keyboard
    /// goes to.
    fn press(&mut self, guide: &mut Guide, press: Press) -> Option<usize>;

    /// The user leaves the page: what was chosen here and is not in use yet is written
    /// down. `false` if he has to stay, and `guide` has the reason if he does not know it.
    fn keep(&mut self, _: &mut Guide, _: Way) -> bool {
        true
    }

    /// How often the page looks at things that change by themselves.
    fn every_ms(&self) -> Option<u64> {
        None
    }

    fn tick(&mut self) {}

    /// What the page shows, for the tests.
    fn told(&self, guide: &Guide) -> String;
}

/// The one after or before another in a row, which ends at its ends.
pub fn beside<T: Copy + PartialEq>(all: &[T], now: T, forward: bool) -> T {
    let at = all.iter().position(|other| *other == now).unwrap_or(0);
    all[if forward { (at + 1).min(all.len() - 1) } else { at.saturating_sub(1) }]
}
