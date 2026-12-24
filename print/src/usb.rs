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
use duffos_sdk::print::{self, JOBS};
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

/// The interfaces of every printer that is plugged in.
fn plugged() -> Vec<Vec<Device>> {
    let mut all: Vec<Vec<Device>> = Vec::new();
    for device in usb::list().unwrap_or_default() {
        match all.last_mut().filter(|of_one| of_one[0].device == device.device) {
            Some(of_one) => of_one.push(device),
            None => all.push(vec![device]),
        }
    }
    all.retain(|of_one| of_one.iter().any(|device| cable::is_printer(&device.class)));
    all
}

/// An interface that this program has. Nothing after it could not be taken again.
struct Held {
    device: Device,
    interface: RefCell<Option<Interface>>,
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
        let first = of_it.iter().find(|device| cable::is_printer(&device.class)).ok_or(Error::NoSuchDevice)?.clone();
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
        let held = vec![Held { device: first, interface: RefCell::new(Some(interface)) }];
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

    /// The ways to it that can be had.
    fn pipes(&mut self, roads: &[Road]) -> Vec<Pipe<'_>> {
        for road in roads {
            let is_held = self.held.iter().any(|held| held.device.interface == road.interface);
            let device = self.of_it.iter().find(|device| device.interface == road.interface && !is_held);
            if let Some(device) = device
                && let Ok(interface) = Interface::open(device)
            {
                self.held.push(Held { device: device.clone(), interface: RefCell::new(Some(interface)) });
            }
        }
        let pipe = |road: &Road| {
            let held = self.held.iter().find(|held| held.device.interface == road.interface)?;
            Pipe::new(held, road.setting, &self.is_gone)
        };
        roads.iter().filter_map(pipe).collect()
    }

    /// The ways to it over which IPP goes.
    fn ipp_pipes(&mut self) -> Vec<Pipe<'_>> {
        let mut roads = self.roads.ipp.clone();
        roads.truncate(MOST_LINES);
        self.pipes(&roads)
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
    fn new(held: &'a Held, setting: u8, is_gone: &'a Cell<bool>) -> Option<Self> {
        let mut interface = held.interface.borrow_mut();
        let interface = interface.as_mut()?;
        // With one setting only a device may refuse to be put into it, and it is in it.
        let has_choice = interface.settings().nth(1).is_some();
        if has_choice {
            interface.choose(setting).ok()?;
        }
        let pipe = |to_here| interface.endpoint(TransferType::Bulk, to_here).map(|endpoint| endpoint.address);
        Some(Self { held, setting, to_it: pipe(false)?, from_it: pipe(true), is_gone })
    }

    fn with<R>(&self, work: impl FnOnce(&Interface) -> Result<R, Error>) -> Result<R, WireError> {
        let interface = self.held.interface.borrow();
        interface.as_ref().ok_or(Error::DeviceGone).and_then(work).map_err(|error| match error {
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
        self.with(|interface| match self.from_it {
            Some(from_it) => interface.read(from_it, buffer, ms),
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
        // interface that is given back and taken again begins anew as well.
        let mut held = self.held.interface.borrow_mut();
        *held = None;
        *held = Interface::open(&self.held.device).ok();
        if self.setting != 0
            && let Some(interface) = held.as_mut()
            && interface.choose(self.setting).is_err()
        {
            *held = None;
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
    loop {
        let mut is_in_use = false;
        for of_it in plugged() {
            if (of_it[0].vendor, of_it[0].product) != (plug.vendor, plug.product) {
                continue;
            }
            match Taken::new(of_it) {
                Ok(taken) if taken.plug == *plug => return Ok(taken),
                // Another one of the same make.
                Ok(_) | Err(Error::DeviceGone | Error::NoSuchDevice) => {}
                Err(Error::InUse) => is_in_use = true,
                Err(Error::Interrupted) => return Err(Unsent::Cancelled),
                Err(error) => return Err(Unsent::Broken(WireError::Failed(Said::of(&error)))),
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
        Self(path::join(JOBS, &alloc::format!("{printer}.begun")))
    }

    fn is_there(&self) -> bool {
        fs::metadata(&self.0).is_ok()
    }

    /// Without the file nothing is worse than it was before there were any.
    fn begin(&self) {
        let _ = fs::write(&self.0, &[], WriteMode::Replace);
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

    let pipes = printer.ipp_pipes();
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

    // One without such a way speaks something that is not known here.
    let pipes = printer.pipes(raw.as_slice());
    let pipe = pipes.first().ok_or(Unsent::NoLanguageByCable)?;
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
    let place = String::from(printer.place());
    let address = alloc::format!("{}", Address::Usb(printer.plug.clone()));
    let stored = printers::read(&registry::list(printers::FOLDER).unwrap_or_default());
    // Whoever was seen here before is not here now.
    for other in &stored.printers {
        if other.address != address && other.usb_port.as_ref() == Some(&place) {
            let _ = registry::remove(&printers::usb_port_of(other.number));
        }
    }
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

    let pipes = printer.ipp_pipes();
    let lines: Vec<Line<'_>> = pipes.iter().map(|pipe| Line::new(pipe)).collect();
    let found = (!lines.is_empty()).then(|| ask_by_cable(&lines, USER, AGENT, &mut || true));
    drop(lines);
    drop(pipes);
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
    // What it says about itself may have been cut short.
    if !printer.is_there() {
        return;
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
