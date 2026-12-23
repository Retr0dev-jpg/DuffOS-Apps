//! The layouts of the keyboard: which there are, and which of them the user
//! has chosen.
//!
//! The registry has the one in use at `system/keyboard/layout`, and at
//! `system/keyboard/other layouts` the others, of which the first changes
//! places with it at System+Space. Here they are one list, with the one in use
//! at its top.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::Error;
use duffos_sdk::lang::{t, tr};
use duffos_sdk::registry::{self, Value};

/// The layout in use, by its id.
const LAYOUT: &str = "system/keyboard/layout";
/// The others; the first is the one System+Space changes to. One alone may
/// stand there without the brackets of a list.
const OTHERS: &str = "system/keyboard/other layouts";
/// What is in use while nothing is chosen.
const DEFAULT: &str = "us";
/// The most the user can have: the one in use, and four others.
pub const MOST: usize = 5;

/// Every layout there is: its id, and what it is called in English.
const ALL: [(&str, &str); 7] = [
    (DEFAULT, t!("US")),
    ("us-intl", t!("US International")),
    ("uk", t!("UK")),
    ("it", t!("Italian")),
    ("de", t!("German")),
    ("fr", t!("French")),
    ("es", t!("Spanish")),
];

/// Whether there is a layout with this id.
pub fn exists(id: &str) -> bool {
    ALL.iter().any(|(other, _)| *other == id)
}

/// What a layout is called, in the language in use. One that there is not has
/// only its id.
pub fn name(id: &str) -> &str {
    ALL.iter().find(|(other, _)| *other == id).map_or(id, |(_, name)| tr(name))
}

/// The ids of the layouts that are not among these.
pub fn beside(chosen: &[String]) -> Vec<&'static str> {
    ALL.iter().map(|(id, _)| *id).filter(|id| !chosen.iter().any(|other| other == id)).collect()
}

/// The ids of the layouts the user has chosen, the one in use first.
pub fn chosen() -> Vec<String> {
    let read = |key: &str| registry::read(key).ok().flatten();
    let mut ids = match read(LAYOUT) {
        Some(Value::Text(id)) => vec![id],
        _ => vec![String::from(DEFAULT)],
    };
    let others = match read(OTHERS) {
        Some(Value::List(others)) => others,
        Some(Value::Text(id)) => vec![id],
        _ => Vec::new(),
    };
    for id in others {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Keeps the layouts the user has chosen, the one in use first. Writes only
/// what is different.
pub fn choose(ids: &[String]) -> Result<(), Error> {
    let Some((first, others)) = ids.split_first() else {
        return Ok(());
    };
    let before = chosen();
    if before.first() != Some(first) {
        registry::write(LAYOUT, &Value::Text(first.clone()))?;
    }
    if before.get(1..) != Some(others) {
        registry::write(OTHERS, &Value::List(others.to_vec()))?;
    }
    Ok(())
}

/// Puts a layout to use. One of those the user has chosen changes places with
/// them; another one takes the place of the one that is in use.
pub fn put_to_use(id: &str) -> Result<(), Error> {
    let before = chosen();
    let replaced = usize::from(!before.iter().any(|other| other == id));
    let mut ids = vec![String::from(id)];
    ids.extend(before.into_iter().skip(replaced).filter(|other| other != id));
    choose(&ids)
}
