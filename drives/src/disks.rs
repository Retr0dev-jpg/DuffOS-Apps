//! The disks of the computer.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::block::BlockError;
use duffos_fs::fat32::{Repair, report_text};
use duffos_sdk::disk::{self, Bus, Disk, OpenDisk};
use duffos_sdk::files;
use duffos_sdk::gui::icons::Icon;
use duffos_sdk::lang::{Moment, locale, tr};
use duffos_setup::{DiskView, SystemVolumes, look};

/// The disks as the system lists them, without what is only in memory.
pub fn all() -> Vec<Disk> {
    let disks = disk::list().unwrap_or_default();
    disks.into_iter().filter(|disk| disk.bus != Bus::Memory).collect()
}

/// The file systems that a disk is looked at with, and that volumes are made with.
pub fn volumes() -> SystemVolumes {
    SystemVolumes { clock: files::clock, report }
}

/// What a repair of a damaged FAT32 volume leaves there, in the language of whoever sits
/// here: a list of what has lost something.
fn report(repair: &Repair) -> String {
    let now = files::clock();
    let now = Moment { year: now.year, month: now.month, day: now.day, hour: now.hour, minute: now.minute };
    report_text(repair, &format!("{}, {}", locale().date_long(&now), locale().time(&now)), &|text| tr(text))
}

/// What is on a disk. Nothing is written, and it takes as long as the disk does.
pub fn look_at(disk: &Disk) -> Result<DiskView, BlockError> {
    look(&mut OpenDisk::new(disk), &mut volumes())
}

/// What a disk calls itself.
pub fn model_of(disk: &Disk) -> &str {
    if disk.name.is_empty() { tr("A disk without a name") } else { &disk.name }
}

/// What it calls itself, and how large it is.
pub fn name_of(disk: &Disk) -> String {
    format!("{} ({})", model_of(disk), locale().size(disk.sectors * 512))
}

/// How the disk is connected, and the number its maker has given it. Two disks of one kind
/// are told apart by that.
pub fn connection_of(disk: &Disk) -> String {
    let bus = match disk.bus {
        Bus::Sata => "SATA",
        Bus::Usb => "USB",
        Bus::Nvme => "NVMe",
        Bus::Memory | Bus::Other => "",
    };
    let words: Vec<&str> = [bus, &disk.serial].into_iter().filter(|word| !word.is_empty()).collect();
    words.join(", ")
}

/// Whether people carry it around. Many disks on a USB cable say that nothing can be taken out
/// of them, which is so, and they are taken along as a whole.
pub fn is_carried(disk: &Disk) -> bool {
    disk.removable || disk.bus == Bus::Usb
}

/// The picture that stands for it in a list.
pub fn icon_of(disk: &Disk) -> Icon {
    if is_carried(disk) { Icon::Stick } else { Icon::Disk }
}
