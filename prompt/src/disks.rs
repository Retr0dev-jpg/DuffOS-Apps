//! Test builds of the system only: the commands `crash disks ...`, which use the disks
//! as such, past the file system.
//!
//! * `crash disks`: the disks there are, and which of them this start came from,
//! * `crash disks refused <disk>`: asks for everything that is not given, on a disk that
//!   nobody uses,
//! * `crash disks write <disk> <first> <sectors>`: claims these sectors, fills them and
//!   reads them again,
//! * `crash disks hold <disk> <first> <sectors>`: claims them and keeps them until this
//!   program ends,
//! * `crash disks take <disk> <first> <sectors>`: the same, and has the volumes closed that are
//!   open there,
//! * `crash disks scratch <disk> <first> <sectors>`: the same, and writes to the first of them,
//! * `crash disks busy <disk> <first> <sectors>`: claims them and writes to them without
//!   an end, until the disk is gone or this program is,
//! * `crash disks exchanged <disk> <folder>`: reads the disk until it is gone, and again by
//!   the same number when the folder is there, which is on the disk that comes after it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use duffos_fs::block::{BlockDevice, BlockError, Partition, SECTOR_SIZE};
use duffos_fs::gpt::Table;
use duffos_sdk::abi::{call, disk as abi};
use duffos_sdk::boot::{self, SecureBoot};
use duffos_sdk::disk::{self, Bus, Disk, MAX_CLAIMS, OpenDisk};
use duffos_sdk::lang::Said;
use duffos_sdk::{Error, fs, sys, time};
use duffos_shell::Env;

use crate::Session;

/// Carries out what comes behind `crash disks`.
pub fn command(words: &str, session: &mut Session) {
    let words: Vec<&str> = words.split_whitespace().collect();
    let numbers: Option<Vec<u64>> = words.iter().skip(1).map(|word| word.parse().ok()).collect();
    let answer = match (words.first().copied(), numbers.as_deref()) {
        (None, _) => list(),
        (Some("exchanged"), _) => exchanged(&words[1..], session),
        (Some("refused"), Some(&[number])) => find(number).and_then(|disk| refused(&disk)),
        (Some("write"), Some(&[number, first, sectors])) => find(number).and_then(|disk| write(&disk, first, sectors)),
        (Some("hold"), Some(&[number, first, sectors])) => find(number).and_then(|disk| hold(&disk, first, sectors)),
        (Some("take"), Some(&[number, first, sectors])) => find(number).and_then(|disk| take(&disk, first, sectors, false)),
        (Some("scratch"), Some(&[number, first, sectors])) => find(number).and_then(|disk| take(&disk, first, sectors, true)),
        (Some("busy"), Some(&[number, first, sectors])) => {
            session.print("Writing without an end.\n");
            find(number).and_then(|disk| busy(&disk, first, sectors))
        }
        _ => Err("there is no such test".into()),
    };
    session.print(&answer.unwrap_or_else(|error| format!("crash disks: {error}\n")));
}

fn words(error: Error) -> String {
    error.message().into()
}

/// What went wrong with a disk, in words.
fn disk_words(error: BlockError) -> String {
    error.to_string()
}

fn find(number: u64) -> Result<Disk, String> {
    let disks = disk::list().map_err(words)?;
    disks.into_iter().find(|disk| u64::from(disk.number) == number).ok_or_else(|| "there is no such disk".into())
}

fn list() -> Result<String, String> {
    let mut text = String::new();
    for disk in disk::list().map_err(words)? {
        let bus = match disk.bus {
            Bus::Sata => "SATA",
            Bus::Usb => "USB",
            Bus::Nvme => "NVMe",
            Bus::Memory => "memory",
            Bus::Other => "another way",
        };
        text.push_str(&format!(
            "Disk {}: \"{}\" ({:?}), {bus}, {} sectors, {} bytes each on the disk",
            disk.number, disk.name, disk.serial, disk.sectors, disk.sector_bytes
        ));
        for (is, says) in [
            (disk.removable, "removable"),
            (disk.started_from, "started from here"),
            (disk.holds_root, "with the system"),
            (disk.is_write_protected, "write-protected"),
        ] {
            if is {
                text.push_str(&format!(", {says}"));
            }
        }
        text.push('\n');
    }
    let info = boot::info().map_err(words)?;
    let from = match (info.disk, info.partition) {
        (Some(disk), Some(at)) => {
            format!("partition {} of disk {disk}, sectors {} to {}", at.number, at.first, at.first + at.sectors - 1)
        }
        (Some(disk), None) => format!("disk {disk}"),
        (None, _) => "no disk with a driver".into(),
    };
    let root = info.root.map_or("nowhere".into(), |root| format!("partition {} of disk {} ({})", root.partition, root.disk, root.guid));
    text.push_str(&format!("Started from {from}; the system is on {root}.\n"));
    let secure = match info.secure_boot {
        SecureBoot::NotOffered => "not offered",
        SecureBoot::Off => "off",
        SecureBoot::On => "on",
        SecureBoot::SetupMode => "in setup mode",
    };
    text.push_str(&format!("Secure Boot: {secure}; live: {}; safe: {}.\n", info.live, info.safe));
    Ok(text)
}

/// Bytes that no two sectors have in common, and that are different the next time.
fn pattern(first: u64, bytes: usize, round: u8) -> Vec<u8> {
    let byte = |index: usize| {
        let lba = first + (index / SECTOR_SIZE) as u64;
        (index as u8).wrapping_mul(7) ^ lba as u8 ^ (lba >> 8) as u8 ^ round
    };
    (0..bytes).map(byte).collect()
}

fn claimed(disk: &Disk, first: u64, sectors: u64) -> Result<OpenDisk, String> {
    let mut open = OpenDisk::new(disk);
    open.claim(first, sectors).map_err(words)?;
    Ok(open)
}

fn write(disk: &Disk, first: u64, sectors: u64) -> Result<String, String> {
    let open = claimed(disk, first, sectors)?;
    // As a file system would see it, with sector 0 where the claim begins.
    let mut part = Partition::new(open, first, sectors).map_err(disk_words)?;
    let bytes = sectors as usize * SECTOR_SIZE;
    let data = pattern(first, bytes, 1);
    part.write(0, &data).map_err(disk_words)?;
    part.flush().map_err(disk_words)?;
    let mut found = vec![0; bytes];
    part.read(0, &mut found).map_err(disk_words)?;
    Ok(if found == data {
        format!("{sectors} sectors from {first} on disk {} hold what was written.\n", disk.number)
    } else {
        "WHAT IS READ IS NOT WHAT WAS WRITTEN.\n".into()
    })
}

fn hold(disk: &Disk, first: u64, sectors: u64) -> Result<String, String> {
    // Never dropped, so it is up to the system to take it back.
    core::mem::forget(claimed(disk, first, sectors)?);
    Ok("They are this program's until it ends.\n".into())
}

fn take(disk: &Disk, first: u64, sectors: u64, writes: bool) -> Result<String, String> {
    let mut open = OpenDisk::take(disk, &[(first, sectors)]).map_err(|why| Said::of(&why).to_string())?;
    if writes {
        open.write(first, &pattern(first, SECTOR_SIZE, 1)).and_then(|()| open.flush()).map_err(disk_words)?;
    }
    core::mem::forget(open);
    Ok(format!("They are this program's until it ends, and {}.\n", if writes { "one was written to" } else { "nothing was written" }))
}

fn busy(disk: &Disk, first: u64, sectors: u64) -> Result<String, String> {
    let mut open = claimed(disk, first, sectors)?;
    let mut round = 0u8;
    let error = loop {
        round = round.wrapping_add(1);
        let data = pattern(first, sectors as usize * SECTOR_SIZE, round);
        if let Err(error) = open.write(first, &data).and_then(|()| open.flush()) {
            break error;
        }
    };
    let again = open.claim(first, sectors).map_err(words);
    open.release();
    Ok(format!(
        "It ended with: {error}. Claiming it again: {}.\n",
        again.err().unwrap_or_else(|| "IT WAS GIVEN TO ME TWICE".into())
    ))
}

/// The number of a disk is given to another one. This program means the one that it has seen
/// in the list until it looks at that again.
fn exchanged(words: &[&str], session: &mut Session) -> Result<String, String> {
    const PAUSE_MS: u64 = 50;
    let &[number, folder] = words else {
        return Err("this needs a disk and a folder".into());
    };
    let number = number.parse().map_err(|_| "the disk is a number")?;
    let mut disk = OpenDisk::new(&find(number)?);
    let mut sector = [0; SECTOR_SIZE];
    let pause = || time::sleep_ms(PAUSE_MS).map_err(self::words);
    session.print("Reading until it is gone.\n");
    let gone = loop {
        if let Err(error) = disk.read(0, &mut sector) {
            break error;
        }
        pause()?;
    };
    session.print(&format!("It ended with: {gone}.\n"));
    while !fs::exists(folder) {
        pause()?;
    }
    let mut read = |disk: &mut OpenDisk| match disk.read(0, &mut sector) {
        Ok(()) => "it is read".into(),
        Err(error) => disk_words(error),
    };
    let unasked = read(&mut disk);
    let claimed = disk.claim(0, 8).map_or_else(self::words, |()| "IT WAS GIVEN TO ME".into());
    let asked = read(&mut OpenDisk::new(&find(number)?));
    Ok(format!(
        "Another one has the number {number}. Reading: {unasked}. Claiming: {claimed}. After looking at the list: {asked}.\n"
    ))
}

/// How many answers were as they should be, and what was asked where they were not.
#[derive(Default)]
pub struct Answers {
    pub count: u32,
    pub right: u32,
    pub wrong: String,
}

impl Answers {
    pub fn expect(&mut self, what: &str, answer: Result<u64, Error>, expected: Result<u64, Error>) {
        self.count += 1;
        if answer == expected {
            self.right += 1;
        } else {
            self.wrong.push_str(&format!("WRONG: {what}: {answer:?} instead of {expected:?}\n"));
        }
    }
}

/// Makes a system call. The addresses among the arguments are of bytes that nobody uses
/// at the same time, or such that the system refuses.
pub fn ask(number: u64, arguments: [u64; 6]) -> Result<u64, Error> {
    // SAFETY: see above; everybody who calls this hands over such addresses.
    unsafe { sys::ask(number, arguments) }
}

/// An address of the kernel.
pub const OF_THE_KERNEL: u64 = 0xFFFF_8000_0000_0000;

fn refused(disk: &Disk) -> Result<String, String> {
    if disk.holds_root || disk.sectors < 4096 {
        return Err("this needs a disk that nobody uses, of two megabytes at least".into());
    }
    let mut answers = Answers::default();
    ask_for_no_sectors(&mut answers, disk);
    ask_without_a_claim(&mut answers, disk);
    ask_beside_a_claim(&mut answers, disk)?;
    ask_for_the_system(&mut answers)?;
    let Answers { count, right, wrong } = answers;
    Ok(format!("{wrong}{right} of {count} answers are right.\n"))
}

/// Reading: disks that there are not, sectors that there are not, lengths that make no
/// sense, and memory that is not this program's.
fn ask_for_no_sectors(answers: &mut Answers, disk: &Disk) {
    let mut bytes = vec![0xA5u8; 1024];
    let (at, len) = sys::span_mut(&mut bytes);
    let number = u64::from(disk.number);
    let end = disk.sectors;
    let last = abi::MAX_BYTES as u64;
    for (what, arguments, expected) in [
        ("a disk that is not there", [99, 0, at, len], Error::NoSuchDevice),
        ("the last disk there could be", [u64::MAX, 0, at, len], Error::NoSuchDevice),
        ("the sector behind the last", [number, end, at, 512], Error::DiskOutOfRange),
        ("the last sector and one more", [number, end - 1, at, len], Error::DiskOutOfRange),
        ("the last sector there could be", [number, u64::MAX, at, len], Error::DiskOutOfRange),
        ("a part of a sector", [number, 0, at, 100], Error::BadArgument),
        ("a sector and a part of one", [number, 0, at, 513], Error::BadArgument),
        ("more than one call reads", [number, 0, at, last + 512], Error::BadArgument),
        ("sectors into the kernel", [number, 0, OF_THE_KERNEL, len], Error::BadAddress),
        ("sectors to nowhere", [number, 0, 0, len], Error::BadAddress),
        ("sectors over my own code", [number, 0, command as fn(&str, &mut Session) as usize as u64, len], Error::BadAddress),
    ] {
        let [disk, first, buffer, length] = arguments;
        answers.expect(what, ask(call::DISK_READ, [disk, first, buffer, length, 0, 0]), Err(expected));
    }
    answers.expect("reading with a fifth value", ask(call::DISK_READ, [number, 0, at, len, 1, 0]), Err(Error::BadArgument));
    answers.expect("reading nothing", ask(call::DISK_READ, [number, 0, at, 0, 0, 0]), Ok(0));
    let untouched = bytes.iter().all(|&byte| byte == 0xA5);
    answers.expect("whether something was read", Ok(untouched.into()), Ok(1));

    let record = size_of::<duffos_sdk::abi::DiskRecord>() as u64;
    let count = disk::list().map_or(0, |disks| disks.len() as u64);
    let mut little = [0xA5u8; 8];
    let (little_at, little_len) = sys::span_mut(&mut little);
    answers.expect("a list without room for it", ask(call::DISK_LIST, [little_at, little_len, 0, 0, 0, 0]), Ok(count * record));
    answers.expect("whether a part of it was written", Ok((little == [0xA5; 8]).into()), Ok(1));
    answers.expect("the list into the kernel", ask(call::DISK_LIST, [OF_THE_KERNEL, 1 << 16, 0, 0, 0, 0]), Err(Error::BadAddress));
    answers.expect("the start into the kernel", ask(call::BOOT_INFO, [OF_THE_KERNEL, 8, 0, 0, 0, 0]), Err(Error::BadAddress));
    let record = size_of::<duffos_sdk::abi::BootInfo>() as u64;
    answers.expect("the next start with a second value", ask(call::BOOT_NEXT, [0, 1, 0, 0, 0, 0]), Err(Error::BadArgument));
    for what in [7, 1 << 32, u64::MAX] {
        answers.expect("the next start does what nobody knows", ask(call::BOOT_NEXT, [what, 0, 0, 0, 0, 0]), Err(Error::BadArgument));
    }
    answers.expect("the first bytes about the start", ask(call::BOOT_INFO, [little_at, little_len, 0, 0, 0, 0]), Ok(record));
}

/// Claims that make no sense, and what needs one without it.
fn ask_without_a_claim(answers: &mut Answers, disk: &Disk) {
    let mut bytes = [0u8; 512];
    let (at, len) = sys::span_mut(&mut bytes);
    let number = u64::from(disk.number);
    let end = disk.sectors;
    for (what, arguments, expected) in [
        ("claiming a disk that is not there", [99, 0, 8], Error::NoSuchDevice),
        ("claiming nothing", [number, 0, 0], Error::BadArgument),
        ("claiming more than there is", [number, 0, end + 8], Error::DiskOutOfRange),
        ("claiming what is behind the end", [number, end, 8], Error::DiskOutOfRange),
        ("claiming without an end", [number, 8, u64::MAX - 7], Error::DiskOutOfRange),
    ] {
        let [disk, first, sectors] = arguments;
        answers.expect(what, ask(call::DISK_CLAIM, [disk, first, sectors, 0, 0, 0]), Err(expected));
    }
    // One flag is there.
    for flags in [abi::CLOSE_VOLUMES << 1, u64::MAX] {
        answers.expect("claiming with what nobody knows", ask(call::DISK_CLAIM, [number, 0, 8, flags, 0, 0]), Err(Error::BadArgument));
    }
    // A sector of a disk is all or nothing.
    if disk.sector_bytes as usize > SECTOR_SIZE {
        answers.expect("claiming a part of a sector", ask(call::DISK_CLAIM, [number, 8, 1, 0, 0, 0]), Err(Error::BadArgument));
        answers.expect("claiming from within a sector", ask(call::DISK_CLAIM, [number, 1, 8, 0, 0, 0]), Err(Error::BadArgument));
    }
    for claim in [0, u64::MAX] {
        answers.expect("writing without a claim", ask(call::DISK_WRITE, [claim, 0, at, len, 0, 0]), Err(Error::BadHandle));
        answers.expect("flushing without a claim", ask(call::DISK_FLUSH, [claim, 0, 0, 0, 0, 0]), Err(Error::BadHandle));
        answers.expect("giving back what I do not have", ask(call::DISK_RELEASE, [claim, 0, 0, 0, 0, 0]), Err(Error::BadHandle));
    }
}

/// Writing beside what was claimed, claiming it twice, and too many claims.
fn ask_beside_a_claim(answers: &mut Answers, disk: &Disk) -> Result<(), String> {
    /// The claim, which begins and ends with a sector of every disk.
    const FIRST: u64 = 1024;
    const SECTORS: u64 = 16;
    const MANY: usize = 32 * SECTOR_SIZE;

    let number = u64::from(disk.number);
    let mut before = vec![0; MANY];
    let mut open = OpenDisk::new(disk);
    open.read(FIRST - 8, &mut before).map_err(disk_words)?;

    let claim = ask(call::DISK_CLAIM, [number, FIRST, SECTORS, 0, 0, 0]).map_err(words)?;
    for (what, first, sectors) in [
        ("claiming it twice", FIRST, SECTORS),
        ("claiming the end of it", FIRST + 8, SECTORS),
        ("claiming the beginning of it", FIRST - 8, SECTORS),
        ("claiming it and what is around it", FIRST - 8, SECTORS + 16),
        ("claiming the whole disk", 0, disk.sectors / 8 * 8),
    ] {
        answers.expect(what, ask(call::DISK_CLAIM, [number, first, sectors, 0, 0, 0]), Err(Error::InUse));
    }

    let data = vec![0xEEu8; MANY];
    let (at, _) = sys::span(&data);
    let sector = SECTOR_SIZE as u64;
    for (what, arguments, expected) in [
        ("writing before the claim", [FIRST - 1, at, sector], Error::NotAllowed),
        ("writing behind the claim", [FIRST + SECTORS, at, sector], Error::NotAllowed),
        ("writing into the claim from before it", [FIRST - 1, at, 2 * sector], Error::NotAllowed),
        ("writing out of the claim", [FIRST + SECTORS - 1, at, 2 * sector], Error::NotAllowed),
        ("writing more than the claim", [FIRST, at, (SECTORS + 1) * sector], Error::NotAllowed),
        ("writing behind the end of the disk", [disk.sectors, at, sector], Error::DiskOutOfRange),
        ("writing to the last sector there could be", [u64::MAX, at, sector], Error::DiskOutOfRange),
        ("writing a part of a sector", [FIRST, at, 100], Error::BadArgument),
        ("writing more than one call writes", [FIRST, at, abi::MAX_BYTES as u64 + sector], Error::BadArgument),
        ("writing what the kernel has", [FIRST, OF_THE_KERNEL, sector], Error::BadAddress),
        ("writing what nobody has", [FIRST, 0, sector], Error::BadAddress),
    ] {
        let [first, data, length] = arguments;
        answers.expect(what, ask(call::DISK_WRITE, [claim, first, data, length, 0, 0]), Err(expected));
    }
    // The SDK knows the claims of its own, and that one is none of them.
    answers.expect(
        "the SDK writing without a claim",
        Ok((open.write(FIRST, &data[..SECTOR_SIZE]) == Err(BlockError::OutOfRange)).into()),
        Ok(1),
    );
    let mut after = vec![0; MANY];
    open.read(FIRST - 8, &mut after).map_err(disk_words)?;
    answers.expect("whether something was written", Ok((before == after).into()), Ok(1));

    // Two that follow each other are two.
    let next = ask(call::DISK_CLAIM, [number, FIRST + SECTORS, SECTORS, 0, 0, 0]).map_err(words)?;
    answers.expect(
        "writing to the next one by the first",
        ask(call::DISK_WRITE, [claim, FIRST + SECTORS, at, sector, 0, 0]),
        Err(Error::NotAllowed),
    );
    answers.expect("giving the next one back", ask(call::DISK_RELEASE, [next, 0, 0, 0, 0, 0]), Ok(0));
    answers.expect("giving it back again", ask(call::DISK_RELEASE, [next, 0, 0, 0, 0, 0]), Err(Error::BadHandle));
    answers.expect("writing after giving it back", ask(call::DISK_WRITE, [next, FIRST + SECTORS, at, sector, 0, 0]), Err(Error::BadHandle));

    // One claim is there already.
    let more: Vec<u64> = (1..MAX_CLAIMS as u64)
        .map_while(|index| ask(call::DISK_CLAIM, [number, FIRST + 64 * index, 8, 0, 0, 0]).ok())
        .collect();
    answers.expect("the claims a program can have", Ok(more.len() as u64 + 1), Ok(MAX_CLAIMS as u64));
    answers.expect("one more", ask(call::DISK_CLAIM, [number, 0, 8, 0, 0, 0]), Err(Error::TooManyOpen));
    for claim in more.into_iter().chain([claim]) {
        answers.expect("giving one back", ask(call::DISK_RELEASE, [claim, 0, 0, 0, 0, 0]), Ok(0));
    }
    // What was refused has not been kept.
    let whole = ask(call::DISK_CLAIM, [number, 0, disk.sectors / 8 * 8, 0, 0, 0]);
    answers.expect("claiming a disk that nobody uses", whole.map(|_| 0), Ok(0));
    if let Ok(whole) = whole {
        answers.expect("giving it all back", ask(call::DISK_RELEASE, [whole, 0, 0, 0, 0, 0]), Ok(0));
    }
    Ok(())
}

/// The disk the system runs from: its volume is nobody's, and its partition table can be
/// claimed.
fn ask_for_the_system(answers: &mut Answers) -> Result<(), String> {
    let root = boot::info().map_err(words)?.root.ok_or("the system has no volume")?;
    let disk = find(root.disk.into())?;
    let mut open = OpenDisk::new(&disk);
    let table = Table::read(&mut open).map_err(|error| error.to_string())?;
    let volume = table.partitions().iter().find(|partition| partition.number == root.partition);
    let volume = volume.ok_or("the partition table does not have the volume")?;
    let own = u64::from(disk.sector_bytes) / SECTOR_SIZE as u64;
    let (first, sectors) = (volume.first_lba, volume.sectors());
    answers.expect("whether it is the volume", Ok((volume.unique_guid == root.guid).into()), Ok(1));
    for (what, first, sectors) in [
        ("claiming the volume of the system", first, sectors),
        ("claiming its first sector", first, own),
        ("claiming its last sector", first + sectors - own, own),
        ("claiming what is before it as well", first - own, 2 * own),
        ("claiming the whole disk of the system", 0, disk.sectors),
    ] {
        answers.expect(what, ask(call::DISK_CLAIM, [root.disk.into(), first, sectors, 0, 0, 0]), Err(Error::InUse));
    }
    // Nothing is changed by it: each sector gets what is in it.
    let mut sector = vec![0; own as usize * SECTOR_SIZE];
    open.claim(own, own).map_err(words)?;
    let same = open.read(own, &mut sector).and_then(|()| open.write(own, &sector)).and_then(|()| open.flush());
    answers.expect("writing to the partition table", Ok(same.is_ok().into()), Ok(1));
    Ok(())
}
