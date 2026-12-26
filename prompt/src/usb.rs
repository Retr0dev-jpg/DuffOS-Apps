//! Test builds of the system only: the commands `crash usb ...`, which use a device on the USB as
//! a program does that drives one itself. The device is `echo` of the USB lab
//! (`xtask/src/usblab/echo.rs` in the repository of the system).
//!
//! * `crash usb`: the interfaces there are, and who has them,
//! * `crash usb echo <device> <bytes>`: takes the first interface, sends it so much and reads it
//!   again, in both settings, and has it keep something by way of requests,
//! * `crash usb bell <device>`: waits until the device rings,
//! * `crash usb refused <device>`: asks for everything that is not given,
//! * `crash usb many <device>`: takes as many interfaces as it gets,
//! * `crash usb hold <device> <interface>`: takes this interface, without a number the first one, and
//!   keeps it until this program ends,
//! * `crash usb wait <device> <milliseconds>`: reads from a device that says nothing; without a
//!   number of milliseconds for as long as it takes,
//! * `crash usb send <device> <bytes> <milliseconds>`: sends so much, and says how much was taken,
//! * `crash usb threads <device>`: a thread waits for the device, and this one gives the interface
//!   back meanwhile,
//! * `crash usb again <device> <times>`: takes the interface and gives it back, so many times, and
//!   says what memory is free before and after,
//! * `crash usb memory`: notes what memory is free, and says the next time whether it is less.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

use duffos_sdk::abi::{FOREVER, UsbRecord, call};
use duffos_sdk::system::test;
use duffos_sdk::usb::{self, Device, Holder, Interface, MAX_BYTES, Setup, TransferType};
use duffos_sdk::{Error, sys, thread, time};
use duffos_shell::Env;

use crate::Session;
use crate::disks::{Answers, OF_THE_KERNEL, ask};

/// How long the device gets for something that it does at once.
const SOON_MS: u64 = 10_000;

/// Requests that the device knows.
const HOW_MUCH: (u8, u8) = (0xC1, 1);
const SET_NOTE: (u8, u8) = (0x41, 3);
const GET_NOTE: (u8, u8) = (0xC1, 3);

/// Carries out what comes behind `crash usb`.
pub fn command(words: &str, session: &mut Session) {
    let words: Vec<&str> = words.split_whitespace().collect();
    let numbers: Option<Vec<u64>> = words.iter().skip(1).map(|word| word.parse().ok()).collect();
    let answer = match (words.first().copied(), numbers.as_deref()) {
        (None, _) => list(),
        (Some("memory"), Some([])) => memory(),
        (Some("echo"), Some(&[device, bytes])) => find(device).and_then(|device| echo(&device, bytes as usize)),
        (Some("bell"), Some(&[device])) => find(device).and_then(|device| bell(&device)),
        (Some("refused"), Some(&[device])) => find(device).and_then(|device| refused(&device)),
        (Some("many"), Some(&[device])) => many(device),
        (Some("hold"), Some(&[device])) => find(device).and_then(|device| hold(&device)),
        (Some("hold"), Some(&[device, interface])) => find_interface(device, interface).and_then(|device| hold(&device)),
        (Some("wait"), Some(&[device, ref milliseconds @ ..])) => {
            session.print("Waiting for the device.\n");
            find(device).and_then(|device| wait(&device, milliseconds.first().copied().unwrap_or(FOREVER)))
        }
        (Some("send"), Some(&[device, bytes, milliseconds])) => {
            find(device).and_then(|device| send(&device, bytes as usize, milliseconds))
        }
        (Some("threads"), Some(&[device])) => find(device).and_then(|device| threads(&device)),
        (Some("again"), Some(&[device, times])) => find(device).and_then(|device| again(&device, times)),
        _ => Err("this makes no sense".into()),
    };
    session.print(&answer.unwrap_or_else(|error| format!("crash usb: {error}\n")));
}

fn words(error: Error) -> String {
    error.message().into()
}

/// The first interface of the device with this number.
fn find(number: u64) -> Result<Device, String> {
    let devices = usb::list().map_err(words)?;
    devices.into_iter().find(|device| u64::from(device.device) == number).ok_or_else(|| "there is no such device".into())
}

fn find_interface(number: u64, interface: u64) -> Result<Device, String> {
    let is_it = |device: &Device| (device.device.into(), device.interface.into()) == (number, interface);
    usb::list().map_err(words)?.into_iter().find(is_it).ok_or_else(|| "there is no such interface".into())
}

fn list() -> Result<String, String> {
    let mut text = String::new();
    for device in usb::list().map_err(words)? {
        let holder = match &device.holder {
            Holder::Nobody => "free".into(),
            Holder::System(driver) if driver.is_empty() => "for the system".into(),
            Holder::System(driver) => format!("the system's {driver}"),
            Holder::Program(name) => format!("used by {name}"),
        };
        text.push_str(&format!(
            "Device {}, interface {}: \"{}\" [{:04x}:{:04x}], {}, {}, port {}: {holder}\n",
            device.device,
            device.interface,
            device.name,
            device.vendor,
            device.product,
            device.class.description(),
            device.speed.name(),
            device.place
        ));
    }
    if text.is_empty() {
        text.push_str("There is no device.\n");
    }
    Ok(text)
}

fn setup((request_type, request): (u8, u8), index: u16, length: usize) -> Setup {
    Setup { request_type, request, value: 0, index, length: length as u16 }
}

/// The addresses of the endpoint that takes and of the one that gives.
fn pair(interface: &Interface) -> Result<(u8, u8), String> {
    let find = |to_here| interface.endpoint(TransferType::Bulk, to_here).map(|endpoint| endpoint.address);
    find(false).zip(find(true)).ok_or_else(|| "it has no such endpoints".into())
}

/// Sends the bytes and reads them again. The device keeps all of them meanwhile.
fn there_and_back(interface: &Interface, data: &[u8]) -> Result<bool, Error> {
    let (to_it, from_it) = pair(interface).map_err(|_| Error::Unsupported)?;
    let mut sent = 0;
    while sent < data.len() {
        sent += interface.write(to_it, &data[sent..], SOON_MS)?;
    }
    // Whole packets are asked for.
    let mut found = vec![0; data.len().next_multiple_of(64)];
    let mut got = 0;
    while got < data.len() {
        let end = found.len().min(got + MAX_BYTES);
        // Less than was asked for is the end only if it is everything.
        got += interface.read(from_it, &mut found[got..end], SOON_MS)?;
        if !got.is_multiple_of(32) {
            break;
        }
    }
    Ok(got == data.len() && found[..got] == *data)
}

fn echo(device: &Device, bytes: usize) -> Result<String, String> {
    let mut interface = Interface::open(device).map_err(words)?;
    let settings = interface.settings().count();
    for setting in 0..settings as u8 {
        interface.choose(setting).map_err(words)?;
        let data: Vec<u8> = (0..bytes).map(|index| (index as u8).wrapping_mul(7) ^ (index >> 8) as u8 ^ setting).collect();
        if !there_and_back(&interface, &data).map_err(words)? {
            return Ok(format!("WHAT CAME BACK IN SETTING {setting} IS NOT WHAT WAS SENT.\n"));
        }
    }
    let note = b"Remember this.";
    interface.control(setup(SET_NOTE, 0, note.len()), note, SOON_MS).map_err(words)?;
    let mut found = [0; 64];
    let length = interface.ask(setup(GET_NOTE, 0, found.len()), &mut found, SOON_MS).map_err(words)?;
    let mut left = [0xFF; 4];
    interface.ask(setup(HOW_MUCH, 0, left.len()), &mut left, SOON_MS).map_err(words)?;
    if found[..length] != note[..] || left != [0; 4] {
        return Ok("WHAT IT WAS TOLD IN A REQUEST IS NOT WHAT IT SAYS.\n".into());
    }
    Ok(format!("{bytes} bytes came back in each of {settings} settings, and so did the request.\n"))
}

fn bell(device: &Device) -> Result<String, String> {
    let interface = Interface::open(device).map_err(words)?;
    let bell = interface.endpoint(TransferType::Interrupt, true).ok_or("it has no bell")?;
    let mut report = [0; 8];
    let length = interface.read(bell.address, &mut report, SOON_MS).map_err(words)?;
    Ok(format!("It rang: {:?}.\n", &report[..length]))
}

fn hold(device: &Device) -> Result<String, String> {
    // Never dropped, so it is up to the system to take it back.
    core::mem::forget(Interface::open(device).map_err(words)?);
    Ok("It is this program's until it ends.\n".into())
}

fn many(device: u64) -> Result<String, String> {
    let all: Vec<Device> = usb::list().map_err(words)?.into_iter().filter(|other| u64::from(other.device) == device).collect();
    let mut taken = Vec::new();
    for one in &all {
        match Interface::open(one) {
            Ok(interface) => taken.push(interface),
            Err(error) => return Ok(format!("{} of {} interfaces, and then: {}\n", taken.len(), all.len(), error.message())),
        }
    }
    Ok(format!("All of them: {}.\n", taken.len()))
}

/// How something went that may have taken its time.
fn outcome(began: u64, result: Result<usize, Error>) -> String {
    let result = result.map_or_else(words, |bytes| format!("{bytes} bytes"));
    let seconds = (time::uptime_ms() - began + 500) / 1000;
    format!("{result}, after {seconds} s.\n")
}

fn wait(device: &Device, milliseconds: u64) -> Result<String, String> {
    let interface = Interface::open(device).map_err(words)?;
    let began = time::uptime_ms();
    let (_, from_it) = pair(&interface)?;
    let read = interface.read(from_it, &mut [0; 512], milliseconds);
    Ok(outcome(began, read))
}

fn send(device: &Device, bytes: usize, milliseconds: u64) -> Result<String, String> {
    let interface = Interface::open(device).map_err(words)?;
    let began = time::uptime_ms();
    let (to_it, _) = pair(&interface)?;
    let mut text = outcome(began, interface.write(to_it, &vec![0x55; bytes], milliseconds));
    let began = time::uptime_ms();
    let asked = interface.ask(setup(HOW_MUCH, 0, 4), &mut [0; 4], milliseconds);
    text.push_str(&format!("A request: {}", outcome(began, asked)));
    Ok(text)
}

fn threads(device: &Device) -> Result<String, String> {
    let handle = ask(call::USB_OPEN, [device.device.into(), device.interface.into(), 0, 0, 0, 0]).map_err(words)?;
    const FROM_IT: u64 = 0x82;
    let read = move || {
        let mut buffer = [0u8; 64];
        let (at, len) = sys::span_mut(&mut buffer);
        ask(call::USB_TRANSFER, [handle, FROM_IT, at, len, FOREVER, 0])
    };
    let waits = thread::spawn("reader", read).map_err(words)?;
    let _ = time::sleep_ms(500);
    let mut text = format!("The same endpoint: {}\n", read().map_or_else(words, |_| "IT WAS GIVEN TO TWO".into()));
    let changed = ask(call::USB_SETTING, [handle, 1, 0, 0, 0, 0]);
    text.push_str(&format!("Another setting: {}\n", changed.map_or_else(words, |_| "IT CHANGED UNDER A READER".into())));
    let began = time::uptime_ms();
    let closed = ask(call::USB_CLOSE, [handle, 0, 0, 0, 0, 0]);
    let took = time::uptime_ms() - began;
    text.push_str(&format!("Given back: {}\n", closed.map_or_else(words, |_| if took < 2000 { "at once".into() } else { "TOO LATE".into() })));
    text.push_str(&format!("The one who read: {}\n", waits.join().map_or_else(words, |bytes| format!("{bytes} BYTES"))));
    Ok(text)
}

fn again(device: &Device, times: u64) -> Result<String, String> {
    let one = || Interface::open(device).and_then(|interface| there_and_back(&interface, &[7; 1000]));
    // What is made once and kept is made now.
    one().map_err(words)?;
    let (free, heap) = test::memory().map_err(words)?;
    for round in 0..times {
        if !one().map_err(|error| format!("round {round}: {}", error.message()))? {
            return Ok(format!("ROUND {round}: OTHER BYTES CAME BACK.\n"));
        }
    }
    let after = test::memory().map_err(words)?;
    Ok(format!("{times} times: {}.\n", compared((free, heap), after)))
}

/// What there is to say about the pages that are free and the bytes of the kernel, before
/// something and after it.
fn compared((free, heap): (u64, u64), (free_after, heap_after): (u64, u64)) -> String {
    // A few pages come and go with what else the system does.
    let is_kept = free_after + 32 < free || heap_after > heap + 64 * 1024;
    let says = if is_kept { "MEMORY IS GONE" } else { "no memory is gone" };
    format!("{says} ({free} and {free_after} pages free, {heap} and {heap_after} bytes of the kernel)")
}

/// What `crash usb memory` has noted: no page at all before the first time.
static NOTED: (AtomicU64, AtomicU64) = (AtomicU64::new(0), AtomicU64::new(0));

fn memory() -> Result<String, String> {
    let now = test::memory().map_err(words)?;
    let before = (NOTED.0.swap(now.0, Relaxed), NOTED.1.swap(now.1, Relaxed));
    Ok(match before {
        (0, _) => "Noted.\n".into(),
        before => format!("Since then {}.\n", compared(before, now)),
    })
}

fn refused(device: &Device) -> Result<String, String> {
    let mut answers = Answers::default();
    let number = u64::from(device.device);
    let mut bytes = vec![0xA5u8; 4096];
    let (at, len) = sys::span_mut(&mut bytes);
    ask_for_what_is_not_there(&mut answers, number, at, len);

    let handle = ask(call::USB_OPEN, [number, 0, 0, 0, 0, 0]).map_err(words)?;
    answers.expect("taking it twice", ask(call::USB_OPEN, [number, 0, 0, 0, 0, 0]), Err(Error::InUse));
    ask_wrong_requests(&mut answers, handle, at, len);
    ask_wrong_transfers(&mut answers, handle, at, len);
    let mut little = [0xA5u8; 8];
    let (little_at, little_len) = sys::span_mut(&mut little);
    let whole = ask(call::USB_DESCRIPTORS, [handle, at, len, 0, 0, 0]);
    answers.expect("its descriptors without room for them", ask(call::USB_DESCRIPTORS, [handle, little_at, little_len, 0, 0, 0]), whole);
    answers.expect("whether a part of them was written", Ok((little == [0xA5; 8]).into()), Ok(1));
    answers.expect("its descriptors into the kernel", ask(call::USB_DESCRIPTORS, [handle, OF_THE_KERNEL, len, 0, 0, 0]), Err(Error::BadAddress));
    answers.expect("a setting it does not have", ask(call::USB_SETTING, [handle, 2, 0, 0, 0, 0]), Err(Error::BadArgument));
    answers.expect("a setting there cannot be", ask(call::USB_SETTING, [handle, 256, 0, 0, 0, 0]), Err(Error::BadArgument));
    answers.expect("giving it back", ask(call::USB_CLOSE, [handle, 0, 0, 0, 0, 0]), Ok(0));
    answers.expect("giving it back again", ask(call::USB_CLOSE, [handle, 0, 0, 0, 0, 0]), Err(Error::BadHandle));
    answers.expect("reading after that", ask(call::USB_TRANSFER, [handle, 0x82, at, 64, 10, 0]), Err(Error::BadHandle));
    let Answers { count, right, wrong } = answers;
    Ok(format!("{wrong}{right} of {count} answers are right.\n"))
}

/// Devices, interfaces and handles that there are not, and a list without a place.
fn ask_for_what_is_not_there(answers: &mut Answers, device: u64, at: u64, len: u64) {
    for (what, device, interface, expected) in [
        ("a device that never was", 9999, 0, Error::NoSuchDevice),
        ("the device with no number", 0, 0, Error::NoSuchDevice),
        ("the last device there could be", u64::MAX, 0, Error::NoSuchDevice),
        ("an interface it does not have", device, 9, Error::NoSuchDevice),
        ("an interface there cannot be", device, 256, Error::NoSuchDevice),
        ("the one that is for the system", device, 1, Error::InUse),
    ] {
        answers.expect(what, ask(call::USB_OPEN, [device, interface, 0, 0, 0, 0]), Err(expected));
    }
    answers.expect("taking it with something more", ask(call::USB_OPEN, [device, 0, 1, 0, 0, 0]), Err(Error::BadArgument));
    for handle in [0, u64::MAX] {
        for (what, number, arguments) in [
            ("giving back what I do not have", call::USB_CLOSE, [handle, 0, 0, 0, 0, 0]),
            ("the descriptors of nothing", call::USB_DESCRIPTORS, [handle, at, len, 0, 0, 0]),
            ("the setting of nothing", call::USB_SETTING, [handle, 0, 0, 0, 0, 0]),
            ("a request to nothing", call::USB_CONTROL, [handle, setup(HOW_MUCH, 0, 4).to_u64(), at, 4, 10, 0]),
            ("reading from nothing", call::USB_TRANSFER, [handle, 0x82, at, 64, 10, 0]),
        ] {
            answers.expect(what, ask(number, arguments), Err(Error::BadHandle));
        }
    }
    let record = size_of::<UsbRecord>() as u64;
    let count = usb::list().map_or(0, |devices| devices.len() as u64);
    answers.expect("the list without room for it", ask(call::USB_LIST, [at, 8, 0, 0, 0, 0]), Ok(count * record));
    answers.expect("the list into the kernel", ask(call::USB_LIST, [OF_THE_KERNEL, 1 << 16, 0, 0, 0, 0]), Err(Error::BadAddress));
}

/// Requests that are about others, and places where there is nothing.
fn ask_wrong_requests(answers: &mut Answers, handle: u64, at: u64, len: u64) {
    let mut expect = |what: &str, setup: Setup, buffer: u64, bytes: u64, expected| {
        answers.expect(what, ask(call::USB_CONTROL, [handle, setup.to_u64(), buffer, bytes, 1000, 0]), expected);
    };
    let descriptor = Setup { request_type: 0x80, request: 6, value: 0x0100, index: 0, length: 18 };
    expect("the descriptor of the device", descriptor, at, len, Ok(18));
    expect("another setting past the system", Setup::set_interface(0, 1), at, len, Err(Error::NotAllowed));
    expect("another configuration", Setup::set_configuration(0), at, len, Err(Error::NotAllowed));
    expect("another address", Setup { request_type: 0, request: 5, value: 9, index: 0, length: 0 }, at, len, Err(Error::NotAllowed));
    expect("the end of a halt past the system", Setup::clear_endpoint_halt(0x82), at, len, Err(Error::NotAllowed));
    expect("a request to the interface of the system", setup(HOW_MUCH, 1, 4), at, len, Err(Error::NotAllowed));
    expect("a request to the whole device", setup((0xC0, 1), 0, 4), at, len, Err(Error::NotAllowed));
    expect("a request to an endpoint of nobody", setup((0xC2, 1), 5, 4), at, len, Err(Error::NotAllowed));
    expect("a request that it does not know", setup((0xC1, 99), 0, 4), at, len, Err(Error::DeviceRefused));
    expect("the request after that", setup(HOW_MUCH, 0, 4), at, len, Ok(4));
    expect("an answer without room for it", setup(HOW_MUCH, 0, 4), at, 3, Err(Error::BadArgument));
    expect("an answer into the kernel", setup(HOW_MUCH, 0, 4), OF_THE_KERNEL, 4, Err(Error::BadAddress));
    expect("an answer over my own code", setup(HOW_MUCH, 0, 4), list as fn() -> _ as usize as u64, 4, Err(Error::BadAddress));
    expect("telling it what the kernel has", setup(SET_NOTE, 0, 4), OF_THE_KERNEL, 4, Err(Error::BadAddress));
}

/// Endpoints that there are not, lengths that cannot be, memory that is not mine.
fn ask_wrong_transfers(answers: &mut Answers, handle: u64, at: u64, len: u64) {
    for (what, endpoint, buffer, bytes, expected) in [
        ("an endpoint it does not have", 0x83, at, 64, Error::BadArgument),
        ("the control endpoint", 0, at, 64, Error::BadArgument),
        ("the control endpoint the other way", 0x80, at, 64, Error::BadArgument),
        ("an endpoint there cannot be", 0x182, at, 64, Error::BadArgument),
        ("reading a part of a packet", 0x82, at, 63, Error::BadArgument),
        ("reading a packet and a part of one", 0x82, at, 65, Error::BadArgument),
        ("reading nothing", 0x82, at, 0, Error::BadArgument),
        ("reading more than one call reads", 0x82, at, MAX_BYTES as u64 + 64, Error::BadArgument),
        ("reading into the kernel", 0x82, OF_THE_KERNEL, len, Error::BadAddress),
        ("reading to nowhere", 0x82, 0, len, Error::BadAddress),
        ("reading over my own code", 0x82, list as fn() -> _ as usize as u64, 64, Error::BadAddress),
        ("sending what the kernel has", 0x02, OF_THE_KERNEL, len, Error::BadAddress),
        ("sending as much as there could be", 0x02, at, u64::MAX, Error::BadArgument),
        ("reading when there is nothing", 0x82, at, 64, Error::TimedOut),
    ] {
        answers.expect(what, ask(call::USB_TRANSFER, [handle, endpoint, buffer, bytes, 50, 0]), Err(expected));
    }
    answers.expect("reading with something more", ask(call::USB_TRANSFER, [handle, 0x82, at, 64, 50, 1]), Err(Error::BadArgument));
    answers.expect("sending no bytes, which is a packet", ask(call::USB_TRANSFER, [handle, 0x02, at, 0, 1000, 0]), Ok(0));
    answers.expect("sending some", ask(call::USB_TRANSFER, [handle, 0x02, at, 100, 1000, 0]), Ok(100));
    answers.expect("reading them", ask(call::USB_TRANSFER, [handle, 0x82, at, 128, 1000, 0]), Ok(100));
}
