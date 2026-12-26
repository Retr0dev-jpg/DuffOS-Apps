//! What is said before a new version is taken that this computer may not start, with Secure
//! Boot. The words are those of [`Doubt`]; here is where they go.

use alloc::string::{String, ToString};

use duffos_sdk::lang::{shown, tr};
use duffos_sdk::update::{Doubt, Update};
use duffos_sdk::println;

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

/// Says it in the prompt. Returns whether the update is taken all the same: without a word
/// from the user none is that the computer will not start.
pub fn may_go_on(update: &Update, force: bool) -> bool {
    let Some(doubt) = &update.doubt else {
        return true;
    };
    println!("{}", shown(doubt));
    if force || !doubt.is_likely_refused() {
        return true;
    }
    println!("{}", tr("Nothing was changed. With -f it is taken all the same."));
    false
}

/// What the tests are told of it, behind the version.
pub fn told(doubt: &Option<Doubt>) -> &'static str {
    match doubt {
        None => "",
        Some(Doubt::Unsigned) => ", which nobody has signed",
        Some(Doubt::UnknownKey(_)) => ", signed with a key that may not be known",
    }
}
