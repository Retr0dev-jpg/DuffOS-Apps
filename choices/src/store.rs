//! The settings as the registry has them, and how a change to them is kept.

use alloc::string::String;

use duffos_sdk::files as fs;
use duffos_sdk::lang::{Word, shown, tf};
use duffos_sdk::registry::system::{self as stored, Settings};
use duffos_sdk::{Error, registry, rights};

/// The settings as the registry has them now.
pub fn settings() -> Settings {
    stored::read(|key| registry::read(key).ok().flatten()).0
}

/// Writes every value that `apply` changes to the registry, which puts it to use at
/// once. For a key that is not the user's own an administrator is asked, with the
/// words of `wish_of`. The error is a text for the user, about what could not be
/// kept; none if it is he who has not allowed it.
pub fn change(apply: impl FnOnce(&mut Settings), wish_of: impl Fn(&str) -> Word) -> Result<(), String> {
    let before = settings();
    let mut after = before;
    apply(&mut after);
    let mut failed = None;
    for (key, value) in stored::changes(&before, &after) {
        let place = registry::settings_key(key);
        match rights::with_administrator(&wish_of(key), || registry::write(&place, &value)) {
            Ok(_) => {}
            // What belongs together is asked for once.
            Err(Error::Cancelled) => break,
            Err(error) => failed = Some(error),
        }
    }
    let Some(error) = failed else {
        return Ok(());
    };
    // The registry puts a value to use before it writes it down:
    // where the value is in use, it is the disk that failed.
    Err(if settings() == after {
        tf!(
            "The setting is in use, but it could not be written to the disk ({error}). It will be gone after a restart.",
            error = shown(&fs::error(error))
        )
    } else {
        tf!("The setting could not be changed: {error}.", error = shown(&error))
    })
}
