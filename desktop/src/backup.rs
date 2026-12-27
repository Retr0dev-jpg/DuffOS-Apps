//! Backups that are due begin here, because the desktop is there from the moment somebody has
//! signed in until they sign out.
//!
//! The program Backup makes them, without a window and in what the others leave of the computer
//! (`backup --due`): it knows whether one is due, and says itself what has come of it. It is
//! started when somebody has just signed in, when the disk for the backups is plugged in, and
//! when a new day begins.

use alloc::format;
use alloc::string::String;

use duffos_sdk::process::{self, Child};
use duffos_sdk::registry::{self, system};
use duffos_sdk::system::{LogLevel, write_log};
use duffos_sdk::volumes::{self, Volume};
use duffos_sdk::{boot, files, programs, time};

/// The program that does it, and what it is told.
const PROGRAM: &str = "backup";
const DUE: &str = "--due";
/// How often this looks whether anything is to be done. It asks no disk.
const LOOK_MS: u64 = 5000;

/// What there is at a time.
struct Seen {
    /// The top of the volume for the backups; nothing if none is chosen.
    target: String,
    is_there: bool,
    day: (u16, u8, u8),
}

impl Seen {
    fn now() -> Self {
        let own = registry::settings_key(system::BACKUP_TARGET);
        let target = registry::read_text(&own).or_else(|| registry::read_text(system::BACKUP_TARGET)).unwrap_or_default();
        // Without the volume the path is one on the volume of the system.
        let is_it = |volume: Volume| volume.path.is_some_and(|path| path.eq_ignore_ascii_case(&target));
        let now = files::clock();
        Self { is_there: volumes::of(&target).is_ok_and(is_it), target, day: (now.year, now.month, now.day) }
    }
}

/// Looks after the backups.
pub struct Backups {
    /// In safe mode nothing begins by itself.
    is_off: bool,
    /// There is a reason that nothing was begun for yet: somebody has just signed in, or
    /// there was one while a backup was being made.
    is_waiting: bool,
    looked_at: u64,
    /// What there was then.
    before: Seen,
    /// The one that is being made.
    running: Option<Child>,
}

impl Backups {
    pub fn new() -> Self {
        let is_off = boot::info().is_ok_and(|info| info.safe);
        Self { is_off, is_waiting: true, looked_at: time::uptime_ms(), before: Seen::now(), running: None }
    }

    /// Begins one if there is a reason to.
    pub fn look(&mut self) {
        let uptime = time::uptime_ms();
        if self.is_off || uptime.saturating_sub(self.looked_at) < LOOK_MS {
            return;
        }
        self.looked_at = uptime;
        self.running.take_if(|child| !matches!(child.wait_timeout(0), Ok(None)));
        let (now, before) = (Seen::now(), &self.before);
        // Whoever has just chosen another disk begins the first backup himself.
        let is_time = before.target == now.target && (self.is_waiting || now.day != before.day || now.is_there && !before.is_there);
        // One that works meanwhile may be about to end: on a disk that has just come back.
        self.is_waiting = is_time && self.running.is_some();
        if is_time && !self.is_waiting && !now.target.is_empty() {
            self.start();
        }
        self.before = now;
    }

    fn start(&mut self) {
        let Some(program) = programs::file_of(PROGRAM) else {
            return;
        };
        // Its output is asked for so that it gets no window.
        match process::spawn(&program, &[DUE], true) {
            Ok(child) => self.running = Some(child),
            Err(error) => {
                let _ = write_log(LogLevel::Warn, &format!("Backup did not start by itself — {error}"));
            }
        }
    }
}
