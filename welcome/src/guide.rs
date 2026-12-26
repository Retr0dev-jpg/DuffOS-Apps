//! What the pages have in common: how a choice is kept, and what went wrong.

use alloc::string::String;

use choices::store;
use duffos_sdk::gui::keyboard::layout::Layout;
use duffos_sdk::lang::{Say, Word, shown, t, tf};
use duffos_sdk::registry::Value;
use duffos_sdk::registry::first_start::{self, FirstStart};
use duffos_sdk::registry::network::{self, Network};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::users::{self, Kind};
use duffos_sdk::{Error, registry, rights, test_line};

pub struct Guide {
    /// What the system has left to ask.
    pub asks: FirstStart,
    /// The computer had accounts when the guide began.
    pub had_accounts: bool,
    /// What is asked is everybody's, and is answered for all when the guide has been gone through:
    /// by an administrator, or by whoever sits before a computer without accounts. The system
    /// opens the guide for nobody else, but everybody can start it by hand.
    pub can_answer: bool,
    /// The name of the user who was made here.
    pub made: Option<String>,
    /// The layout that goes with the language, if that was chosen just now: the page about
    /// the keyboard puts it to use.
    pub layout: Option<&'static Layout>,
    /// What went wrong last, for the user to read.
    pub trouble: Option<String>,
}

impl Guide {
    pub fn new() -> Self {
        let left = registry::read(first_start::KEY).ok().flatten();
        Self {
            // Started by hand there is no key, and everything can be gone through.
            asks: FirstStart::read(left.as_ref()).unwrap_or(FirstStart::Everything),
            had_accounts: users::has_accounts(),
            can_answer: users::signed_in().is_none_or(|user| user.kind == Kind::Administrator),
            made: None,
            layout: None,
            trouble: None,
        }
    }

    /// Says that something went wrong.
    pub fn say(&mut self, trouble: String) {
        test_line!("welcome", "says: {trouble}");
        self.trouble = Some(trouble);
    }

    /// Puts a choice to use and writes it down.
    pub fn change(&mut self, apply: impl FnOnce(&mut Settings)) {
        self.trouble = None;
        // All that is changed this way is the user's own, and nobody is asked for it.
        if let Err(trouble) = store::change(apply, |_| Word(t!("Change a setting of the whole computer"))) {
            self.say(trouble);
        }
    }

    /// Puts a choice to use that is the whole computer's, and writes it down. On a computer
    /// with accounts the system asks an administrator, for `wish`. Returns whether it is
    /// done; whoever has said no is told nothing.
    pub fn change_computer(&mut self, wish: &dyn Say, (key, value): (&str, Value)) -> bool {
        self.trouble = None;
        match rights::with_administrator(wish, || registry::write(key, &value)) {
            Ok(_) => return true,
            Err(Error::Cancelled) => {}
            Err(error) => self.say(tf!("The setting could not be changed: {error}.", error = shown(&error))),
        }
        false
    }
}

/// What the registry has about the network and the clock.
pub fn stored_network() -> Network {
    network::read(|key| registry::read(key).ok().flatten()).0
}
