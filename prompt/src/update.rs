//! Test builds of the system only: the command `crash update <version>`, which has the next
//! start try a version that lies in `/System/Versions`. A scenario has put it there
//! (`option boot-files version`); fetching one is not the work of this command.

use alloc::format;

use duffos_sdk::lang::shown;
use duffos_sdk::update::{self, Plan};
use duffos_shell::Env;

use crate::Session;

/// Says first what it will come to, as whoever asks the user has to, and then does it.
pub fn command(version: &str, session: &mut Session) {
    let entered = update::prepare(version).and_then(|plan| {
        if let Plan { gives_up: Some(before) } = &plan {
            session.print(&format!("DuffOS {before} has to make room for it.\n"));
        }
        update::enter(version)
    });
    session.print(&match entered {
        Ok(_) => format!("The next start tries DuffOS {version}.\n"),
        Err(why) => format!("DuffOS {version} cannot be entered: {}.\n", shown(&why)),
    });
}
