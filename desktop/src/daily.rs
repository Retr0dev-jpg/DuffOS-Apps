//! The check for new versions once a day. This program is there for as long as somebody uses
//! the computer, so it has *Programs and Updates* look when the time has come. That does the
//! rest, without a window of its own: it asks for the catalogue, and tells the user if there
//! is something new (`update.app --check`).
//!
//! Nothing is done unless the registry wants it (`system/update/check`) and has an address
//! (`system/update/source`), and neither in safe mode nor without a network.

use alloc::format;

use duffos_sdk::catalogue;
use duffos_sdk::process::{self, Child};
use duffos_sdk::registry::{self, Watch, updates};
use duffos_sdk::system::{LogLevel, write_log};
use duffos_sdk::{boot, net, test_line, time};

/// The program that looks, and the word that has it do so without a window.
const PROGRAM: &str = "/System/Apps/update.app";
const CHECK: &str = "--check";
/// The first look is not in the way of the start.
const FIRST_MS: u64 = 20 * 1000;
/// How often it is looked whether the time has come.
const EVERY_MS: u64 = 60 * 1000;
/// How long it is waited after a check, at least. One that came to nothing is made again then.
const AGAIN_MS: u64 = 60 * 60 * 1000;

pub struct Daily {
    /// What the registry says about it is followed with this.
    settings: Option<Watch>,
    /// When it is looked again whether the time has come, in milliseconds since the start.
    next: u64,
    /// The check that is under way.
    running: Option<Child>,
}

impl Daily {
    pub fn new() -> Self {
        Self { settings: Watch::new(updates::BRANCH).ok(), next: time::uptime_ms() + FIRST_MS, running: None }
    }

    /// Has the check made if it is due. This is called several times a second, and costs next
    /// to nothing then.
    pub fn look(&mut self) {
        let now = time::uptime_ms();
        if let Some(running) = &self.running {
            if running.wait_timeout(0) == Ok(None) {
                return;
            }
            // The program has written into the log what came of it. If it was good, the next one
            // is due in a day; but should that not be in the registry, a server is not to be
            // asked every minute.
            (self.running, self.next) = (None, now + AGAIN_MS);
        }
        // Somebody has just wished for it, or given another address: that is worth a look at
        // once, also after one that came to nothing.
        if let Some(settings) = &mut self.settings
            && settings.wait(0).unwrap_or(false)
        {
            self.next = self.next.min(now);
        }
        if now < self.next {
            return;
        }
        self.next = now + EVERY_MS;
        if !is_due() {
            return;
        }
        test_line!("desktop", "the check for new versions is due");
        // What it writes is taken, or it would get a window of the Command Prompt.
        match process::spawn(PROGRAM, &[CHECK], true) {
            Ok(child) => self.running = Some(child),
            Err(error) => {
                self.next = now + AGAIN_MS;
                let why = process::describe(error);
                let _ = write_log(LogLevel::Warn, &format!("Desktop — {PROGRAM} could not look for new versions: {why}"));
            }
        }
    }
}

/// Whether the computer is to look for new versions now, and can.
fn is_due() -> bool {
    let is_wanted = registry::read_yes_no(updates::CHECK).unwrap_or(false) && catalogue::source().is_some();
    if !is_wanted || boot::info().is_ok_and(|info| info.safe) || !net::status().is_connected() {
        return false;
    }
    time::utc().is_some_and(|now| updates::is_due(now, catalogue::last_check()))
}
