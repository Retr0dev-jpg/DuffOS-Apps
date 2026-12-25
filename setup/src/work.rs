//! The installation itself, on a thread of its own: the window goes on answering
//! while it runs.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_explorer::is_private;
use duffos_sdk::boot::{self, Firmware, Variables};
use duffos_sdk::disk::OpenDisk;
use duffos_sdk::gui::window::Poster;
use duffos_sdk::lang::{ENGLISH, Said};
use duffos_sdk::sync::Mutex;
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::thread::{self, JoinHandle};
use duffos_sdk::{Error, random, test_line, time, users};
use duffos_setup::{Done, Entry, Failed, Plan, Repaired, Step, Tools, Way, Why, install};

use crate::computer::{ThisSystem, volumes};

/// How far the bar goes, in steps that can be told apart on it.
pub const WHOLE: u32 = 1000;

/// How far it is, and whether it is to go on.
pub struct Progress {
    at: Mutex<(Step, u32)>,
    may_stop: AtomicBool,
    wish: Mutex<Wish>,
}

/// What the person and the installation have told each other. All of it is behind one
/// lock: what somebody is told when they are asked has to be so until they answer.
struct Wish {
    /// It is to stop.
    stop: bool,
    /// Somebody is being asked whether it is to stop, and it goes no further
    /// meanwhile: the answer is to be worth something.
    waits: bool,
    /// It has been told to go on, so the disk is written to.
    writes: bool,
}

/// How often a thread that waits for an answer looks for it.
const LOOK_MS: u64 = 50;

impl Progress {
    /// Whether the installation is to stop. While somebody is asked this waits. It is
    /// asked before anything is written, and again and again after that.
    fn is_to_stop(&self) -> bool {
        loop {
            {
                let mut wish = self.wish.lock();
                if wish.stop {
                    return true;
                }
                if !wish.waits {
                    wish.writes = true;
                    return false;
                }
            }
            let _ = time::sleep_ms(LOOK_MS);
        }
    }
}

/// An installation that is under way.
pub struct Running {
    progress: Arc<Progress>,
    thread: JoinHandle<Result<Done, Failed>>,
}

impl Running {
    /// What is being done, and how much of all there is to do is done, out of
    /// [`WHOLE`].
    pub fn at(&self) -> (Step, u32) {
        *self.progress.at.lock()
    }

    /// Whether it can still be stopped without leaving more behind than was agreed
    /// to.
    pub fn may_stop(&self) -> bool {
        self.progress.may_stop.load(Ordering::Acquire) && !self.is_stopping()
    }

    pub fn is_stopping(&self) -> bool {
        self.progress.wish.lock().stop
    }

    pub fn stop(&self) {
        self.progress.wish.lock().stop = true;
    }

    /// From now on the installation waits before it writes the next piece, so that
    /// somebody can be asked. Says whether it has written anything: if not, it does
    /// not before [`Self::go_on`].
    pub fn wait(&self) -> bool {
        let mut wish = self.progress.wish.lock();
        wish.waits = true;
        wish.writes
    }

    pub fn go_on(&self) {
        self.progress.wish.lock().waits = false;
    }

    pub fn is_over(&self) -> bool {
        self.thread.is_finished()
    }

    /// Waits for the end, and says what came of it.
    pub fn end(self) -> Result<Done, Failed> {
        self.thread.join()
    }
}

/// Where a step begins on the bar and where it ends. Copying and comparing take
/// nearly all of the time.
fn stretch(step: Step, is_repair: bool) -> (u32, u32) {
    match step {
        Step::Prepare => (0, 50),
        Step::Copy => (50, 550),
        Step::Compare => (if is_repair { 0 } else { 550 }, 950),
        Step::Boot => (950, 970),
        Step::Table => (970, 985),
        Step::Firmware => (985, WHOLE),
    }
}

fn log(level: LogLevel, text: &str) {
    let _ = system::write_log(level, text);
}

/// Begins to do what the plan says. `disk` has the claims for it; they go back when
/// the installation is over. The window of `poster` hears of every step.
pub fn start(plan: Plan, mut disk: OpenDisk, number: u32, poster: Poster) -> Result<Running, Error> {
    let is_repair = matches!(plan.way(), Way::Repair(_));
    let progress = Arc::new(Progress {
        at: Mutex::new((if is_repair { Step::Compare } else { Step::Prepare }, 0)),
        may_stop: AtomicBool::new(!is_repair),
        wish: Mutex::new(Wish { stop: false, waits: false, writes: false }),
    });
    let theirs = progress.clone();
    let thread = thread::spawn("installing", move || {
        let result = carry_out(&plan, &mut disk, number, is_repair, &theirs, poster);
        // Whoever looks at the disk next finds it free.
        drop(disk);
        tell(poster);
        result
    })?;
    Ok(Running { progress, thread })
}

/// The window has something to show. If it has not looked for so long that there is no
/// room for another word, it will find all of it when it does.
fn tell(poster: Poster) {
    let _ = poster.post(0);
}

fn carry_out(
    plan: &Plan,
    disk: &mut OpenDisk,
    number: u32,
    is_repair: bool,
    progress: &Progress,
    poster: Poster,
) -> Result<Done, Failed> {
    let version = plan.version();
    let begins = match plan.way() {
        Way::Erase => format!("Installing DuffOS {version} on disk {number} (whole disk)"),
        Way::Beside(run) => {
            // The log is English, whatever the language is.
            let size = ENGLISH.size(run.bytes());
            format!("Installing DuffOS {version} on disk {number} (beside what is there, {size})")
        }
        Way::Repair(part) => format!("Repairing DuffOS on disk {number} (partition {part})"),
    };
    log(LogLevel::Info, &begins);
    let mut before: Option<Step> = None;
    let mut say = |step: Step, done: u64, all: u64| {
        let (from, to) = stretch(step, is_repair);
        let within = (done as u128 * (to - from) as u128).checked_div(all as u128).unwrap_or(0) as u32;
        let now = (step, from + within);
        if before != Some(step) {
            if let Some(line) = before.and_then(|before| finished(before, number, is_repair)) {
                log(LogLevel::Ok, &line);
            }
            before = Some(step);
            if step == Step::Boot {
                progress.may_stop.store(false, Ordering::Release);
            }
            test_line!("setup", "step: {}", Said::of(&step));
        } else if *progress.at.lock() == now {
            return;
        }
        *progress.at.lock() = now;
        tell(poster);
    };
    // Some computers have no variables to use while a system runs. Then the boot
    // manager makes the entry, when it is started for the first time.
    let is_offered = !matches!(boot::if_offered(boot::read("BootOrder")), Ok(None));
    let mut firmware = is_offered.then_some(Firmware);
    let result = install(
        disk,
        plan,
        &mut ThisSystem,
        &mut Tools {
            volumes: &mut volumes(),
            random: &mut || {
                let mut bytes = [0; 16];
                // Without random numbers they stay zeros, and the installation says so.
                let _ = random::fill(&mut bytes);
                bytes
            },
            firmware: firmware.as_mut().map(|firmware| firmware as &mut dyn Variables),
            say: &mut say,
            stop: &mut || progress.is_to_stop(),
        },
    );
    tell_the_log(&result, version, number, is_repair);
    result
}

/// What the log says when a step is over and the next one begins.
fn finished(step: Step, number: u32, is_repair: bool) -> Option<String> {
    Some(match step {
        Step::Prepare => format!("Made the volume of DuffOS on disk {number}"),
        Step::Compare if is_repair => format!("Compared the files of DuffOS on disk {number}"),
        Step::Compare => format!("Copied the files to disk {number} and compared their sums"),
        Step::Boot => format!("Wrote the files that start DuffOS to the EFI partition of disk {number}"),
        Step::Table => format!("Wrote the partition table of disk {number}"),
        Step::Copy | Step::Firmware => return None,
    })
}

/// Names everything that a volume has lost. The window has room for a few of them only.
fn tell_what_is_lost(repaired: &Repaired, number: u32) {
    let Repaired { damage, damaged, renamed, recovered_in } = repaired;
    log(LogLevel::Warn, &format!("The volume of DuffOS on disk {number} was damaged ({damage}); it is repaired"));
    for (places, what) in [(damaged, "is damaged, or something in it is gone"), (renamed, "has this name now")] {
        for path in &places.paths {
            log(LogLevel::Warn, &format!("Repaired: {path} {what}"));
        }
        if places.more > 0 {
            log(LogLevel::Warn, &format!("Repaired: {} more, each {what}", places.more));
        }
    }
    if let Some(folder) = recovered_in {
        log(LogLevel::Warn, &format!("Repaired: what has lost its folder is in {folder}"));
    }
}

fn tell_the_log(result: &Result<Done, Failed>, version: &str, number: u32, is_repair: bool) {
    let repaired = match result {
        Ok(done) => &done.repaired,
        Err(failed) => &failed.repaired,
    };
    if let Some(repaired) = repaired {
        tell_what_is_lost(repaired, number);
    }
    match result {
        Ok(done) => {
            match &done.entry {
                Entry::Made(entry) => {
                    log(LogLevel::Ok, &format!("Entered DuffOS into the firmware (Boot{entry:04X}, the first)"));
                }
                Entry::Refused(error) => {
                    log(LogLevel::Warn, &format!("The firmware did not take the entry for DuffOS: {error}"));
                }
                Entry::NotOffered => log(LogLevel::Info, "The firmware offers no entries; DuffOS has none there yet"),
            }
            let (what, files) = if is_repair { ("Repaired", "replaced") } else { ("Installed", "copied") };
            log(LogLevel::Ok, &format!("{what} DuffOS {version} on disk {number} ({} files {files})", done.files));
        }
        Err(failed) if failed.why == Why::Stopped => {
            log(LogLevel::Info, &format!("The installation on disk {number} was stopped. {}", Said::of(&failed.left)));
        }
        Err(failed) => {
            let failed = without_name(failed);
            log(LogLevel::Warn, &format!("DuffOS was not installed on disk {number}. {failed}"));
        }
    }
}

/// The same for the log, which everybody can read: on a computer with accounts what the files of
/// a user are called is his own affair.
fn without_name(failed: &Failed) -> Failed {
    let mut failed = failed.clone();
    if let Why::From(path, _) | Why::To(path, _) | Why::Differs(path) = &mut failed.why
        && users::has_accounts()
        && is_private(path)
    {
        *path = String::from("a file of a user");
    }
    failed
}
