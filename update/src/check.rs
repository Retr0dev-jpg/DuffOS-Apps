//! The daily check, `update.app --check`: it asks for the catalogue without a window, and
//! tells the user once of each newer version. The program of the desktop starts it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::catalogue::{self, Catalogue};
use duffos_sdk::lang::{shown, tf, tr, tr_name};
use duffos_sdk::notify::{self, Kind, Notification};
use duffos_sdk::registry::{self, Value, updates};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::{packages, println, test_line, time, update};

/// The word that has the program do this.
pub const CHECK: &str = "--check";
/// A server that takes longer is left. Nobody waits for the answer.
const LONGEST_MS: u64 = 2 * 60 * 1000;

/// Looks, and tells. Returns the code to end with: 0 if there was a catalogue.
pub fn run() -> i32 {
    let began = time::uptime_ms();
    match catalogue::fetch(&mut || time::uptime_ms().saturating_sub(began) < LONGEST_MS) {
        Ok(catalogue) => {
            let news = News::of(&catalogue);
            println!("{}", news.sentence());
            news.tell();
            0
        }
        Err(why) => {
            println!("{}", shown(&why));
            super::NOT_TAKEN
        }
    }
}

/// The newer versions that there are.
struct News {
    /// That of the system, unless it is waiting for the next start already.
    system: Option<String>,
    /// Those of installed programs: the id, the name and the version of each.
    programs: Vec<(String, String, String)>,
}

impl News {
    fn of(catalogue: &Catalogue) -> Self {
        let installed = catalogue::installed(&packages::installed());
        let programs = catalogue.updates(&installed).into_iter().map(|update| {
            let program = update.program;
            (program.id.clone(), String::from(tr_name(&program.name)), program.version.clone())
        });
        let programs = programs.collect();
        let newer = catalogue.newer_system(&system::version()).map(|system| system.version.clone());
        // One that runs from an image is not updated, so there is nothing to say.
        let is_of_use = |version: &String| match update::versions() {
            Ok(versions) => versions.waiting.as_ref() != Some(version),
            Err(why) => why != update::NotEntered::NotInstalled,
        };
        Self { system: newer.filter(is_of_use), programs }
    }

    /// The names of the programs with their versions, for people.
    fn names(&self) -> String {
        let names: Vec<String> = self.programs.iter().map(|(_, name, version)| format!("{name} {version}")).collect();
        names.join(", ")
    }

    fn sentence(&self) -> String {
        let system = self.system.as_ref().map(|version| tf!("DuffOS {version} is available.", version = version));
        let programs = (!self.programs.is_empty()).then(|| tf!("Newer versions of programs: {names}.", names = self.names()));
        match (system, programs) {
            (Some(system), Some(programs)) => format!("{system} {programs}"),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => tr("Everything is up to date.").into(),
        }
    }

    /// Tells the user, unless every one of these was told before. What was told is kept: the
    /// versions that there are now, so that it does not grow.
    fn tell(&self) {
        let mut all: Vec<String> = self.system.iter().map(|version| format!("system {version}")).collect();
        all.extend(self.programs.iter().map(|(id, _, version)| format!("{id} {version}")));
        let told = registry::read_text(updates::TOLD).unwrap_or_default();
        let is_new = |one: &String| !told.split(',').any(|known| known.trim() == one);
        if !all.iter().any(is_new) {
            let known = if all.is_empty() { "none" } else { told.as_str() };
            test_line!("update", "has nothing new to tell (available: {known})");
        } else if !self.show() {
            // Tomorrow then.
            return;
        }
        let now = all.join(", ");
        if now != told
            && let Err(why) = registry::write(updates::TOLD, &Value::Text(now))
        {
            let _ = system::write_log(LogLevel::Warn, &format!("Update — {} was not stored: {why}", updates::TOLD));
        }
    }

    /// Shows a notification. A click on it opens the page that has what it is about.
    fn show(&self) -> bool {
        let several = |count: usize| tf!("{count} programs have a newer version", count = count);
        let (title, text, page) = match (&self.system, self.programs.as_slice()) {
            (Some(version), []) => {
                let title = tf!("DuffOS {version} is available", version = version);
                (title, tr("It can be installed in Programs and Updates.").into(), super::UPDATES)
            }
            (Some(version), _) => {
                let title = tf!("DuffOS {version} is available", version = version);
                (title, tf!("Newer versions of programs: {names}.", names = self.names()), super::UPDATES)
            }
            (None, [(_, name, version)]) => {
                let title = tf!("{name} {version} is available", name = name, version = version);
                (title, tr("It can be installed in Programs and Updates.").into(), super::PROGRAMS)
            }
            (None, programs) => (several(programs.len()), format!("{}.", self.names()), super::PROGRAMS),
        };
        let shown = notify::show(&Notification { title: &title, text: &text, kind: Kind::Info, argument: Some(page) });
        if let Err(error) = &shown {
            test_line!("update", "no notification: {}", error.message());
        }
        shown.is_ok()
    }
}
