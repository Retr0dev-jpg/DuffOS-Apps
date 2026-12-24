//! "Open with": the user chooses the program a file is opened with.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_sdk::gui::icons::Icon;
use duffos_sdk::gui::widgets::{Choice, Chooser};
use duffos_sdk::lang::{shown, tf, tr, tr_name};
use duffos_sdk::programs::{self, Kind, types};
use duffos_sdk::registry::{self, Value};

/// A program that asks, and what it needs its window for.
pub trait Asker {
    /// Shows the panel, and returns the choice and whether the box was ticked.
    fn choose(&mut self, chooser: Chooser) -> Option<(usize, bool)>;
    /// Tells the user something that went wrong.
    fn tell(&mut self, title: &str, text: &str);
    /// Files of a kind are opened with another program from now on.
    fn kinds_changed(&mut self);
    /// Says something in English to the tests.
    fn note(&mut self, line: &str);
}

/// Asks which program a file is to be opened with: those the system knows
/// that say they open such files, and those the registry names for the kind.
/// Returns the file of the program that was chosen. If the user asks for it,
/// files of the kind are opened with that program from now on.
pub fn ask_program(asker: &mut dyn Asker, name: &str, kind: &Kind) -> Option<String> {
    let ending = types::ending(name);
    let mut offered: Vec<(programs::Known, Choice)> = Vec::new();
    for program in programs::known() {
        // A program whose file says nothing cannot be started either.
        let Ok(about) = programs::about(&program.file) else {
            continue;
        };
        let named = kind.program.as_deref() == Some(program.id.as_str()) || kind.others.contains(&program.id);
        if named || types::claims(&about.opens, &ending) {
            let choice = Choice {
                icon: Icon::from_description(&about.icon).unwrap_or(Icon::Program),
                label: String::from(tr_name(&about.name)),
            };
            offered.push((program, choice));
        }
    }
    if offered.is_empty() {
        asker.note(&alloc::format!("no program opens {name}"));
        asker.tell(
            tr("No program opens this file"),
            &tf!(
                "{name} is a {kind}, and none of the programs DuffOS knows says that it opens such files.",
                name = name,
                kind = shown(&kind.name)
            ),
        );
        return None;
    }
    let usual = offered.iter().position(|(program, _)| kind.program.as_deref() == Some(program.id.as_str()));
    let text = match usual {
        Some(_) => tf!("Choose the program to open {name} with.", name = name),
        None => tf!(
            "No program is set for files like {name} ({kind}). Choose the program to open it with.",
            name = name,
            kind = shown(&kind.name)
        ),
    };
    // Only a kind that has a name of its own can be given a program.
    let key = types::key_of(&ending, "program");
    let choices = offered.iter().map(|(_, choice)| choice.clone()).collect();
    let mut chooser = Chooser::new(tr("Open with"), &text, choices).selected(usual.unwrap_or(0)).accept(tr("Open"));
    if key.is_some() {
        chooser = chooser.tick(&tf!("Always open .{ending} files with this program", ending = ending));
    }
    let (index, always) = asker.choose(chooser)?;
    let (program, choice) = offered.swap_remove(index);
    if let Some(key) = key.filter(|_| always) {
        match registry::write(&key, &Value::Text(program.id.clone())) {
            Ok(_) => {
                asker.note(&alloc::format!("{key} = {}", program.id));
                asker.kinds_changed();
            }
            Err(error) => asker.tell(
                tr("The choice could not be kept"),
                &tf!(
                    "{name} is opened in {program} this once. That .{ending} files are always opened with it could not be written down: {why}.",
                    name = name,
                    program = choice.label,
                    ending = ending,
                    why = shown(&error)
                ),
            ),
        }
    }
    Some(program.file)
}
