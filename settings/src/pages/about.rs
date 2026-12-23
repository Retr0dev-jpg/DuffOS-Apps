//! The page "About" of Settings: this system and the computer it runs on.
//! There is nothing to set on it.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::convert::Infallible;
use core::fmt;

use duffos_sdk::gui::font;
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::painter::Painter;
use duffos_sdk::gui::theme;
use duffos_sdk::lang::shown;
use duffos_sdk::registry::system::Settings;
use duffos_sdk::system;
use duffos_sdk::{files as fs, time};

use crate::page::{self, Page};

/// The picture of the page: the letter i in a circle, in lines. It is a
/// drawing of this program's own: the picture the system has for "about"
/// is a coloured one.
const ICON: &str = "tint ring 32 32 25 5, disc 32 20 4, line 32 30 32 46 6";
/// How often the page looks at the system again.
const REFRESH_MS: u64 = 2000;

/// The keyboard and the pointer find nothing here.
type Place<'a> = page::Place<'a, Infallible>;

pub struct About {
    /// The name of the processor, which does not change.
    processor: String,
}

/// A number of bytes as mebibytes with one decimal, such as `511.4 MiB`.
struct Mib(u64);

impl fmt::Display for Mib {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const MIB: u64 = 1024 * 1024;
        write!(f, "{}.{} MiB", self.0 / MIB, self.0 % MIB * 10 / MIB)
    }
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
    fn facts(&self) -> Vec<(&'static str, String)> {
        let info = system::info();
        let memory = format!("{}, {} free", Mib(info.memory_bytes), Mib(info.memory_free_bytes));
        let disk = match fs::info() {
            Ok(info) => format!("\"{}\": {}, {} free", info.label, Mib(info.total_bytes), Mib(info.free_bytes)),
            Err(error) => format!("not available ({})", shown(&error)),
        };
        let screen = match (info.screen, info.native_screen) {
            (Some(size), Some(native)) if native != size => format!("{size} (the screen's own size is {native})"),
            (Some(size), _) => format!("{size}"),
            (None, _) => String::from("none"),
        };
        vec![
            ("System", format!("DuffOS {}", info.version)),
            ("Processor", self.processor.clone()),
            ("Memory", memory),
            ("Disk", disk),
            ("Screen", screen),
            ("Running for", duration_text(time::uptime_ms())),
        ]
    }
}

impl Page for About {
    type Part = Infallible;

    fn new(_: &Settings) -> Self {
        Self {
            processor: system::info().processor,
        }
    }

    fn title(&self) -> &'static str {
        "About"
    }

    fn icon(&self) -> Icon {
        Icon::from_description(ICON).unwrap_or(Icon::Info)
    }

    fn about(&self) -> &'static str {
        "This system and the computer it runs on."
    }

    fn every_ms(&self) -> Option<u64> {
        Some(REFRESH_MS)
    }

    fn paint(&self, painter: &mut Painter<'_, '_>, place: &Place<'_>) {
        let content = place.area();
        painter.icon(Icon::Logo, icons::HUGE, content.x, content.y, theme::ACCENT);
        painter.bold(content.x + icons::HUGE as i32 + 12, content.y + 8, "DuffOS", theme::TEXT);
        let mut y = content.y + icons::HUGE as i32 + 20;
        for (name, value) in self.facts() {
            painter.text(content.x, y, name, theme::TEXT_MUTED);
            painter.text_fitted(content.x + 120, y, &value, content.w - 120, theme::TEXT, font::Weight::Regular);
            y += 26;
        }
    }

    fn told(&self, _: &Place<'_>) -> String {
        let facts = self.facts();
        // The facts that stay the same from one look to the next.
        format!("About: {}; screen {}", facts[0].1, facts[4].1)
    }
}
