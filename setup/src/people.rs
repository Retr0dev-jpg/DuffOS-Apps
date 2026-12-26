//! Whose files and settings are taken along from the system that runs. How they lie on a
//! computer with accounts, and where they go, is in `duffos_setup` ([`OneUser`],
//! [`AllUsers`]).

use alloc::format;

use duffos_sdk::{boot, users};
use duffos_setup::{AllUsers, OneUser, People, Source};

use crate::computer::ThisSystem;

/// Whose files and settings are meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Those of the one who installs.
    Own,
    /// Those of all users, with their accounts.
    All,
}

impl Whose {
    /// Lets `work` have the system that runs, with these files and settings in it.
    pub fn of_this_system<T>(self, work: impl FnOnce(&mut dyn Source) -> T) -> T {
        let is_live = boot::info().is_ok_and(|info| info.live);
        let mut system = ThisSystem { people: if is_live { People::Nobody } else { People::Everybody } };
        match (self, users::signed_in()) {
            (_, None) => work(&mut system),
            (Whose::Own, Some(user)) => {
                let settings = format!("/System/Users/{}/Registry", user.number);
                work(&mut OneUser::new(&mut system, settings))
            }
            (Whose::All, Some(_)) => work(&mut AllUsers::new(&mut system)),
        }
    }
}

/// Whether anybody else uses this computer than the one who installs.
pub fn are_others() -> bool {
    users::list().is_ok_and(|users| users.len() > 1)
}
