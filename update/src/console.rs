//! The program without a window: it writes lines to whoever has started it, the Command
//! Prompt for one. Nobody can be asked there, so what cannot be undone it does only with
//! [`FORCE`].

use alloc::string::String;

use duffos_sdk::lang::{Plain, locale, said, shown, tf, tr};
use duffos_sdk::update::{self, Doubt, NotEntered, NotTaken, Refusal, Stage, Update};
use duffos_sdk::{Error, println, rights, test_line};

use super::{NOT_TAKEN, log_prepared, log_refusal, what_it_does};

/// Takes an update also if the version before has to go for it, or if the computer will most
/// likely not start it.
pub const FORCE: &str = "-f";

/// Takes the update in `file`, or says why not. Returns the code to end with.
pub fn take(file: &str, force: bool) -> i32 {
    match try_to(file, force) {
        Ok(code) => code,
        // Whoever has left the question knows why nothing happens.
        Err(NotTaken::NotEntered(NotEntered::System(Error::Cancelled))) => {
            println!("{}", tr("No administrator has allowed it."));
            NOT_TAKEN
        }
        Err(why) => {
            log_refusal(file, &why);
            println!(
                "{}",
                match why {
                    NotTaken::Refused(Refusal::NoMaker) => tr("This DuffOS knows no maker of updates yet.").into(),
                    why => tf!("{file} cannot be taken: {why}.", file = file, why = shown(&why)),
                }
            );
            NOT_TAKEN
        }
    }
}

/// Checks the update. The partition the computer starts from is everybody's, as the system
/// is: on a computer with accounts an administrator has to allow what comes behind the first
/// look at the file. He allows it until the program ends, so also what is written then.
fn check(file: &str) -> Result<Update, NotTaken> {
    match update::check_file(file, |_, _, _| true) {
        Err(NotTaken::NotEntered(NotEntered::System(error))) if rights::needs_administrator(error) => {
            let update = update::known(file)?;
            let wish = said!("Update to DuffOS {version}", version = Plain(&update.head.description.version));
            rights::as_administrator(&wish).map_err(NotEntered::System)?;
            update::check_file(file, |_, _, _| true)
        }
        checked => checked,
    }
}

fn try_to(file: &str, force: bool) -> Result<i32, NotTaken> {
    let checked = check(file)?;
    let Update { update, gives_up, doubt, .. } = &checked;
    let (head, description) = (&update.head, &update.head.description);
    let version = &description.version;
    println!(
        "{}",
        tf!(
            "DuffOS {version} of {date}, signed by {maker}: {count} files, {size}.",
            version = version,
            date = description.date,
            maker = shown(&update.maker),
            count = head.files.len(),
            size = locale().size(head.bytes)
        )
    );
    if !description.about.is_empty() {
        println!("{}", description.about);
    }
    if let Some(before) = gives_up {
        println!("{}", tf!("DuffOS {before} has to make room for it, and one cannot go back to it any more.", before = before));
    }
    if let Some(doubt) = doubt {
        println!("{}", shown(doubt));
    }
    // Whoever says -f has read everything that speaks against it.
    if !force && (gives_up.is_some() || doubt.as_ref().is_some_and(Doubt::is_likely_refused)) {
        println!("{}", tr("Nothing was changed. With -f it is taken all the same."));
        return Ok(NOT_TAKEN);
    }

    let mut before: Option<(Stage, String)> = None;
    update::take_file(file, &checked, |stage, name, _| {
        if before.as_ref().is_none_or(|(old, _)| *old != stage) {
            match stage {
                Stage::Writing => println!("{}", tr("Writing it...")),
                Stage::Checking => println!("{}", tr("Reading it again...")),
                // The next line says that it is done.
                Stage::Entering => {}
            }
        }
        // For the scenario that switches the machine off in the middle.
        if before.as_ref().is_none_or(|(old, last)| *old != stage || last != name) {
            test_line!("update", "{} {name}", what_it_does(stage));
            before = Some((stage, name.into()));
        }
        true
    })?;
    log_prepared(version, head.files.len(), head.bytes);
    println!("{}", tf!("DuffOS {version} is ready. It is used from the next start.", version = version));
    Ok(0)
}
