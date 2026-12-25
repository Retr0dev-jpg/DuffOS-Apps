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
use duffos_setup::{Done, Entry, Failed, Plan, Repaired, Step, Tools, Way, Why, install};

use crate::computer::ThisSystem;

/// An installation that is under way.
pub type Running = work::Running<Step, Result<Done, Failed>>;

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
    let first = if is_repair { Step::Compare } else { Step::Prepare };
    Running::start("installing", poster, first, !is_repair, move |progress| {
        let result = carry_out(&plan, &mut disk, number, is_repair, progress);
        // Whoever looks at the disk next finds it free.
        drop(disk);
        result
    })
}

fn carry_out(
    plan: &Plan,
    disk: &mut OpenDisk,
    number: u32,
    is_repair: bool,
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
    };
    log(LogLevel::Info, &begins);
    let mut before: Option<Step> = None;
    let mut say = |step: Step, done: u64, all: u64| {
        if before != Some(step) {
            if let Some(line) = before.and_then(|before| finished(before, number, is_repair)) {
                log(LogLevel::Ok, &line);
            }
            before = Some(step);
            if step == Step::Boot {
                progress.is_past_stopping();
            }
            test_line!("setup", "step: {}", Said::of(&step));
        }
        progress.is_at(step, work::within(stretch(step, is_repair), done, all));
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
