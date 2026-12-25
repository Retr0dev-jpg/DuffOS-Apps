//! Print: brings to a printer what another program has printed, and shows how far that is.
//!
//! ```text
//! print.app <file> <printer> [--title <name>] [--copies <count>] [--paper <name>] [--both-sides] [--grey]
//! print.app --ask <address>
//! print.app --plugged
//! ```
//!
//! The file has the pages of a document (`sdk::print` has written them), or is a PDF. The
//! printer is the number it has in the registry. Whoever prints starts this program and goes on
//! with something else: the window here says what is wrong with the printer, and closes by
//! itself when everything is printed. The file is removed then.
//!
//! With `--ask` nothing is printed. The program looks which printer is at an address and writes
//! what is to be kept of it, line by line as the registry has it, and behind an empty line what
//! model it is. If there is none, it writes a sentence that says so in the language of the user,
//! and ends with the code 1. Settings starts it like that.
//!
//! With `--plugged` it asks the printers that are plugged in over USB who they are, and has the
//! registry know them. Whoever shows the printers has it do so when there is a new one
//! (`sdk::print::Lookout`).
//!
//! It is a program of its own because it reads what strangers send: whatever is wrong with an
//! answer, nobody loses more than this window.

#![no_std]
#![no_main]

extern crate alloc;

mod sending;
mod usb;
mod view;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_print::address::Address;
use duffos_print::ipp;
use duffos_print::page::Colours;
use duffos_print::send::{self, Found};
use duffos_sdk::files::{self as fs, path};
use duffos_sdk::gui::window::Window;
use duffos_sdk::lang::{shown, tf, tr};
use duffos_sdk::print::{LOOK_AT_PLUGGED, NOTES, jobs};
use duffos_sdk::registry::printers::{self, Printer};
use duffos_sdk::web::{AGENT, Connection};
use duffos_sdk::{env, println, process, registry, time};

use crate::sending::Task;

duffos_sdk::program! {
    main: main,
    id: "print",
    name: "Print",
    version: env!("CARGO_PKG_VERSION"),
    window: "500x150",
    window_min: "320x150",
    window_when_read: "no",
    icon: "printer",
    about: "Brings documents to a printer.",
}

/// The word that comes before an address.
const ASK: &str = "--ask";
/// Who prints, as the printers are told. They show it to everybody.
const USER: &str = "DuffOS";
/// The longest name a printer gets by itself.
const MOST_NAME: usize = 40;
/// A file nobody has fetched in so many days is one that nobody will.
const KEPT_DAYS: i32 = 7;
/// The program was started without what it needs.
const NOTHING_TO_PRINT: i32 = 2;

/// Where the program begins.
fn main() -> i32 {
    let arguments: Vec<&str> = env::arguments().collect();
    if let [ASK, address] = arguments[..] {
        return ask(address);
    }
    if arguments == [LOOK_AT_PLUGGED] {
        usb::look_at_plugged();
        return 0;
    }
    let Some(task) = Task::read(&arguments) else {
        println!("{}", tr("Print brings to a printer what another program has printed. That one starts it."));
        return NOTHING_TO_PRINT;
    };
    // Whoever reads what is written here has it without a window. This is not for reading.
    let Some(window) = Window::open() else {
        return match process::spawn_detached(env::path(), &arguments) {
            Ok(_) => 0,
            Err(error) => {
                println!("{}", process::describe(error));
                NOTHING_TO_PRINT
            }
        };
    };
    tidy_up();
    i32::from(!view::run(window, &task))
}

/// Removes documents that were never brought to a printer: the computer was switched off
/// meanwhile, for instance.
fn tidy_up() {
    // A month counts as 31 days: nothing is younger than it seems.
    let day = |year: u16, month: u8, day: u8| i32::from(year) * 372 + i32::from(month) * 31 + i32::from(day);
    let Some(now) = time::now() else { return };
    let today = day(now.year, now.month, now.day);
    let folder = jobs();
    // The notes about printers are in the same folder unless there are accounts.
    for folder in [folder].into_iter().chain((folder != NOTES).then_some(NOTES)) {
        for file in fs::list(folder).unwrap_or_default() {
            let is_old = file.modified.is_some_and(|then| today - day(then.year, then.month, then.day) > KEPT_DAYS);
            if is_old && !file.is_dir {
                let _ = fs::remove(&path::join(folder, &file.name));
            }
        }
    }
}

/// Says which printer is at an address.
fn ask(address: &str) -> i32 {
    let found = match Address::guess(address) {
        Ok(addresses) => send::ask(&addresses, USER, AGENT, &mut Connection::new()),
        Err(error) => {
            println!("{}", tf!("The printer cannot be found: {why}.", why = shown(&error)));
            return 1;
        }
    };
    let (printer, model) = match found {
        Ok(found) => to_be_kept(&found),
        Err(why) => {
            println!("{}", shown(&why));
            return 1;
        }
    };
    for (key, value) in printer.values() {
        println!("{key} = {value}");
    }
    println!("\n{model}");
    0
}

/// What the registry keeps of a printer, and its model. It has the first number that is free.
fn to_be_kept(Found { address, printer }: &Found) -> (Printer, String) {
    let stored = printers::read(&registry::list(printers::FOLDER).unwrap_or_default());
    let mut kept = Printer {
        // Whoever adds it looks again.
        number: stored.free_number().unwrap_or(printers::MOST),
        name: address.host().to_string(),
        address: address.to_string(),
        language: String::new(),
        colour: true,
        both_sides: true,
        pdf: false,
        usb_port: None,
    };
    // One that cannot be asked can do whatever its owner says.
    let Some(printer) = printer else { return (kept, String::new()) };
    let name = on_one_line(&printer.name);
    if !name.is_empty() {
        kept.name = name;
    }
    abilities(printer, &mut kept);
    (kept, on_one_line(&printer.model))
}

/// Keeps what a printer says that it can do.
fn abilities(printer: &ipp::Printer, kept: &mut Printer) {
    let colours = if printer.colour { Colours::Rgb } else { Colours::Grey };
    kept.language = printer.way(colours).map(|way| String::from(way.language.word())).unwrap_or_default();
    kept.colour = printer.colour;
    kept.both_sides = printer.both_sides;
    kept.pdf = printer.way_as_pdf(colours).is_some();
}

/// What a printer is called, or what model it is: not too long, and without a line end.
fn on_one_line(text: &str) -> String {
    let text: String = text.chars().map(|letter| if letter.is_control() { ' ' } else { letter }).collect();
    text.trim().chars().take(MOST_NAME).collect()
}
