//! What Settings and Welcome have in common: both let the user choose a language, a
//! place and a look, the one whenever he likes and the other when the computer is
//! new.
//!
//! * [`list`] is a list that scrolls, with a mark at what is chosen,
//! * [`languages`] knows the languages there are texts in,
//! * [`zones`] has the places the clock can go by, as rows of such a list,
//! * [`looks`] draws a small desktop in either theme,
//! * [`store`] reads the settings and keeps what was changed.

#![no_std]

extern crate alloc;

pub mod languages;
pub mod list;
pub mod looks;
pub mod store;
pub mod zones;
