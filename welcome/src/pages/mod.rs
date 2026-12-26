//! The pages of the guide, in the order they come.

mod computer;
mod keyboard;
mod language;
mod look;
mod place;
mod ready;
mod user;

use alloc::boxed::Box;
use alloc::vec::Vec;

use choices::languages;
use duffos_sdk::registry::first_start::FirstStart;

use crate::guide::Guide;
use crate::page::Page;

/// The pages on which there is something to choose, and the last one.
pub fn all(guide: &Guide) -> Vec<Box<dyn Page>> {
    let mut pages: Vec<Box<dyn Page>> = Vec::new();
    let asks_everything = guide.asks == FirstStart::Everything;
    if asks_everything {
        // English is always there.
        let offered = languages::all();
        if offered.len() > 1 {
            pages.push(Box::new(language::Language::new(offered)));
        }
        pages.push(Box::new(keyboard::Keyboard::new()));
        pages.push(Box::new(place::Place::new()));
    }
    // A user who was made before the computer was switched off in the middle is there, and is
    // not made again.
    if !guide.had_accounts {
        pages.push(Box::new(user::User::new()));
    }
    if asks_everything {
        pages.push(Box::new(computer::Computer::new()));
        pages.push(Box::new(look::Look::new()));
    }
    pages.push(Box::new(ready::Ready::new()));
    pages
}
