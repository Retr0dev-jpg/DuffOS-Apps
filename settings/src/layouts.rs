//! The layouts of the keyboard that the user has chosen, as one list.
//!
//! Which layouts there are and what they are called is the business of the
//! system ([`ALL`], [`layout_title`]). The registry has the one in use at
//! `system/keyboard/layout`, and at `system/keyboard/other layouts` the others,
//! of which the first changes places with it at System+Space. In the list the
//! one in use is at the top.

use alloc::vec::Vec;

use duffos_sdk::gui::keyboard::layout::{ALL, Choice, Layout, MOST_OTHERS, Others};
use duffos_sdk::lang::tr;
use duffos_sdk::registry::system::{Settings, layout_title};

/// The most the user can have: the one in use, and the others.
pub const MOST: usize = MOST_OTHERS + 1;

/// What a layout is called, in the language in use.
pub fn name(layout: &Layout) -> &'static str {
    tr(layout_title(layout))
}

/// The layouts that are not among these.
pub fn beside(chosen: &[&'static Layout]) -> Vec<&'static Layout> {
    ALL.iter().filter(|layout| !chosen.contains(layout)).collect()
}

/// The layouts the user has chosen, the one in use first, and each of them
/// once.
pub fn chosen(settings: &Settings) -> Vec<&'static Layout> {
    let Choice { layout, others } = settings.keyboard;
    let mut layouts = Vec::from([layout]);
    for other in others.iter() {
        if !layouts.contains(&other) {
            layouts.push(other);
        }
    }
    layouts
}

/// The choice that such a list stands for. `None` for an empty list, and for one
/// with more than [`MOST`].
pub fn choice(layouts: &[&'static Layout]) -> Option<Choice> {
    let (layout, others) = layouts.split_first()?;
    let others = Others::new(others.iter().copied())?;
    Some(Choice { layout, others })
}

/// Puts a layout to use. One of those the user has chosen changes places with
/// them; another one takes the place of the one that is in use.
pub fn put_to_use(layout: &'static Layout, settings: &mut Settings) {
    let mut layouts = chosen(settings);
    if !layouts.contains(&layout) {
        layouts.remove(0);
    }
    layouts.retain(|other| *other != layout);
    layouts.insert(0, layout);
    if let Some(choice) = choice(&layouts) {
        settings.keyboard = choice;
    }
}
