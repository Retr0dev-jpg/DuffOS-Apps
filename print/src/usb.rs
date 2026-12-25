//! Printers behind a USB cable.
//!
//! What is said over the cable is in `duffos_print`. Here is what that needs of the system: which
//! printers are plugged in, which one is meant, and the interfaces of that one ([`Pipe`]).
//!
//! A printer may have several interfaces, and different programs could take them. So every
//! program takes the same one first ([`Taken`]), and whoever finds that in use waits.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use duffos_print::Language;
use duffos_print::address::{Address, Plug, Which};
use duffos_print::cable::{self, Cable, Line, Road, Roads};
use duffos_print::id::Identity;
use duffos_print::send::{Errand, News, Original, Sent, Unsent, Watch, ask_by_cable, by_cable, by_ipp_cable};
use duffos_sdk::files::{self as fs, WriteMode, path};
use duffos_sdk::lang::{Said, tr};
use duffos_sdk::print::{self, NOTES};
use duffos_sdk::registry::printers::{self, Printer, Printers};
use duffos_sdk::registry::{self, Value};
use duffos_sdk::system::LogLevel;
use duffos_sdk::usb::{self, Device, Interface, TransferType};
use duffos_sdk::web::{AGENT, WireError};
use duffos_sdk::{Error, time};

use crate::sending::log;
use crate::{USER, abilities, on_one_line};

/// How long a printer may take to say who it is, how it is, and that it has forgotten.
const ID_MS: u64 = 5000;
const STATUS_MS: u64 = 1000;
const RESET_MS: u64 = 5000;
/// The least that the printer gets to say something: with less nobody would have asked it.
const LISTEN_MS: u64 = 20;
/// How often it is tried whether a printer is free that another program has.
const IN_USE_MS: u64 = 500;
/// How often that is tried to ask it who it is. Whoever has it knows it already.
const TRIES: u32 = 6;
/// More lines than this for IPP are of no use: one for the document, one for questions.
const MOST_LINES: usize = 2;

/// The interfaces of every printer that is plugged in and can be had.
fn plugged() -> Vec<Vec<Device>> {
    let mut all: Vec<Vec<Device>> = Vec::new();
    for device in usb::list().unwrap_or_default() {
        match all.last_mut().filter(|of_one| of_one[0].device == device.device) {
            Some(of_one) => of_one.push(device),
            None => all.push(vec![device]),
        }
    }
    all.retain(|of_one| of_one.iter().any(print::is_printer));
    all
}

/// An interface that this program has, or why it does not have it (any more).
struct Held {
    device: Device,
    interface: RefCell<Result<Interface, Error>>,
}

/// A printer that this program has for itself.
struct Taken {
    identity: Identity,
    plug: Plug,
    roads: Roads,
    /// All of its interfaces.
    of_it: Vec<Device>,
    /// Those that were taken.
    held: Vec<Held>,
    /// Somebody has pulled it out.
    is_gone: Cell<bool>,
}

impl Taken {
    /// Takes a printer and asks it who it is. [`Error::InUse`] if another program has it.
    fn new(of_it: Vec<Device>) -> Result<Self, Error> {
        let first = of_it.iter().find(|device| print::is_printer(device)).ok_or(Error::NoSuchDevice)?.clone();
        let interface = Interface::open(&first)?;
        let mut answer = vec![0; usize::from(cable::MOST_ID_BYTES)];
        let count = match interface.ask(cable::device_id(first.interface, 0), &mut answer, ID_MS) {
            Ok(count) => count,
            Err(error @ (Error::DeviceGone | Error::Interrupted)) => return Err(error),
            // It does not say it. That is no reason not to have it in the list.
            Err(_) => 0,
        };
        let identity = Identity::from_usb(&answer[..count]);
        let serial = interface.serial().unwrap_or_else(|| identity.serial.clone());
        let plug = Plug { vendor: first.vendor, product: first.product, which: Which::of(&serial, &first.place) };
        let roads = Roads::of(interface.descriptors());
        let held = vec![Held { device: first, interface: RefCell::new(Ok(interface)) }];
        Ok(Self { identity, plug, roads, of_it, held, is_gone: Cell::new(false) })
    }

    /// The port it is at.
    fn place(&self) -> &str {
        &self.held[0].device.place
    }

    /// Whether it is still the one that was asked.
    fn is_there(&self) -> bool {
        let number = self.held[0].device.device;
        usb::list().unwrap_or_default().iter().any(|device| device.device == number)
    }

    /// Takes the interface that a way goes through, unless that was tried before.
    fn hold(&mut self, road: &Road) {
        if self.held.iter().any(|held| held.device.interface == road.interface) {
            return;
        }
        if let Some(device) = self.of_it.iter().find(|device| device.interface == road.interface) {
            self.held.push(Held { device: device.clone(), interface: RefCell::new(Interface::open(device)) });
        }
    }

    /// A way to it, through an interface that was taken.
    fn pipe(&self, road: &Road) -> Result<Pipe<'_>, Error> {
        let held = self.held.iter().find(|held| held.device.interface == road.interface);
        Pipe::new(held.ok_or(Error::NoSuchDevice)?, road.setting, &self.is_gone)
    }

    /// The ways to it over which IPP goes: those that can be had. If one cannot, `why` hears the
    /// reason.
    fn ipp_pipes(&mut self, why: &mut Option<Error>) -> Vec<Pipe<'_>> {
        let mut roads = self.roads.ipp.clone();
        roads.truncate(MOST_LINES);
        roads.iter().for_each(|road| self.hold(road));
        roads.iter().filter_map(|road| self.pipe(road).map_err(|error| *why = Some(error)).ok()).collect()
    }
}

/// Why something was not printed, by what the system says of the cable.
fn unsent(error: Error) -> Unsent {
    match error {
        Error::DeviceGone | Error::NoSuchDevice => Unsent::Unplugged,
        Error::Interrupted => Unsent::Cancelled,
        error => Unsent::Broken(WireError::Failed(Said::of(&error))),
    }
}

/// A way to a printer.
struct Pipe<'a> {
    held: &'a Held,
    setting: u8,
    to_it: u8,
    /// Not every printer has something to say.
    from_it: Option<u8>,
    is_gone: &'a Cell<bool>,
}

impl<'a> Pipe<'a> {
    fn new(held: &'a Held, setting: u8, is_gone: &'a Cell<bool>) -> Result<Self, Error> {
        let mut interface = held.interface.borrow_mut();
        let interface = interface.as_mut().map_err(|error| *error)?;
        // With one setting only a device may refuse to be put into it, and it is in it.
        let has_choice = interface.settings().nth(1).is_some();
        if has_choice {
            interface.choose(setting)?;
        }
        let pipe = |to_here| interface.endpoint(TransferType::Bulk, to_here).map(|endpoint| endpoint.address);
        Ok(Self { held, setting, to_it: pipe(false).ok_or(Error::Unsupported)?, from_it: pipe(true), is_gone })
    }

    fn with<R>(&self, work: impl FnOnce(&Interface) -> Result<R, Error>) -> Result<R, WireError> {
        let interface = self.held.interface.borrow();
        interface.as_ref().map_err(|error| *error).and_then(work).map_err(|error| match error {
            Error::TimedOut => WireError::Quiet,
            Error::Interrupted => WireError::Stopped,
            error => {
                self.is_gone.set(self.is_gone.get() || error == Error::DeviceGone);
                WireError::Failed(Said::of(&error))
            }
        })
    }
}

impl Cable for Pipe<'_> {
    fn write(&self, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        self.with(|interface| interface.write(self.to_it, bytes, ms))
    }

    fn read(&self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        let ms = ms.max(LISTEN_MS);
        self.with(|interface| match self.from_it.map(|from_it| interface.read(from_it, buffer, ms)) {
            // It has answered at once that it has nothing to say.
            Some(Ok(0)) => time::sleep_ms(LISTEN_MS).and(Ok(0)),
            Some(come) => come,
            None => time::sleep_ms(ms).and(Err(Error::TimedOut)),
        })
    }

    fn status(&self) -> Option<u8> {
        let mut answer = [0];
        let request = cable::port_status(self.held.device.interface);
        let count = self.with(|interface| interface.ask(request, &mut answer, STATUS_MS)).ok()?;
        (count == answer.len()).then_some(answer[0])
    }

    fn reset(&self) {
        let requests = cable::soft_reset(self.held.device.interface);
        let _ = requests.into_iter().any(|request| self.with(|interface| interface.control(request, &[], RESET_MS)).is_ok());
        // Both sides count what goes over a pipe, and the printer may have begun anew with that. An
        // interface that is given back and taken again begins anew as well. (Another program that
        // waits for the printer may be faster. That is what is said then.)
        let mut held = self.held.interface.borrow_mut();
        drop(core::mem::replace(&mut *held, Err(Error::InUse)));
        *held = Interface::open(&self.held.device);
        if self.setting != 0
            && let Ok(interface) = held.as_mut()
            && let Err(error) = interface.choose(self.setting)
        {
            *held = Err(error);
        }
    }

    fn is_there(&self) -> bool {
        !self.is_gone.get()
    }

    fn now_ms(&self) -> u64 {
        time::uptime_ms()
    }
}

/// Looks for a printer, and waits for it as long as another program has it.
fn wait_for(plug: &Plug, watch: &mut dyn Watch) -> Result<Taken, Unsent> {
    // The numbers of those that are others of the same make: they are asked once.
    let mut others = Vec::new();
    loop {
        let mut is_in_use = false;
        for of_it in plugged() {
            let number = of_it[0].device;
            if (of_it[0].vendor, of_it[0].product) != (plug.vendor, plug.product) || others.contains(&number) {
                continue;
            }
            match Taken::new(of_it) {
                Ok(taken) if taken.plug == *plug => return Ok(taken),
                Ok(_) => others.push(number),
                Err(Error::DeviceGone | Error::NoSuchDevice) => {}
                Err(Error::InUse) => is_in_use = true,
                Err(error) => return Err(unsent(error)),
            }
        }
        if !is_in_use {
            return Err(Unsent::Unplugged);
        }
        watch.news(News::Busy);
        if !watch.pause(IN_USE_MS) {
            return Err(Unsent::Cancelled);
        }
    }
}

/// A file that is there while a printer has a part of a document. If it is there before
/// the next one, the last was cut off: this program was ended, or the cable was pulled out.
struct Begun(String);

impl Begun {
    fn of(printer: u32) -> Self {
        Self(path::join(NOTES, &alloc::format!("{printer}.begun")))
    }

    fn is_there(&self) -> bool {
        fs::metadata(&self.0).is_ok()
    }

    /// Without the file nothing is worse than it was before there were any.
    fn begin(&self) {
        let _ = fs::create_dirs(NOTES).and_then(|()| fs::write(&self.0, &[], WriteMode::Replace));
    }

    /// The document is through, or the printer has been told to forget it: unless it is not
    /// there any more.
    fn end(&self, is_through: bool) {
        if is_through {
            let _ = fs::remove(&self.0);
        }
    }
}

/// Brings a document to a printer behind a cable, which has this number in the registry.
pub fn send(
    errand: &Errand<'_>,
    (plug, number): (&Plug, u32),
    original: &mut dyn Original,
    goes_on: &mut dyn FnMut() -> bool,
    watch: &mut dyn Watch,
) -> Result<Sent, Unsent> {
    let mut printer = wait_for(plug, watch)?;
    let begun = Begun::of(number);
    let was_cut_off = begun.is_there();
    if was_cut_off {
        watch.note("the last document was cut off, and the printer is told to forget what it has of it");
    }
    let (identity, raw) = (printer.identity.clone(), printer.roads.raw);

    let mut why = None;
    let pipes = printer.ipp_pipes(&mut why);
    if !pipes.is_empty() {
        if was_cut_off {
            pipes.iter().for_each(Cable::reset);
        }
        let lines: Vec<Line<'_>> = pipes.iter().map(|pipe| Line::new(pipe)).collect();
        match ask_by_cable(&lines, USER, AGENT, goes_on) {
            Ok(_) => {
                begun.begin();
                let outcome = by_ipp_cable(errand, original, AGENT, &lines, goes_on, watch);
                begun.end(outcome.is_ok() || pipes.iter().all(Cable::is_there));
                return outcome;
            }
            // There may be another way.
            Err(why) if why != Unsent::Cancelled && raw.is_some() && identity.language_for(errand.language).is_some() => {
                watch.note(&alloc::format!("no IPP over the cable: {}", why.note()));
            }
            Err(why) => return Err(why),
        }
    }
    drop(pipes);

    // One without such a way speaks something that is not known here, unless it was only not to be
    // had.
    let raw = raw.ok_or_else(|| why.map_or(Unsent::NoLanguageByCable, unsent))?;
    printer.hold(&raw);
    let pipe = &printer.pipe(&raw).map_err(unsent)?;
    if was_cut_off {
        pipe.reset();
    }
    begun.begin();
    let outcome = by_cable(errand, original, &identity, pipe, watch);
    begun.end(outcome.is_ok() || pipe.is_there());
    outcome
}

/// Asks every printer that is plugged in who it is, and has the registry know it.
pub fn look_at_plugged() {
    for of_it in plugged() {
        for _ in 0..TRIES {
            match Taken::new(of_it.clone()) {
                Ok(printer) => {
                    keep(printer);
                    break;
                }
                Err(Error::InUse) if time::sleep_ms(IN_USE_MS).is_ok() => {}
                Err(_) => break,
            }
        }
    }
}

/// Keeps what there is to know about a printer. Nobody else writes about it meanwhile: this
/// program has it.
fn keep(mut printer: Taken) {
    let stored = || printers::read(&registry::list(printers::FOLDER).unwrap_or_default());
    let place = String::from(printer.place());
    let address = alloc::format!("{}", Address::Usb(printer.plug.clone()));
    // Whoever was seen here before is not here now.
    for other in stored().printers {
        if other.address != address && other.usb_port.as_ref() == Some(&place) {
            let _ = registry::remove(&printers::usb_port_of(other.number));
        }
    }

    let pipes = printer.ipp_pipes(&mut None);
    let lines: Vec<Line<'_>> = pipes.iter().map(|pipe| Line::new(pipe)).collect();
    let found = (!lines.is_empty()).then(|| ask_by_cable(&lines, USER, AGENT, &mut || true));
    drop(lines);
    drop(pipes);
    // What it says about itself may have been cut short.
    if !printer.is_there() {
        return;
    }

    // It may have taken long to answer, and somebody may have added a printer in the settings
    // meanwhile.
    let stored = stored();
    let known = stored.printers.iter().find(|other| other.address == address);
    let mut kept = known.cloned().unwrap_or_else(|| Printer {
        number: 0,
        name: String::new(),
        address,
        language: String::new(),
        colour: false,
        both_sides: false,
        pdf: false,
        usb_port: None,
    });
    kept.usb_port = Some(place.clone());

    let mut name = String::new();
    if let Some(Ok(found)) = found
        && let Some(about) = &found.printer
    {
        abilities(about, &mut kept);
        name = on_one_line(&about.name);
    } else {
        let its_own = printer.identity.language_for(Language::from_word(&kept.language));
        if known.is_none() || its_own.is_some_and(|language| language.word() != kept.language) {
            // Whether it prints on both sides it does not say. One that cannot takes no notice.
            kept.language = String::from(its_own.map_or("", Language::word));
            kept.colour = its_own.is_some_and(|language| language != Language::Pcl);
            kept.both_sides = its_own.is_some();
            kept.pdf = printer.identity.reads(Language::Pdf);
        }
    }
    if let Some(known) = known {
        let before = known.values();
        write(kept.values().into_iter().filter(|value| !before.contains(value)));
        return;
    }
    for its_name in [printer.identity.name(), printer.held[0].device.name.clone(), String::from(tr("USB printer"))] {
        if name.is_empty() {
            name = on_one_line(&its_name);
        }
    }
    let is_taken = |name: &str| stored.printers.iter().any(|other| other.name == name);
    kept.name = name.clone();
    for count in 2..=printers::MOST {
        if !is_taken(&kept.name) {
            break;
        }
        kept.name = alloc::format!("{name} ({count})");
    }
    let Some(number) = stored.free_number().or_else(|| give_up_one(&stored)) else {
        log(LogLevel::Warn, &alloc::format!("{} on USB port {place} is one printer too many", kept.name));
        return;
    };
    kept.number = number;
    let mut values = kept.values();
    // The first printer there is becomes the standard, if it can be used.
    if stored.printers.is_empty() && !kept.language.is_empty() {
        values.push((String::from(printers::DEFAULT), Value::Number(i64::from(number))));
    }
    write(values.into_iter());
    match Language::from_word(&kept.language) {
        Some(language) => log(LogLevel::Ok, &alloc::format!("found {} on USB port {place} ({})", kept.name, language.name())),
        None => {
            let reads = match printer.identity.commands.join(", ") {
                reads if reads.is_empty() => String::from("it does not say what it reads"),
                reads => alloc::format!("it reads none of the languages there are here, but {reads}"),
            };
            log(LogLevel::Warn, &alloc::format!("found {} on USB port {place}: {reads}", kept.name));
        }
    }
}

/// Forgets a printer that is not plugged in, if there is one, for another one that is. The
/// standard printer stays.
fn give_up_one(stored: &Printers) -> Option<u32> {
    let shown = print::printers().printers;
    let is_away = |number: u32| shown.iter().all(|other| other.number != number);
    let one = stored.printers.iter().find(|printer| is_away(printer.number) && stored.default != Some(printer.number))?;
    for key in printers::keys_of(one.number) {
        let _ = registry::remove(&key);
    }
    Some(one.number)
}

/// Writes values of a printer. Without the last of them, its address, it is none.
fn write(values: impl Iterator<Item = (String, Value)>) {
    for (key, value) in values {
        if let Err(error) = registry::write(&key, &value) {
            log(LogLevel::Warn, &alloc::format!("a printer could not be kept: {error}"));
            return;
        }
    }
}
