//! Installing programs that the catalogue has: one that the user wants with what it needs,
//! or every newer version there is.
//!
//! First all of the packages are fetched, then they are installed one after another, each
//! the way the Installer does it: a package is whole or not there, whenever the power goes.
//! So a network that fails has changed nothing, and between two packages it can be stopped.
//! The user has been asked before, about all of them at once, and so has an administrator.
//!
//! What the program may do that the user has chosen, and to which servers it may go, the
//! question has said, from what the catalogue has about it. That is allowed with the yes, as
//! with the Installer, if the package that came says the same. About everything else, and for
//! what comes along or is only brought up to date, the user is asked when it is needed.
//!
//! The key of the catalogue vouches for the packages in it. A package that somebody has
//! signed is looked at all the same: a version of another maker does not take the place of
//! one that is installed.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use duffos_desk::shortcut::{self, Shortcut};
use duffos_desk::standard;
use duffos_sdk::catalogue::{self, Program};
use duffos_sdk::gui::widgets;
use duffos_sdk::lang::{Say, Speaker, say, tr_name};
use duffos_sdk::permissions::{Agreed, Agreement};
use duffos_sdk::packages::{self, ENDING, Here, InstallError, Keyring, Maker, Recovered, Refusal};
use duffos_sdk::system::{self, LogLevel};
use duffos_sdk::test_line;
use files::Disk;

use super::fetch::{self, NotFetched};
use super::work::{Far, Step, Work};

/// What is to be installed.
pub struct Order {
    /// The programs, in the order of installing: what one needs is before it.
    pub programs: Vec<Program>,
    /// The id of the one the user has chosen. The others come with it, and without one of
    /// them it is not installed. `None`: these are newer versions, each for itself.
    pub wanted: Option<String>,
    /// What the user agrees to with that, if the catalogue says what the program asks for.
    pub agreed: Option<Agreed>,
    /// The chosen one gets a shortcut on the desktop.
    pub on_desktop: bool,
}

impl Order {
    /// The program the user has chosen.
    pub fn chosen(&self) -> Option<&Program> {
        let wanted = self.wanted.as_ref()?;
        self.programs.iter().find(|program| program.id == *wanted)
    }

    pub fn bytes(&self) -> u64 {
        self.programs.iter().map(|program| program.file.bytes).sum()
    }

    /// The bytes of it that are not in the folder for downloads yet.
    fn missing(&self) -> u64 {
        self.programs.iter().map(|program| fetch::missing(&program.file, &package_of(program))).sum()
    }
}

/// What the package of a program is called in the folder for downloads.
fn package_of(program: &Program) -> String {
    format!("{}-{}.{ENDING}", program.id, program.version)
}

/// Why a program was not installed. The text reads on after a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotInstalled {
    Fetched(NotFetched),
    Refused(Refusal),
    /// It is not the program that the catalogue says, or another version of it.
    Another,
    Broken(InstallError),
}

impl Say for NotInstalled {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NotInstalled::Fetched(why) => why.say(to),
            NotInstalled::Refused(why) => why.say(to),
            NotInstalled::Another => say!(to, "the package holds another program than the catalogue says"),
            NotInstalled::Broken(why) => why.say(to),
        }
    }
}

impl fmt::Display for NotInstalled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl NotInstalled {
    /// Whether the next program would not be installed either: it is not about this one.
    fn is_general(&self) -> bool {
        match self {
            NotInstalled::Fetched(why) => why.is_general(),
            NotInstalled::Refused(why) => matches!(why, Refusal::NoRoom { .. } | Refusal::Busy | Refusal::System(_)),
            NotInstalled::Another => false,
            NotInstalled::Broken(_) => true,
        }
    }

    /// Whether it may go better the next time without anybody having made another catalogue.
    pub fn may_go_away(&self) -> bool {
        matches!(self, NotInstalled::Fetched(_)) || self.is_general()
    }
}

/// What came of an order.
pub struct Outcome {
    pub order: Arc<Order>,
    /// The programs that are installed now, by their places in the order.
    pub done: Vec<usize>,
    /// Those that are not, and why.
    pub wrong: Vec<(usize, NotInstalled)>,
    /// Somebody wanted it to stop, and some were not reached.
    pub is_stopped: bool,
    /// The chosen one is on the desktop.
    pub is_on_desktop: bool,
}

/// The name and the version, as the log has them.
fn name_of(program: &Program) -> String {
    format!("{} {}", program.name, program.version)
}

impl Work {
    /// Fetches the packages and installs them.
    pub fn install(&mut self, order: Arc<Order>) -> Outcome {
        let mut outcome =
            Outcome { order: order.clone(), done: Vec::new(), wrong: Vec::new(), is_stopped: false, is_on_desktop: false };
        let packages = self.fetch_all(&order, &mut outcome);
        self.install_all(&order, &packages, &mut outcome);
        outcome
    }

    /// Fetches every package. Returns the place of each in the order, and its file; none if
    /// it is of no use to go on.
    fn fetch_all(&mut self, order: &Order, outcome: &mut Outcome) -> Vec<(usize, String)> {
        let all = 2 * order.bytes();
        let mut fetched = Vec::new();
        let mut before = 0;
        // All of them lie there before the first one is installed. If there is no room for the
        // last one, the others need not come either.
        if let Err(why) = fetch::has_room(order.missing()) {
            let place = order.programs.iter().position(|program| Some(&program.id) == order.wanted.as_ref()).unwrap_or(0);
            fetch::log_failure(&name_of(&order.programs[place]), &why);
            outcome.wrong.push((place, NotInstalled::Fetched(why)));
            return Vec::new();
        }
        for (place, program) in order.programs.iter().enumerate() {
            let what = format!("{} {}", tr_name(&program.name), program.version);
            let mut progress =
                |done, _| self.goes_on(Far { done: before + done, all, what: what.clone(), step: Some(Step::Fetches) });
            match fetch::fetch(&program.file, &package_of(program), &mut progress) {
                Ok(path) => fetched.push((place, path)),
                Err(why) => {
                    fetch::log_failure(&name_of(program), &why);
                    if why.is_stopped() {
                        outcome.is_stopped = true;
                        return Vec::new();
                    }
                    let ends = order.wanted.is_some() || why.is_general();
                    outcome.wrong.push((place, NotInstalled::Fetched(why)));
                    if ends {
                        return Vec::new();
                    }
                }
            }
            before += program.file.bytes;
        }
        fetched
    }

    fn install_all(&mut self, order: &Order, packages: &[(usize, String)], outcome: &mut Outcome) {
        if packages.is_empty() {
            return;
        }
        put_right();
        let (keys, _) = packages::known_makers();
        let all = 2 * order.bytes();
        let mut before = order.bytes();
        for (index, (place, file)) in packages.iter().enumerate() {
            let program = &order.programs[*place];
            let far = Far {
                done: before,
                all,
                what: format!("{} {}", tr_name(&program.name), program.version),
                step: Some(Step::Installs),
            };
            let is_last = index + 1 == packages.len();
            let goes_on = if is_last { self.begin_the_last(far.clone()) } else { self.goes_on(far.clone()) };
            if !goes_on {
                outcome.is_stopped = true;
                return;
            }
            test_line!("update", "installs {} {}", program.id, program.version);
            let agreed = order.agreed.as_ref().filter(|_| order.wanted.as_ref() == Some(&program.id));
            let installed = install(program, file, &keys, agreed, |copied| self.tell(Far { done: before + copied, ..far.clone() }));
            fetch::forget(file);
            before += program.file.bytes;
            match installed {
                Ok(()) => outcome.done.push(*place),
                Err(why) => {
                    let _ = system::write_log(
                        LogLevel::Warn,
                        &format!("Update — {} was not installed: {why}", name_of(program)),
                    );
                    let ends = order.wanted.is_some() || why.is_general();
                    outcome.wrong.push((*place, why));
                    if ends {
                        return;
                    }
                }
            }
        }
        if let Some(chosen) = order.chosen().filter(|_| order.on_desktop && outcome.wrong.is_empty()) {
            outcome.is_on_desktop = put_on_desktop(chosen);
        }
    }
}

/// Undoes an installation that did not end, before another begins: that of a program that was
/// ended in the middle of it, since the system has started. The Installer does the same.
fn put_right() {
    let what = match packages::recover() {
        Ok(Recovered::Nothing) => return,
        Ok(found) => format!("{found}"),
        // The check of the next package says that nothing can be installed until that is done.
        Err(why) => format!("what an installation left behind could not be put right: {why}"),
    };
    let _ = system::write_log(LogLevel::Warn, &format!("Update — {what}"));
}

/// Installs one package, and writes that down. `agreed` is what the user has said yes to.
fn install(
    program: &Program,
    file: &str,
    keys: &Keyring,
    agreed: Option<&Agreed>,
    mut progress: impl FnMut(u64),
) -> Result<(), NotInstalled> {
    let mut here = Here;
    let (head, plan) = packages::check_file(&mut here, file, keys).map_err(NotInstalled::Refused)?;
    let description = &head.description;
    if (&description.id, &description.version) != (&program.id, &program.version) {
        return Err(NotInstalled::Another);
    }
    // Somebody may have installed this version meanwhile, or a later one.
    if plan.order != Ordering::Greater {
        return Ok(());
    }
    // The version before has to be there still for this one to be held against it.
    let agreement = agreed.and_then(|agreed| Agreement::to(file, &head, &plan).filter(|agreement| agreement.agreed == *agreed));
    packages::install_file(&mut here, file, &head, &plan, |_, copied| progress(copied)).map_err(NotInstalled::Broken)?;
    let (name, version, folder) = (&description.name, &description.version, &plan.folder);
    let done = match &plan.replaces {
        Some(old) => format!("Replaced {} {} with {name} {version} in {folder}", old.name, old.version),
        None => format!("Installed {name} {version} in {folder}"),
    };
    let from = catalogue::address(&program.file).map_or_else(String::new, |address| format!(" (from {address})"));
    let signed = match plan.maker {
        Maker::Nobody => String::new(),
        maker => format!(", signed by {maker}"),
    };
    let _ = system::write_log(LogLevel::Ok, &format!("{done}{from}{signed}"));
    if let Some(agreement) = agreement {
        keep(&agreement, name);
    }
    Ok(())
}

/// Writes down what the user has agreed to. Without that he is asked when the program needs something.
fn keep(agreement: &Agreement, name: &str) {
    let what = agreement.told();
    let _ = match agreement.keep() {
        Ok(()) if what.is_empty() => return,
        Ok(()) => system::write_log(LogLevel::Info, &format!("Allowed {name}: {what} (when it was installed)")),
        Err(error) => {
            system::write_log(LogLevel::Warn, &format!("Update — what {name} may do was not written down: {}", error.message()))
        }
    };
}

/// Puts a shortcut to a program on the desktop. That it did not work is only for the log: the
/// program is in the Menu.
fn put_on_desktop(program: &Program) -> bool {
    let placed = shortcut::place(&mut Disk, standard::FOLDER, &program.name, &Shortcut::to_program(&program.id));
    if let Err(error) = &placed {
        let why = widgets::explain_in_english(*error);
        let _ = system::write_log(
            LogLevel::Warn,
            &format!("Update — no shortcut to {} could be put on the desktop: {why}", program.name),
        );
    }
    placed.is_ok()
}
