//! The installation itself, on a thread of its own: the window goes on answering
//! while it runs.

use alloc::format;
use alloc::string::String;

use drives::disks::volumes;
use drives::work::{self, Progress, WHOLE};
use duffos_explorer::is_private;
use duffos_sdk::boot::{self, Firmware, Variables};
use duffos_sdk::disk::OpenDisk;
use duffos_sdk::gui::window::Poster;
use duffos_sdk::lang::{ENGLISH, Said};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::{Error, random, test_line, users};
use duffos_setup::{Done, Entry, Failed, Lock, Plan, Repaired, Source, Step, Tools, Way, Why, install};

use crate::people::Whose;

/// An installation that is under way.
pub type Running = work::Running<Step, Result<Done, Failed>>;

/// What is done to the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Install,
    Repair,
    /// A repair that brings a newer version.
    Bring,
}

/// Where a step begins on the bar and where it ends. Copying and comparing take
/// nearly all of the time.
///
/// A repair that brings a newer version writes the boot files first, so that the system
/// that is there starts whatever happens later, and again at the end. `has_copied`: the
/// files are on the disk.
fn stretch(step: Step, job: Job, has_copied: bool) -> (u32, u32) {
    if job == Job::Bring {
        return match step {
            Step::Prepare => (0, 0),
            Step::Boot if has_copied => (950, 985),
            Step::Boot => (0, 40),
            Step::Table => (40, 50),
            Step::Copy => (50, 550),
            Step::Compare => (550, 950),
            Step::Firmware => (985, WHOLE),
        };
    }
    match step {
        Step::Prepare => (0, 50),
        Step::Copy => (50, 550),
        Step::Compare => (if job == Job::Repair { 0 } else { 550 }, 950),
        Step::Boot => (950, 970),
        Step::Table => (970, 985),
        Step::Firmware => (985, WHOLE),
    }
}

fn log(level: LogLevel, text: &str) {
    let _ = system::write_log(level, text);
}

/// Begins to do what the plan says, which was made for the files and settings of `whose`.
/// `disk` has the claims for it; they go back when the installation is over. A volume that the
/// plan says is encrypted has this `lock`. The window of `poster` hears of every step.
pub fn start(
    plan: Plan,
    whose: Whose,
    lock: Option<Lock>,
    mut disk: OpenDisk,
    number: u32,
    poster: Poster,
) -> Result<Running, Error> {
    let job = match plan.way() {
        Way::Repair(_) => Job::Repair,
        Way::Bring(_) => Job::Bring,
        Way::Erase | Way::Beside(_) => Job::Install,
    };
    let first = match job {
        Job::Install => Step::Prepare,
        Job::Repair => Step::Compare,
        Job::Bring => Step::Boot,
    };
    Running::start("installing", poster, first, job == Job::Install, move |progress| {
        let result = whose.of_this_system(|system| carry_out(&plan, lock.as_ref(), system, &mut disk, number, job, progress));
        // Whoever looks at the disk next finds it free, and its key is known to nobody here.
        drop((disk, lock));
        result
    })
}

fn carry_out(
    plan: &Plan,
    lock: Option<&Lock>,
    system: &mut dyn Source,
    disk: &mut OpenDisk,
    number: u32,
    job: Job,
    progress: &Progress<Step>,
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
        Way::Bring(part) => {
            let newer = plan.brings().unwrap_or_default();
            format!("Repairing DuffOS {version} on disk {number} (partition {part}), and bringing version {newer}")
        }
    };
    log(LogLevel::Info, &if lock.is_some() { format!("{begins}, encrypted") } else { begins });
    let mut before: Option<Step> = None;
    let mut has_copied = false;
    let mut say = |step: Step, done: u64, all: u64| {
        has_copied |= step == Step::Copy;
        if before != Some(step) {
            if let Some(line) = before.and_then(|before| finished(before, number, job)) {
                log(LogLevel::Ok, &line);
            }
            before = Some(step);
            if step == Step::Boot {
                progress.is_past_stopping();
            }
            test_line!("setup", "step: {}", Said::of(&step));
        }
        progress.is_at(step, work::within(stretch(step, job, has_copied), done, all));
    };
    // Some computers have no variables to use while a system runs. Then the boot
    // manager makes the entry, when it is started for the first time.
    let is_offered = !matches!(boot::if_offered(boot::read("BootOrder")), Ok(None));
    let mut firmware = is_offered.then_some(Firmware);
    let result = install(
        disk,
        plan,
        system,
        &mut Tools {
            volumes: &mut volumes(),
            random: &mut || {
                let mut bytes = [0; 16];
                // Without random numbers they stay zeros, and the installation says so.
                let _ = random::fill(&mut bytes);
                bytes
            },
            lock,
            firmware: firmware.as_mut().map(|firmware| firmware as &mut dyn Variables),
            say: &mut say,
            stop: &mut || progress.is_to_stop(),
        },
    );
    tell_the_log(&result, version, number, job);
    result
}

/// What the log says when a step is over and the next one begins.
fn finished(step: Step, number: u32, job: Job) -> Option<String> {
    Some(match step {
        Step::Prepare => format!("Made the volume of DuffOS on disk {number}"),
        Step::Compare if job == Job::Repair => format!("Compared the files of DuffOS on disk {number}"),
        Step::Compare => format!("Copied the files to disk {number} and compared their sums"),
        Step::Boot => format!("Wrote the files that start DuffOS to the EFI partition of disk {number}"),
        Step::Table => format!("Wrote the partition table of disk {number}"),
        Step::Copy | Step::Firmware => return None,
    })
}

/// Names everything that a volume has lost, but for the files of users ([`in_log`]). The window
/// has room for a few of them only.
fn tell_what_is_lost(repaired: &Repaired, number: u32) {
    let Repaired { damage, damaged, renamed, recovered_in } = repaired;
    log(LogLevel::Warn, &format!("The volume of DuffOS on disk {number} was damaged ({damage}); it is repaired"));
    for (places, what) in [(damaged, "is damaged, or something in it is gone"), (renamed, "has this name now")] {
        for path in &places.paths {
            log(LogLevel::Warn, &format!("Repaired: {} {what}", in_log(path)));
        }
        if places.more > 0 {
            log(LogLevel::Warn, &format!("Repaired: {} more, each {what}", places.more));
        }
    }
    if let Some(folder) = recovered_in {
        log(LogLevel::Warn, &format!("Repaired: what has lost its folder is in {folder}"));
    }
}

fn tell_the_log(result: &Result<Done, Failed>, version: &str, number: u32, job: Job) {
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
            let (what, files) = if job != Job::Install { ("Repaired", "replaced") } else { ("Installed", "copied") };
            log(LogLevel::Ok, &format!("{what} DuffOS {version} on disk {number} ({} files {files})", done.files));
            if let Some(newer) = &done.brought {
                log(LogLevel::Ok, &format!("DuffOS {newer} is on disk {number} as well, and its next start tries it"));
            }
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

/// The same for the log.
fn without_name(failed: &Failed) -> Failed {
    let mut failed = failed.clone();
    if let Why::From(path, _) | Why::To(path, _) | Why::Differs(path) = &mut failed.why {
        *path = String::from(in_log(path));
    }
    failed
}

/// What the log calls a file, which everybody can read: on a computer with accounts what the files
/// of a user are called is his own affair.
fn in_log(path: &str) -> &str {
    if users::has_accounts() && is_private(path) { "a file of a user" } else { path }
}
