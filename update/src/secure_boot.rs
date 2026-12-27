//! What the window says before a new version is taken that this computer may not start, with
//! Secure Boot. The words are those of [`Doubt`], which the prompt has as well; here is where
//! they go.

use alloc::string::{String, ToString};

use duffos_sdk::lang::shown;
use duffos_sdk::update::{Doubt, Update};

/// What the window says with the question whether to take it, and `other` with it if there is
/// something else to be said.
pub fn with_doubt(update: &Update, other: Option<String>) -> Option<String> {
    let Some(doubt) = &update.doubt else {
        return other;
    };
    let mut text = shown(doubt).to_string();
    if let Some(other) = other {
        text.push(' ');
        text.push_str(&other);
    }
    Some(text)
}

/// What the tests are told of it, behind the version.
pub fn told(doubt: &Option<Doubt>) -> &'static str {
    match doubt {
        None => "",
        Some(Doubt::Unsigned) => ", which is not signed for Secure Boot",
        Some(Doubt::UnknownKey(_)) => ", signed with a key that may not be known",
    }
}
