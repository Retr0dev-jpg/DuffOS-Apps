//! The page "About" of Settings: this system and the computer it runs on.
//!
//! There is one thing to set on it: how many of its processors the system
//! uses. Only the start can do something with that, so it holds from the next
//! one on. And there is one thing that whoever trusts a system with secrets
//! has a right to know: whose cryptography it is, and who has looked at it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use duffos_sdk::gui::canvas::Rect;
use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Choice, Chooser, Look};
use duffos_sdk::lang::{locale, shown, t, tf, tr};
use duffos_sdk::registry::system::Settings;
use duffos_sdk::boot::{self, SecureBoot};
use duffos_sdk::{files as fs, system, time};

use crate::page::{self, Page};

/// The picture of the page: the letter i in a circle, in lines. It is a
/// drawing of this program's own: the picture the system has for "about"
/// is a coloured one.
const ICON: &str = "tint ring 32 32 25 5, disc 32 20 4, line 32 30 32 46 6";
/// How often the page looks at the system again.
const REFRESH_MS: u64 = 2000;
/// The button that asks how many processors are to be used.
const PROCESSORS: &str = t!("Processors...");
/// Height of the name of the system with its picture.
const HEAD: i32 = icons::HUGE as i32 + 20;
/// Height of a fact where there is room, and where there is less.
const FACT: i32 = 26;
const LOW_FACT: i32 = 18;
/// What encrypted connections rest on. Parts of it have been audited, some
/// years ago; what DuffOS makes of them has not.
const CRYPTOGRAPHY: &str = t!("HTTPS uses the cryptography of the RustCrypto project. Nobody has audited it as a whole.");
/// Height of a line of these words, and the room above and below them.
const LINE: i32 = 18;
const GAP: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The button that asks how many processors are to be used.
    Processors,
}

type Place<'a> = page::Place<'a, Part>;

pub struct About {
    /// The name of the processor, how many of them the computer has and how
    /// many the system uses: none of that changes while it runs.
    processor: String,
    present: usize,
    in_use: usize,
    /// Whether the firmware asks for signatures, and whose the kernel has. `None` for what
    /// could not be read.
    secure_boot: Option<SecureBoot>,
    signer: Option<Option<String>>,
}

/// A number of bytes as mebibytes with one decimal, such as `511.4 MiB`, in
/// the language in use.
fn mib(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    format!("{} MiB", locale().decimal(bytes / MIB * 10 + bytes % MIB * 10 / MIB))
}

/// A span of time in words: "42 s", "5 min", "2 h 13 min".
fn duration_text(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    match (seconds / 3600, seconds % 3600 / 60) {
        (0, 0) => format!("{seconds} s"),
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

impl About {
    /// The facts of the page: what they are called and what they are.
    fn facts(&self, settings: &Settings) -> Vec<(&'static str, String)> {
        let info = system::info();
        let of = |all: u64, free: u64| tf!("{size}, {free} free", size = mib(all), free = mib(free));
        let disk = match fs::info() {
            Ok(info) => format!("\"{}\": {}", info.label, of(info.total_bytes, info.free_bytes)),
            Err(error) => tf!("not available ({error})", error = shown(&error)),
        };
        let screen = match (info.screen, info.native_screen) {
            (Some(size), Some(native)) if native != size => {
                tf!("{size} (its own size is {native})", size = size, native = native)
            }
            (Some(size), _) => format!("{size}"),
            (None, _) => String::from(tr("none")),
        };
        let mut facts = vec![(tr("System"), format!("DuffOS {}", info.version))];
        let start = boot::info().ok();
        if let Some(before) = start.as_ref().and_then(|start| start.before.as_ref()) {
            facts.push((tr("Version before"), tf!("DuffOS {version} (F8 at the start)", version = before)));
        }
        if let Some(failed) = start.as_ref().and_then(|start| start.failed.as_ref()) {
            facts.push((tr("Last update"), tf!("{version} did not get to the desktop", version = failed)));
        }
        facts.push((tr("Processor"), self.processor.clone()));
        if self.present > 1 {
            facts.push((tr("Processors"), self.processors_words(settings)));
        }
        facts.extend([
            (tr("Memory"), of(info.memory_bytes, info.memory_free_bytes)),
            (tr("Disk"), disk),
            (tr("Screen"), screen),
        ]);
        facts.extend(self.secure_boot_words().map(|words| ("Secure Boot", tr(words).into())));
        if let Some(Some(name)) = &self.signer {
            facts.push((tr("Signed by"), name.clone()));
        }
        facts.push((tr("Running for"), duration_text(time::uptime_ms())));
        facts
    }

    /// How Secure Boot stands, and what that means for this kernel.
    fn secure_boot_words(&self) -> Option<&'static str> {
        Some(match (self.secure_boot?, &self.signer) {
            (SecureBoot::NotOffered, _) => t!("not offered by this computer"),
            (SecureBoot::On, _) => t!("on; it has accepted this kernel"),
            (SecureBoot::SetupMode, _) => t!("without keys, it accepts everything"),
            (SecureBoot::Off, Some(None)) => t!("off; it would refuse this kernel"),
            (SecureBoot::Off, Some(Some(_))) => t!("off; this kernel is signed"),
            (SecureBoot::Off, None) => t!("off"),
        })
    }

    // --- The processors ---------------------------------------------------------

    /// How many processors the system will use after a restart.
    fn next_in_use(&self, settings: &Settings) -> usize {
        match settings.processors as usize {
            0 => self.present,
            count => count.min(self.present),
        }
    }

    fn processors_words(&self, settings: &Settings) -> String {
        let next = self.next_in_use(settings);
        let now = if self.in_use == self.present {
            tf!("{count}, all in use", count = self.present)
        } else {
            tf!("{count}, {used} in use", count = self.present, used = self.in_use)
        };
        if next == self.in_use { now } else { tf!("{now}; {next} after a restart", now = now, next = next) }
    }

    /// Asks how many processors the system is to use.
    fn choose_processors(&mut self, place: &mut Place<'_>) {
        let choice = |label: String| Choice { icon: Icon::Computer, label };
        let mut choices = vec![choice(tf!("All of them ({count})", count = self.present))];
        choices.extend((1..self.present).map(|count| choice(count.to_string())));
        let set = place.settings().processors as usize;
        let text = tr("How many processors is DuffOS to use? That holds from its next start on.");
        // The row of a number is the number; row 0 is all of them, as it is in
        // the registry.
        let chooser = Chooser::new(tr("Processors"), text, choices).selected(if set < self.present { set } else { 0 });
        if let Some(row) = place.choose(self, chooser) {
            place.change(self, |settings| settings.processors = row as u32);
        }
    }

    fn button_rect(area: Rect) -> Rect {
        let y = area.bottom() - theme::CONTROL_HEIGHT;
        Rect::new(area.x, y, widgets::button_width(tr(PROCESSORS)), theme::CONTROL_HEIGHT)
    }
}

impl Page for About {
    type Part = Part;

    fn new(_: &Settings) -> Self {
        let (present, in_use) = system::processors();
        Self {
            processor: system::info().processor,
            present,
            in_use,
            secure_boot: boot::info().ok().map(|start| start.secure_boot),
            signer: boot::signer().ok(),
        }
    }

    fn title(&self) -> &'static str {
        t!("About")
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Info)
    }

    fn about(&self) -> &'static str {
        t!("This system and the computer it runs on.")
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn stops(&self, _: &Place<'_>) -> Vec<Part> {
        // With one processor there is nothing to choose.
        if self.present > 1 { vec![Part::Processors] } else { Vec::new() }
    }

    fn part_at(&self, place: &Place<'_>, x: i32, y: i32) -> Option<Part> {
        let button = self.present > 1 && Self::button_rect(place.area()).contains(x, y);
        button.then_some(Part::Processors)
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let content = place.area();
        let mut bottom = content.bottom();
        if self.present > 1 {
            let button = Self::button_rect(content);
            widgets::button(painter, button, tr(PROCESSORS), Look::Plain, place.touch(Part::Processors));
            bottom = button.y - GAP;
        }
        let facts = self.facts(place.settings());
        let words = widgets::wrap(tr(CRYPTOGRAPHY), content.w as usize / font::CELL_W);
        let count = facts.len() as i32;
        bottom -= GAP + words.len() as i32 * LINE;
        let mut y = content.y;
        // In a window that is too low for all of it the picture is left out: the
        // first fact names the system as well.
        if bottom - y >= HEAD + count * LOW_FACT {
            painter.icon(Icon::Logo, icons::HUGE, content.x, y, theme::ACCENT);
            painter.bold(content.x + icons::HUGE as i32 + 12, y + 8, "DuffOS", theme::TEXT);
            y += HEAD;
        }
        let step = ((bottom - y) / count).clamp(LOW_FACT, FACT);
        for (name, value) in facts {
            painter.text(content.x, y, name, theme::TEXT_MUTED);
            painter.text_fitted(content.x + 120, y, &value, content.w - 120, theme::TEXT, font::Weight::Regular);
            y += step;
        }
        y += GAP;
        for line in words {
            painter.text(content.x, y, &line, theme::TEXT_MUTED);
            y += LINE;
        }
    }

    fn told(&self, place: &Place<'_>) -> String {
        // The facts that stay the same from one look to the next.
        let info = system::info();
        let screen = info.screen.map_or(String::from("none"), |size| size.to_string());
        let mut told = format!("About: DuffOS {}; screen {screen}", info.version);
        if self.present > 1 {
            told.push_str(&format!(
                "; processors {}, {} in use, {} after a restart, keyboard on {}",
                self.present,
                self.in_use,
                self.next_in_use(place.settings()),
                place.keyboard_told()
            ));
        }
        if let Ok(start) = boot::info() {
            for (version, what) in [(start.before, "version before"), (start.failed, "did not get to the desktop")] {
                told.extend(version.map(|version| format!("; {what}: {version}")));
            }
        }
        // What every computer has without this is not worth a word.
        if let Some(words) = self.secure_boot_words().filter(|_| self.secure_boot != Some(SecureBoot::NotOffered)) {
            told.push_str(&format!("; Secure Boot {words}"));
        }
        if let Some(Some(name)) = &self.signer {
            told.push_str(&format!("; signed by {name}"));
        }
        told
    }

    fn is_button(&self, _: Part) -> bool {
        true
    }

    fn act(&mut self, place: &mut Place<'_>, _: Part) {
        self.choose_processors(place);
    }
}
