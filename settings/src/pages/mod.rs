//! The pages of Settings, each in a file of its own.
//!
//! A new page is a new file and one line in the list below. What a page is
//! made of is in `page.rs`.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::registry::system::Settings;

use crate::page::{Held, Holder};

/// Takes the files of the pages into the program and makes the list of
/// them, so that a page stands in one place and not in two.
macro_rules! pages {
    ($($file:ident::$page:ident,)*) => {
        $(mod $file;)*

        /// Every page, in the order of the list at the left of the window.
        pub fn all(settings: &Settings) -> Vec<Box<dyn Held>> {
            vec![$(Box::new(Holder::<$file::$page>::new(settings))),*]
        }
    };
}

pages! {
    display::Display,
    desktop::Desktop,
    taskbar::Taskbar,
    keyboard::Keyboard,
    network::NetworkPage,
    firewall::Firewall,
    apps::Apps,
    about::About,
    // Those that came later stand below: each page keeps its row.
    appearance::Appearance,
    language::Language,
    notifications::Notifications,
    date_time::DateAndTime,
    power::Power,
    sound::SoundPage,
    printers::PrintersPage,
    system::System,
    start::Start,
    pointer::Pointer,
    permissions::Permissions,
    users::Users,
    encryption::Encryption,
    bluetooth::BluetoothPage,
}
