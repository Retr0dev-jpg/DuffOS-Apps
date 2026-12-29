//! Properties of one thing, and the rights behind them: who may do what with it.

use alloc::format;
use alloc::string::String;

use duffos_explorer::ops::Halt;
use duffos_explorer::rights::Can;
use duffos_sdk::gui::widgets::{self, Dialog};
use duffos_sdk::lang::{Plain, said, tf, tr};
use duffos_sdk::test_line;
use files::owners::Rights;
use files::work::{self, Kind, Task};
use files::{Asking, Disk};

use super::{Done, View};

impl View {
    /// Shows facts about something. For the file or folder at `thing`, if its volume keeps
    /// rights, they lead on to these.
    pub(super) fn show_facts(&mut self, facts: &[(&str, String)], thing: Option<(String, bool)>) {
        let rights = thing.and_then(|(path, is_folder)| Rights::of(&mut Disk, &path, is_folder)).filter(Rights::can_be_changed);
        let mut dialog = Dialog::facts(tr("Properties"), facts);
        if rights.is_some() {
            dialog = dialog.leading_to(tr("Rights..."));
        }
        let answer = self.ask(dialog).0;
        if let Some(rights) = rights.filter(|_| answer == 0) {
            self.change_rights(&rights);
        }
    }

    /// Lets the user say who may do what with something, and does it.
    fn change_rights(&mut self, rights: &Rights) {
        let mut dialog = Dialog::confirm(tr("Rights"), &rights.whose(), &[tr("OK"), tr("Cancel")]);
        for (words, ticked) in rights.boxes() {
            dialog = dialog.tick(&words, ticked);
        }
        if self.ask_with(&mut dialog) != 0 {
            return;
        }
        let (change, inside) = rights.wanted(dialog.ticks());
        let (path, name) = (rights.path(), rights.name());
        let disk = Asking::to(said!("Change the rights of {name}", name = Plain(name)), [path]);
        let whole = String::from(path);
        // What is in the folder counts only if it is changed as well.
        let task = Task::new(Kind::Rights, if inside { core::slice::from_ref(&whole) } else { &[] });
        let Done { result: changed, disk, .. } =
            self.busy(&work::heading(&task), &task, disk, move |files, go_on| change.apply(files, &whole, inside, go_on));
        self.sync();
        match changed {
            Ok(count) => {
                let after = change.of(rights.access());
                let (owner, others) = (Can::owner(after).letters(), Can::others(after).letters());
                test_line!("explorer", "rights of {path}: {owner} {others}, {count} changed");
                self.message = tf!("The rights of {name} are changed", name = name);
            }
            Err((_, Halt::Stopped)) => {
                self.message = tf!("Stopped: the rights are changed only for a part of {name}.", name = name);
            }
            Err((what, Halt::Error(error))) => {
                let title = tf!("The rights of {name} cannot be changed", name = name);
                self.tell_why(&disk, &title, &format!("{what}: {}", widgets::explain(error)));
            }
        }
    }
}
