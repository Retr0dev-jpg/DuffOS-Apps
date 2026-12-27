//! What is done to a disk, on a thread of its own, and what the log says of it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use drives::disks::{self, volumes};
use drives::work::{self, Progress, WHOLE};
use duffos_disks::{Change, Failed, Made, NewVolume, Plan, Step, Tools, Why, Writing, carry_out, make_image, write_image};
use duffos_fs::VolumeKind;
use duffos_sdk::disk::{Disk, NotTaken, OpenDisk};
use duffos_sdk::gui::window::Poster;
use duffos_sdk::lang::ENGLISH;
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::volumes as system_volumes;
use duffos_sdk::{Error, random, test_line};

use crate::image::{ImageFile, NewImage};

/// Something that somebody has agreed to.
pub enum Job {
    Change(Plan),
    /// An image goes to the disk.
    Write(Writing, ImageFile),
    /// One is made of it.
    Read(NewImage),
}

/// Why nothing came of it, or not all.
pub enum NotDone {
    /// The system did not give the parts of the disk that it takes.
    Refused(NotTaken),
    Failed(Failed),
}

/// One that is under way. An image that was made says what is missing in it.
pub type Running = work::Running<Step, Result<Option<Made>, NotDone>>;

/// Where a step begins on the bar and where it ends. Making a volume takes nearly all of the
/// time of a change; an image is written, and read once more.
fn stretch(step: Step, is_image: bool) -> (u32, u32) {
    match step {
        Step::Prepare => (0, 20),
        Step::Volume => (20, 950),
        Step::Table => (950, WHOLE),
        Step::Write => (20, 560),
        Step::Compare => (560, 980),
        Step::Finish => (980, WHOLE),
        // What comes after the first time is a bar of its own: nobody knows before how much
        // that will be.
        Step::Read | Step::Again if is_image => (0, WHOLE),
        Step::Read | Step::Again => (0, 0),
    }
}

/// Begins. `takes` are the parts of the disk that nobody else may use meanwhile, each by its
/// first sector and how many it has. The window of `poster` hears of every step.
pub fn start(job: Job, disk: Disk, takes: Vec<(u64, u64)>, poster: Poster) -> Result<Running, Error> {
    let first = if matches!(job, Job::Read(_)) { Step::Read } else { Step::Prepare };
    Running::start("changing a disk", poster, first, true, move |progress| {
        // Here and not in the window: a volume that is closed for it is written out first, and
        // a slow stick takes its time for that.
        let open = take(&disk, &takes).map_err(NotDone::Refused)?;
        run(job, &disk, open, progress).map_err(NotDone::Failed)
    })
}

/// Asks the system for the parts of the disk.
fn take(disk: &Disk, takes: &[(u64, u64)]) -> Result<OpenDisk, NotTaken> {
    // While somebody was asked, another one can have got its number.
    if !disks::all().contains(disk) {
        return Err(NotTaken { error: Error::DiskRemoved, by: None });
    }
    OpenDisk::take(disk, takes)
}

fn log(level: LogLevel, text: &str) {
    let _ = system::write_log(level, text);
}

/// What the log calls it. Everybody can read the log, so it has no names: neither those of
/// files nor those that somebody gives to a volume.
struct Words {
    begins: String,
    done: String,
    not_done: String,
}

fn words(job: &Job, disk: &Disk) -> Words {
    let number = disk.number;
    let kind = |volume: &NewVolume| match volume.kind {
        VolumeKind::Fat32 => "FAT32",
        VolumeKind::Duff => "DuffFS",
    };
    // The log is English, whatever the language is.
    let size = |sectors: u64| ENGLISH.size(sectors * 512);
    let (doing, done, not) = match job {
        Job::Change(plan) => match plan.change() {
            Change::Format { number: part, volume } => {
                let what = format!("partition {part} of disk {number} with {}", kind(volume));
                (format!("Formatting {what}"), format!("Formatted {what}"), format!("Partition {part} of disk {number} was not formatted"))
            }
            Change::Delete { number: part } => (
                format!("Deleting partition {part} of disk {number}"),
                format!("Deleted partition {part} of disk {number}"),
                format!("Partition {part} of disk {number} was not deleted"),
            ),
            Change::New { run, volume } => {
                let what = format!("a partition of {} with {} on disk {number}", size(run.sectors), kind(volume));
                (format!("Making {what}"), format!("Made {what}"), format!("The new partition on disk {number} was not made"))
            }
            Change::Table { volume } => {
                let what = volume.as_ref().map_or("no partition".into(), |volume| format!("one partition with {}", kind(volume)));
                (
                    format!("Making a new partition table on disk {number}, with {what}"),
                    format!("Made a new partition table on disk {number}, with {what}"),
                    format!("Disk {number} has no new partition table"),
                )
            }
            Change::Mend => {
                let what = format!("the partition table of disk {number}");
                (format!("Repairing {what}"), format!("Repaired {what}"), format!("The partition table of disk {number} was not repaired"))
            }
        },
        Job::Write(plan, _) => {
            let what = format!("an image of {} to disk {number}", ENGLISH.size(plan.bytes()));
            (format!("Writing {what}"), format!("Wrote {what} and compared it"), format!("The image was not written to disk {number}"))
        }
        Job::Read(_) => {
            let what = format!("an image of disk {number} ({})", size(disk.sectors));
            (format!("Making {what}"), format!("Made {what}"), format!("No image was made of disk {number}"))
        }
    };
    Words { begins: doing, done, not_done: not }
}

fn run(job: Job, disk: &Disk, mut open: OpenDisk, progress: &Progress<Step>) -> Result<Option<Made>, Failed> {
    let words = words(&job, disk);
    log(LogLevel::Info, &words.begins);
    let is_change = matches!(job, Job::Change(_));
    let new_volume = match &job {
        Job::Change(plan) if plan.change().volume().is_some() => Some(plan.first_sector()),
        _ => None,
    };
    let mut before = None;
    let mut say = |step: Step, done: u64, all: u64| {
        if before.replace(step) != Some(step) {
            test_line!("disks", "step: {}", duffos_sdk::lang::Said::of(&step));
        }
        if step == Step::Finish {
            progress.is_past_stopping();
        }
        progress.is_at(step, work::within(stretch(step, !is_change), done, all));
    };
    let mut volumes = volumes();
    let mut random = || {
        let mut bytes = [0; 16];
        // Without random numbers they stay zeros, and whoever wants them says so.
        let _ = random::fill(&mut bytes);
        bytes
    };
    let mut stop = || {
        let is_to_stop = progress.is_to_stop();
        // A change is asked once, before it writes anything. A partition is not left half made.
        if is_change && !is_to_stop {
            progress.is_past_stopping();
        }
        is_to_stop
    };
    let mut tools = Tools { volumes: &mut volumes, random: &mut random, say: &mut say, stop: &mut stop };
    let result = match job {
        Job::Change(plan) => carry_out(&mut open, &plan, &mut tools).map(|()| None),
        Job::Write(plan, mut image) => write_image(&mut open, &plan, &mut image, &mut tools).map(|()| None),
        Job::Read(mut image) => make_image(&mut open, &mut image, &mut tools).map(Some),
    };
    // Whoever looks at the disk next finds it free. The system looks at it anew then.
    drop(open);
    match &result {
        Ok(Some(made)) if !made.missing.is_nothing() => log(LogLevel::Warn, &not_whole(&words.done, made)),
        Ok(_) => log(LogLevel::Ok, &words.done),
        Err(failed) if failed.why == Why::Stopped => log(LogLevel::Info, &format!("{}. {failed}", words.not_done)),
        Err(failed) => log(LogLevel::Warn, &format!("{}. {failed}", words.not_done)),
    }
    if let Some(first) = new_volume.filter(|_| result.is_ok()) {
        open_volume(disk.number, first);
    }
    result
}

/// What the log says of an image that is not whole.
fn not_whole(done: &str, made: &Made) -> String {
    let missing = &made.missing;
    let first = missing.places().first().map_or(String::new(), |place| format!(", the first one is sector {}", place.first));
    let ended = made.ended.map_or(String::new(), |why| format!(". {}", duffos_sdk::lang::Said::of(&why)));
    format!(
        "{done}. {} of {} sectors are missing in it, {} places could not be read{first}{ended}",
        missing.sectors(),
        missing.on_disk(),
        missing.places().len()
    )
}

/// Opens a volume that was just made: whoever makes one wants to put something on it.
fn open_volume(disk: u32, first: u64) {
    let volumes = system_volumes::list().unwrap_or_default();
    let new = volumes.iter().find(|volume| volume.disk == disk && volume.first_sector == first);
    if let Some(volume) = new.filter(|volume| volume.can_be_opened())
        && let Err(error) = system_volumes::open(volume.id)
    {
        // It is there all the same, and can be opened like any other.
        test_line!("disks", "the new volume was not opened: {}", error.message());
    }
}
