//! The Installer: a program of the system that installs a program from
//! its package, a file whose name ends with `.duff`.
//!
//! ```text
//! installer.app              asks for a package
//! installer.app <package>    installs this one
//! ```
//!
//! The File Explorer starts it for a package that is opened. It reads the
//! whole package first and says what is in it, or why it cannot be
//! installed; nothing is written before the user has said "Install". The
//! program then goes to a folder of its own, `/Apps/<its name>`, and into
//! the Menu. A version that is installed already is replaced, after a
//! question. Programs are taken off again in Settings, under "Apps".
//!
//! A package is not signed. Its sums show that it arrived as it was made,
//! not who made it, and every question the Installer asks says so.
//!
//! How a package is read and how an installation is kept whole is not
//! here: it is `duffos_pack`, which is tested on the build machine, and
//! which the system uses too when it starts, to undo an installation that
//! was cut off.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use duffos_sdk::gui::canvas::{Canvas, Rect};
use duffos_sdk::gui::font::{CELL_H, CELL_W};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{Dialog, pick_file};
use duffos_sdk::gui::window::Window;
use duffos_sdk::packages::{self, Head, Here, Plan, Recovered};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::{env, println, test_line};

duffos_sdk::program! {
    main: main,
    id: "installer",
    name: "Installer",
    version: env!("CARGO_PKG_VERSION"),
    window: "540x300",
    window_min: "420x260",
    icon: "package",
    single: "yes",
    opens: "duff",
}

const TITLE: &str = "Installer";
/// Where the panel that asks for a package begins.
const FIRST_FOLDER: &str = "/Home";
/// Blank space around what the window shows.
const INSET: i32 = 2 * theme::PADDING;
/// Height of a line of text.
const LINE: i32 = CELL_H as i32 + 6;
/// Width of the names in front of the facts.
const NAMES: i32 = 11 * CELL_W as i32;
/// What every question ends with: the sums of a package guard against
/// damage, not against a package that somebody made to do harm.
const NOT_SIGNED: &str = "Packages are not signed: nothing says who made this one.";

/// A size in words: "120 KB".
fn size_words(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..0x10_0000 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{}.{} MB", bytes / 0x10_0000, bytes % 0x10_0000 * 10 / 0x10_0000),
    }
}

/// The last name of a path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

struct View {
    window: Rc<Window>,
    /// What the package is, in a line.
    heading: String,
    /// What the package says about its program.
    about: String,
    /// What is known of the package, each with its name in front.
    facts: Vec<(&'static str, String)>,
    /// What the Installer is doing.
    status: String,
    /// While the files are copied: the bytes copied, and all of them.
    progress: Option<(u64, u64)>,
}

impl View {
    fn paint(&self, canvas: &mut Canvas<'_>) {
        let bounds = canvas.bounds();
        let mut painter = Painter::new(canvas);
        painter.fill(bounds, theme::SURFACE);
        let cells = |width: i32| (width / CELL_W as i32).max(1) as usize;
        let fit = |text: &str, width: i32| -> String { text.chars().take(cells(width)).collect() };

        painter.icon(Icon::Package, icons::HUGE, INSET, INSET, theme::TEXT);
        let x = INSET + icons::HUGE as i32 + theme::PADDING + 4;
        let room = bounds.w - x - INSET;
        painter.bold(x, INSET, &fit(&self.heading, room), theme::TEXT);
        painter.text(x, INSET + LINE - 2, &fit(&self.about, room), theme::TEXT_MUTED);

        let mut y = INSET + icons::HUGE as i32 + INSET;
        for (name, fact) in &self.facts {
            painter.text(INSET, y, name, theme::TEXT_MUTED);
            painter.text(INSET + NAMES, y, &fit(fact, bounds.w - 2 * INSET - NAMES), theme::TEXT);
            y += LINE;
        }

        let status_y = bounds.h - INSET - CELL_H as i32;
        if let Some((done, all)) = self.progress {
            let bar = Rect::new(INSET, status_y - 18, bounds.w - 2 * INSET, 8);
            painter.round(bar, 4, theme::DIVIDER);
            // A package of empty files is copied as soon as it is begun.
            let filled = (bar.w as u64 * done.min(all)).checked_div(all).map_or(bar.w, |filled| filled as i32);
            painter.round(Rect::new(bar.x, bar.y, filled.clamp(8, bar.w.max(8)), bar.h), 4, theme::ACCENT);
        }
        painter.text(INSET, status_y, &fit(&self.status, bounds.w - 2 * INSET), theme::TEXT_MUTED);
    }

    fn draw(&self) {
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
    }

    /// Tells the user something, with the window as it is behind the words.
    fn tell(&self, text: &str, warning: bool) {
        let dialog = Dialog::message(TITLE, text);
        let mut dialog = if warning { dialog.warning() } else { dialog };
        dialog.run(&self.window, &mut |canvas| self.paint(canvas));
    }

    /// Asks the user a question. Returns whether the answer was the first
    /// button.
    fn ask(&self, text: &str, action: &'static str) -> bool {
        Dialog::confirm(TITLE, text, &[action, "Cancel"]).run(&self.window, &mut |canvas| self.paint(canvas)) == 0
    }

    /// Shows what a package holds and what installing it will do.
    fn show(&mut self, file: &str, head: &Head, plan: &Plan) {
        let description = &head.description;
        self.heading = format!("{} {}", description.name, description.version);
        self.about = description.about.clone();
        self.facts = alloc::vec![
            ("Package", String::from(file)),
            ("Goes to", plan.folder.clone()),
            (
                "Needs",
                format!(
                    "{} on the volume ({} {})",
                    size_words(plan.needs_bytes),
                    head.files.len(),
                    if head.files.len() == 1 { "file" } else { "files" }
                ),
            ),
            (
                "Installed",
                match &plan.replaces {
                    Some(old) => format!("version {}", old.version),
                    None => String::from("not yet"),
                },
            ),
        ];
        self.status = String::from("The package was read and is whole.");
    }
}

/// The question before an installation, and the word on the button that
/// says yes.
fn question(head: &Head, plan: &Plan) -> (String, &'static str) {
    let (asked, action) = asked(head, plan);
    (format!("{asked} {NOT_SIGNED}"), action)
}

/// The question itself, without what every question ends with.
fn asked(head: &Head, plan: &Plan) -> (String, &'static str) {
    let description = &head.description;
    let (name, version) = (&description.name, &description.version);
    match (&plan.replaces, plan.order) {
        (None, _) => (
            format!(
                "Install {name} {version}? It goes to {} and into the Menu, and takes {} on the volume.",
                plan.folder,
                size_words(plan.needs_bytes)
            ),
            "Install",
        ),
        (Some(old), Ordering::Greater) => (
            format!("{} {} is installed. Replace it with version {version}?", old.name, old.version),
            "Replace",
        ),
        (Some(old), Ordering::Equal) => (
            format!("{} {} is installed already. Install it again?", old.name, old.version),
            "Install again",
        ),
        (Some(old), Ordering::Less) => (
            format!(
                "{} {} is installed, and this package holds the older version {version}. Replace the newer one with it?",
                old.name, old.version
            ),
            "Replace",
        ),
    }
}

/// Adds a line to the log of the system. A copy of the Installer that is
/// not the system's own may not; it is refused everything else as well.
fn log(level: LogLevel, text: &str) {
    let _ = system::write_log(level, text);
}

/// Where the program begins: with its window, and with the package it was
/// started for, or with the question which one.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!("The Installer shows itself in a window, and the system has given it none.");
        return 1;
    };
    let mut view = View {
        window,
        heading: String::from("Install a program"),
        about: String::from("A program comes as a package: a file whose name ends with .duff."),
        facts: Vec::new(),
        status: String::new(),
        progress: None,
    };
    view.draw();

    // An installation that did not end is undone before another begins.
    // The system does that when it starts; this is for one that failed
    // since then and could not be undone at once.
    match packages::recover() {
        Ok(Recovered::Nothing) => {}
        Ok(found) => {
            log(LogLevel::Warn, &format!("Installer — {found}"));
            test_line!("installer", "{found}");
        }
        Err(failure) => {
            log(LogLevel::Warn, &format!("Installer — what an installation left behind could not be put right: {failure}"));
            test_line!("installer", "could not put right: {failure}");
            view.tell(
                &format!("An installation did not end, and what it left behind could not be put right: {failure}. Nothing can be installed until it is; restarting the system may help."),
                true,
            );
            return 1;
        }
    }

    let argument = env::arguments().next().filter(|file| !file.is_empty()).map(String::from);
    let file = match argument {
        Some(file) => file,
        None => match pick_file(&view.window, &mut |canvas| view.paint(canvas), false, FIRST_FOLDER, "") {
            Some(file) => file,
            None => return 0,
        },
    };
    let name = String::from(name_of(&file));
    view.window.set_title(&format!("{name} - {TITLE}"));
    view.status = format!("Reading {name}...");
    view.draw();

    let mut here = Here;
    let (head, plan) = match packages::check_file(&mut here, &file) {
        Ok(found) => found,
        Err(refusal) => {
            log(LogLevel::Warn, &format!("Installer — {file} was not installed: {refusal}"));
            test_line!("installer", "refused {file}: {refusal}");
            view.heading = String::from("This package cannot be installed");
            view.about = name.clone();
            view.status = String::from("Nothing was changed.");
            view.tell(&format!("{name} cannot be installed: {refusal}. Nothing was changed."), true);
            return 1;
        }
    };
    let description = &head.description;
    view.show(&file, &head, &plan);
    test_line!(
        "installer",
        "{file} holds {} {} ({}), {} {}, for {}",
        description.name,
        description.version,
        description.id,
        head.files.len(),
        if head.files.len() == 1 { "file" } else { "files" },
        plan.folder
    );
    let (text, action) = question(&head, &plan);
    if !view.ask(&text, action) {
        test_line!("installer", "left {file} alone");
        return 0;
    }

    view.status = String::from("Installing...");
    view.progress = Some((0, head.bytes));
    view.draw();
    let all = head.bytes;
    let result = packages::install_file(&mut here, &file, &head, &plan, |copying, copied| {
        view.progress = Some((copied, all));
        view.status = format!("Copying {copying}");
        test_line!("installer", "copying {copying}: {copied} of {all} bytes");
        view.draw();
    });
    view.progress = None;
    match result {
        Ok(()) => {
            let done = match &plan.replaces {
                Some(old) => format!(
                    "Replaced {} {} with {} {} in {} (from {file})",
                    old.name, old.version, description.name, description.version, plan.folder
                ),
                None => format!(
                    "Installed {} {} in {} (from {file})",
                    description.name, description.version, plan.folder
                ),
            };
            log(LogLevel::Ok, &done);
            test_line!("installer", "installed {} {} in {}", description.id, description.version, plan.folder);
            view.facts[3].1 = format!("version {}", description.version);
            view.status = String::from("Installed.");
            view.tell(
                &format!("{} {} is installed. It is in the Menu now.", description.name, description.version),
                false,
            );
            0
        }
        Err(error) => {
            log(LogLevel::Warn, &format!("Installer — {file} was not installed: {error}"));
            test_line!("installer", "failed {file}: {error}");
            view.status = String::from("Not installed.");
            view.tell(&format!("{} could not be installed: {error}.", description.name), true);
            1
        }
    }
}
