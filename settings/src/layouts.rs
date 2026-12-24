//! The layouts of the keyboard that the user has chosen, as one list.
//!
//! Which layouts there are, what they are called and what becomes of a choice is
//! the business of the system ([`ALL`], [`layout_title`], [`Choice`]). The registry
//! has the one in use at `system/keyboard/layout`, and at
//! `system/keyboard/other layouts` the others, of which the first changes places
//! with it at System+Space. In the list the one in use is at the top.
//!
//! [`Choice`]: duffos_sdk::gui::keyboard::layout::Choice

use alloc::vec::Vec;

use duffos_sdk::gui::keyboard::layout::{ALL, Layout};
use duffos_sdk::lang::tr;
use duffos_sdk::registry::system::{Settings, layout_title};

/// What a layout is called, in the language in use.
pub fn name(layout: &Layout) -> &'static str {
    tr(layout_title(layout))
}

/// The layouts that are not among these.
pub fn beside(chosen: &[&'static Layout]) -> Vec<&'static Layout> {
    ALL.iter().filter(|layout| !chosen.contains(layout)).collect()
}

/// The layouts the user has chosen, the one in use first.
pub fn chosen(settings: &Settings) -> Vec<&'static Layout> {
    settings.keyboard.all().collect()
}
