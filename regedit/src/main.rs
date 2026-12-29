//! Registry Editor: the registry of DuffOS in a window.
//!
//! On the left the folders of the registry: the branches `system`, `user`, `types`
//! and `apps`, and the folders below them, as the keys name them. On the
//! right the values of the folder that is chosen, each with its kind and
//! what it holds. Below them the value that is chosen, to be changed: in a
//! field, or with a switch for yes or no, and "Save". At the top the way to
//! the folder, a field that looks for words in the keys and the values of
//! the whole registry, "New value" and "Delete".
//!
//! A setting of the system that nothing is stored for shows too, in grey
//! and marked "default": it is what the system uses then, and "Save"
//! stores it. `reg` at the Command Prompt shows only what is stored.
//!
//! What the user has set for himself, in `user`, holds in the place of what `system` says
//! for the whole computer. So it is said beside a value of `system` if there is one of the
//! user's, and beside that whose place it takes.
//!
//! A value is written with the same call as `reg set` at the Command
//! Prompt: the system uses it at once, and its log has a line for every
//! value of the system that changes. The Registry Editor is a program of
//! the system, so it may change every key, on a computer with accounts those that are
//! everybody's with the word of an administrator; the registry checks each value
//! as it does for everybody. What another program changes while the window
//! is open shows half a second later.
//!
//! The window speaks the language of the user, and follows at once when
//! another one is chosen. The names of the registry and what its values hold
//! are the same in every language, and are shown as they are written: "yes" is
//! what has to be typed for a new value, too. The tests are told in English
//! what the window shows, and what it has said as it said it.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_registry::{key, programs};
use duffos_sdk::appearance::{self, Language};
use duffos_sdk::gui::canvas::{Canvas, Corners, Rect};
use duffos_sdk::gui::font::{self, Weight};
use duffos_sdk::gui::icons::{self, Icon};
use duffos_sdk::gui::keyboard::{Key, KeyEvent};
use duffos_sdk::gui::painter::{Painter, text_y};
use duffos_sdk::gui::theme;
use duffos_sdk::gui::widgets::{self, Dialog, Edited, Look, Scrollbar, TextField, Touch};
use duffos_sdk::gui::window::{MouseButton, Window, WindowEvent};
use duffos_sdk::lang::{self, Plain, Said, said, t, tf, tr};
use duffos_sdk::registry::{self, Value, Watch};
use duffos_sdk::{Error, env, println, rights, test_line, time};

// The size of the client area of a new window, and the smallest the
// program can work with.
duffos_sdk::program! {
    main: main,
    id: programs::REGISTRY_EDITOR,
    name: "Registry Editor",
    version: env!("CARGO_PKG_VERSION"),
    window: "720x480",
    window_min: "560x360",
    icon: "registry",
    // One window at most: asking for it again brings that one to the front.
    single: "yes",
}

/// Blank space around the parts of the window.
const MARGIN: i32 = 12;
/// Height of the bar at the top.
const TOOLBAR: i32 = theme::TOOLBAR_HEIGHT;
/// Width of the list of folders.
const TREE_WIDTH: i32 = 190;
/// How far a folder stands in from the one it is in.
const INDENT: i32 = 14;
/// Height of a row of the folders and of the values.
const ROW: i32 = theme::ROW_HEIGHT;
/// Height of the line that names the columns of the values.
const HEADING: i32 = 26;
/// Height of the part below the lists, with the value that is chosen.
const EDITOR: i32 = 112;
/// Height of the line at the bottom.
const STATUS: i32 = theme::STATUS_HEIGHT;
/// Width of the field that looks for words.
const SEARCH_WIDTH: i32 = 236;
/// Width of the two buttons beside it, with the words they have in English.
/// What longer ones need more is taken from the field, so that the way to the
/// folder keeps its room.
const BUTTONS_WIDTH: i32 = 184;
/// Width of the column of the kinds, at least: see [`kind_width`].
const KIND_WIDTH: i32 = 100;
/// Rows a notch of the mouse wheel moves by.
const WHEEL_ROWS: isize = 3;
/// How often the registry is looked at for what others changed.
const LOOK_MS: u64 = 500;
/// What the field that looks for words says while it is empty.
const SEARCH: &str = t!("Search keys and values");
/// The branches, in the order the list of folders shows them.
const ROOTS: [&str; 4] = [key::SYSTEM, key::USER, key::TYPES, key::APPS];
/// What is said when the question for an administrator was left.
const NOBODY_ALLOWED: &str = t!("No administrator has allowed it.");

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Search,
    NewValue,
    Delete,
    Folders,
    Values,
    /// The field or the switch of the chosen value.
    Value,
    Cancel,
    Save,
}

/// What the pointer can be over, and pressed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Nothing,
    Folder(usize),
    Row(usize),
    FolderScroll,
    RowScroll,
    Search,
    NewValue,
    Delete,
    Value,
    Cancel,
    Save,
}

#[derive(PartialEq, Eq)]
enum Flow {
    Go,
    End,
}

/// A value the editor shows: one stored in the registry, or a setting of
/// the system that holds while nothing is stored at its key.
#[derive(Clone)]
struct Entry {
    key: String,
    value: Value,
    stored: bool,
}

/// The whole registry, and the settings of the system that nothing is
/// stored for, with what holds for them; in the order of the keys.
fn read_entries() -> Vec<Entry> {
    let mut entries: Vec<Entry> = registry::list("")
        .unwrap_or_default()
        .into_iter()
        .map(|(key, value)| Entry {
            key,
            value,
            stored: true,
        })
        .collect();
    for (key, value) in registry::system::defaults()
        .into_iter()
        .chain(registry::network::defaults())
    {
        if !entries.iter().any(|entry| key::same(&entry.key, key)) {
            entries.push(Entry {
                key: String::from(key),
                value,
                stored: false,
            });
        }
    }
    entries.sort_by_key(|entry| key::lower(&entry.key));
    entries
}

/// Whether a setting of the system holds something while nothing is
/// stored at its key.
fn has_default(key: &str) -> bool {
    registry::system::defaults()
        .into_iter()
        .chain(registry::network::defaults())
        .any(|(known, _)| key::same(known, key))
}

/// The folder a key is in: all of it but its last name.
fn folder_of(key: &str) -> &str {
    key.rsplit_once(key::SEPARATOR)
        .map_or("", |(folder, _)| folder)
}

/// The last name of a key or of a folder.
fn name_of(key: &str) -> &str {
    key.rsplit_once(key::SEPARATOR)
        .map_or(key, |(_, name)| name)
}

/// How deep a folder lies: 0 for a branch.
fn depth_of(folder: &str) -> i32 {
    folder.matches(key::SEPARATOR).count() as i32
}

/// The place of the branch of a folder among [`ROOTS`].
fn root_rank(folder: &str) -> usize {
    let first = folder.split(key::SEPARATOR).next().unwrap_or("");
    ROOTS
        .iter()
        .position(|root| first.eq_ignore_ascii_case(root))
        .unwrap_or(ROOTS.len())
}

/// What a value holds, as the list shows it: a text without its quotes.
fn shown(value: &Value) -> String {
    match value {
        Value::Text(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A number of values, as the tests are told it: `1 value`, `3 values`.
fn values_words(count: usize) -> String {
    format!("{count} {}", if count == 1 { "value" } else { "values" })
}

/// The kind of a value, in words; English, for whoever shows them to hand to
/// `tr`.
fn kind_words(value: &Value) -> &'static str {
    match value {
        Value::Text(_) => t!("Text"),
        Value::Number(_) => t!("Number"),
        Value::YesNo(_) => t!("Yes or no"),
        Value::List(_) => t!("List"),
    }
}

/// The width of the column of the kinds: as wide as the constant says, or as
/// the words of the language need.
fn kind_width() -> i32 {
    let kinds = [Value::Text(String::new()), Value::Number(0), Value::YesNo(false), Value::List(Vec::new())];
    let widest = kinds.iter().map(|value| font::text_width(tr(kind_words(value)))).max().unwrap_or(0);
    KIND_WIDTH.max(widest + 12)
}

/// What the line at the bottom says the values of a folder are kept in.
fn file_of_folder(folder: &str) -> String {
    if folder.eq_ignore_ascii_case(key::APPS) {
        // Every program has a file of its own there.
        let one = registry::file_of(&format!("{folder}/x/x")).unwrap_or_default();
        return one.rsplit_once('/').map(|(all, _)| format!("{all}/")).unwrap_or_default();
    }
    registry::file_of(&format!("{folder}/x")).unwrap_or_default()
}

/// What an administrator is asked for, if the value at a key is everybody's.
fn wish_of(key: &str) -> Said {
    said!("Change {key}", key = Plain(key))
}

/// What the line below a value says about who uses it.
fn hint(key: &str) -> String {
    let lower = key::lower(key);
    let mut names = lower.split(key::SEPARATOR);
    match (names.next(), names.next()) {
        (Some(key::SYSTEM), _) => {
            String::from(tr("A setting of the system: its log has a line when it changes."))
        }
        (Some(key::USER), _) => match registry::system::common(key) {
            Some(common) => tf!("Your own choice, in the place of {key}.", key = common),
            None => String::from(tr("A setting of yours: every user of this computer has his own.")),
        },
        (Some(key::TYPES), Some(ending)) => {
            tf!(
                "About the files that end in .{ending}: the program that opens them, their kind or their picture.",
                ending = ending
            )
        }
        (Some(key::APPS), Some(program)) => {
            tf!("A setting of the program {program}: it may read it only when it starts.", program = program)
        }
        _ => String::new(),
    }
}

/// The folders of the registry: the four branches, and every folder that a
/// key names, each after the one it is in.
fn folders_of(entries: &[Entry]) -> Vec<String> {
    let mut folders: Vec<String> = ROOTS.iter().map(|root| String::from(*root)).collect();
    for entry in entries {
        let names: Vec<&str> = folder_of(&entry.key).split(key::SEPARATOR).collect();
        for end in 1..=names.len() {
            let folder = names[..end].join("/");
            if !folder.is_empty() && !folders.iter().any(|known| key::same(known, &folder)) {
                folders.push(folder);
            }
        }
    }
    folders.sort_by(|first, second| {
        let names = |folder: &str| -> Vec<String> {
            folder.split(key::SEPARATOR).map(key::lower).collect()
        };
        root_rank(first)
            .cmp(&root_rank(second))
            .then_with(|| names(first).cmp(&names(second)))
    });
    folders
}

struct Editor {
    window: Rc<Window>,
    size: (i32, i32),
    focused: bool,
    focus: Focus,
    hover: Part,
    /// What the left button went down on and is still held on.
    pressed: Part,
    /// The whole registry, and the defaults of the system's settings that
    /// nothing is stored for, in the order of the keys.
    entries: Vec<Entry>,
    folders: Vec<String>,
    /// The folder that is chosen, and the first that shows.
    folder: usize,
    folder_top: usize,
    folder_scroll: Scrollbar,
    /// The values the table shows, as places in `entries`; the one that is
    /// chosen, and the first that shows.
    rows: Vec<usize>,
    row: usize,
    top: usize,
    row_scroll: Scrollbar,
    search: TextField,
    /// The text of the chosen value, to change; for yes or no, `flag`.
    field: TextField,
    flag: bool,
    /// What was last done here, or why it could not be done.
    said: String,
    wrong: bool,
    /// Tells when the registry changed, by this program or any other.
    watch: Option<Watch>,
    stale: bool,
    /// The language everything was last said in.
    language: Language,
    /// What the tests were last told.
    told: String,
}

impl Editor {
    fn new(window: Rc<Window>) -> Self {
        let (width, height) = window.size();
        let mut editor = Self {
            window,
            size: (width as i32, height as i32),
            focused: true,
            focus: Focus::Folders,
            hover: Part::Nothing,
            pressed: Part::Nothing,
            entries: Vec::new(),
            folders: Vec::new(),
            folder: 0,
            folder_top: 0,
            folder_scroll: Scrollbar::new(true),
            rows: Vec::new(),
            row: 0,
            top: 0,
            row_scroll: Scrollbar::new(true),
            search: TextField::new(tr(SEARCH)).with_icon(Icon::Search),
            field: TextField::new(""),
            flag: false,
            said: String::new(),
            wrong: false,
            watch: Watch::new("").ok(),
            stale: true,
            language: appearance::look().language,
            told: String::new(),
        };
        editor.load();
        // The first folder that holds values is chosen.
        if let Some(index) = (0..editor.folders.len()).find(|&index| editor.count_in(index) > 0) {
            editor.choose_folder(index);
        }
        editor.fill();
        editor
    }

    // --- What the registry holds -------------------------------------------------

    /// Reads the whole registry again. The folder and the value that were
    /// chosen stay chosen, if they are still there.
    fn load(&mut self) {
        let folder = self.folders.get(self.folder).cloned();
        let chosen = self.chosen().map(|entry| entry.key.clone());
        self.entries = read_entries();
        self.folders = folders_of(&self.entries);
        // A folder whose last value went away is gone too: the one it was
        // in is chosen then.
        let mut wanted = folder.unwrap_or_default();
        self.folder = loop {
            if let Some(index) = self
                .folders
                .iter()
                .position(|known| key::same(known, &wanted))
            {
                break index;
            }
            if !wanted.contains(key::SEPARATOR) {
                break 0;
            }
            wanted = String::from(folder_of(&wanted));
        };
        self.list_rows();
        if let Some(chosen) = chosen
            && let Some(row) = self
                .rows
                .iter()
                .position(|&entry| key::same(&self.entries[entry].key, &chosen))
        {
            self.row = row;
        }
        self.row = self.row.min(self.rows.len().saturating_sub(1));
        self.stale = true;
    }

    fn searching(&self) -> bool {
        !self.search.text().trim().is_empty()
    }

    /// Makes the rows of the table: the values of the chosen folder, or,
    /// while words are looked for, every value whose key or text has them.
    fn list_rows(&mut self) {
        let words = self.search.text().trim().to_ascii_lowercase();
        self.rows = if words.is_empty() {
            let folder = self.folders.get(self.folder).cloned().unwrap_or_default();
            (0..self.entries.len())
                .filter(|&entry| key::same(folder_of(&self.entries[entry].key), &folder))
                .collect()
        } else {
            (0..self.entries.len())
                .filter(|&entry| {
                    let entry = &self.entries[entry];
                    entry.key.to_ascii_lowercase().contains(&words)
                        || shown(&entry.value).to_ascii_lowercase().contains(&words)
                })
                .collect()
        };
        self.stale = true;
    }

    /// How many values lie in a folder itself, not in the folders below it.
    fn count_in(&self, folder: usize) -> usize {
        let Some(folder) = self.folders.get(folder) else {
            return 0;
        };
        self.entries
            .iter()
            .filter(|entry| key::same(folder_of(&entry.key), folder))
            .count()
    }

    /// Where the user has set something for himself in the place of what `key` says for the whole
    /// computer.
    fn own_of(&self, key: &str) -> Option<String> {
        registry::system::personal(key)
            .filter(|own| self.entries.iter().any(|entry| entry.stored && key::same(&entry.key, own)))
    }

    fn chosen(&self) -> Option<&Entry> {
        self.rows
            .get(self.row)
            .and_then(|&entry| self.entries.get(entry))
    }

    /// The folder a new value goes into: the chosen one, or, while words
    /// are looked for, that of the chosen value.
    fn current_folder(&self) -> String {
        if self.searching()
            && let Some(entry) = self.chosen()
        {
            return String::from(folder_of(&entry.key));
        }
        self.folders
            .get(self.folder)
            .cloned()
            .unwrap_or_else(|| String::from(key::SYSTEM))
    }

    fn choose_folder(&mut self, folder: usize) {
        self.folder = folder.min(self.folders.len().saturating_sub(1));
        self.list_rows();
        self.row = 0;
        self.top = 0;
        self.show_folder();
        self.fill();
        self.said.clear();
    }

    fn choose_row(&mut self, row: usize) {
        if row != self.row {
            self.said.clear();
        }
        self.row = row.min(self.rows.len().saturating_sub(1));
        self.show_row();
        self.fill();
    }

    /// Puts the chosen value into the field, or the switch.
    fn fill(&mut self) {
        let (text, flag) = match self.chosen().map(|entry| &entry.value) {
            Some(Value::YesNo(flag)) => (String::new(), *flag),
            Some(value) => (shown(value), false),
            None => (String::new(), false),
        };
        self.field.set_text(&text);
        self.flag = flag;
        self.stale = true;
    }

    /// What the field or the switch holds, as a value of the kind the chosen
    /// value is; or why it cannot be one.
    fn draft(&self) -> Option<Result<Value, &'static str>> {
        let stored = &self.chosen()?.value;
        let text = self.field.text();
        Some(match stored {
            Value::YesNo(_) => Ok(Value::YesNo(self.flag)),
            Value::Text(_) => {
                let value = Value::Text(text);
                value
                    .check()
                    .map(|()| value)
                    .map_err(|_| tr("A text of the registry is 2048 bytes at most."))
            }
            Value::Number(_) => match Value::parse(&text) {
                Ok(number @ Value::Number(_)) => Ok(number),
                _ => Err(tr("A number is digits only, such as 24.")),
            },
            Value::List(_) => match Value::parse(&text) {
                Ok(list @ Value::List(_)) => Ok(list),
                _ => Err(tr("A list is written in brackets: [one, two, three].")),
            },
        })
    }

    /// Whether the field or the switch differs from the chosen value.
    fn changed(&self) -> bool {
        match self.chosen().map(|entry| &entry.value) {
            Some(Value::YesNo(flag)) => self.flag != *flag,
            Some(value) => self.field.text() != shown(value),
            None => false,
        }
    }

    /// Something else changed the registry: what shows is read again. What
    /// is being typed stays.
    fn look_again(&mut self) {
        let typing = self.changed();
        self.load();
        if !typing {
            self.fill();
        }
    }

    // --- Doing things -------------------------------------------------------------

    fn say(&mut self, words: impl Into<String>) {
        self.said = words.into();
        self.wrong = false;
        self.stale = true;
    }

    fn say_wrong(&mut self, words: impl Into<String>) {
        self.said = words.into();
        self.wrong = true;
        self.stale = true;
    }

    /// Writes the field or the switch to the chosen key.
    fn save(&mut self) {
        let Some(Entry {
            key,
            value: stored,
            stored: is_stored,
        }) = self.chosen().cloned()
        else {
            return;
        };
        let value = match self.draft() {
            Some(Ok(value)) => value,
            Some(Err(words)) => {
                self.say_wrong(words);
                return;
            }
            None => return,
        };
        // A default that is saved as it is becomes a stored value.
        if value == stored && is_stored {
            self.say(tr("Nothing to save: the value is as it was."));
            return;
        }
        match rights::with_administrator(&wish_of(&key), || registry::write(&key, &value)) {
            Ok(_) => {
                self.load();
                self.fill();
                self.say(tf!("Saved to {file}.", file = registry::file_of(&key).unwrap_or_default()));
            }
            Err(Error::Cancelled) => self.say_wrong(tr(NOBODY_ALLOWED)),
            Err(Error::NotAllowed) => {
                self.say_wrong(tr("The registry does not let this program change this value."))
            }
            Err(error) => {
                self.load();
                self.say_wrong(tf!("Not saved: {why}.", why = lang::shown(&error)));
            }
        }
    }

    /// Puts the chosen value back into the field.
    fn cancel(&mut self) {
        self.fill();
        self.said.clear();
        if self.focus == Focus::Cancel {
            self.go_to(Focus::Value);
        }
    }

    /// Whether the chosen value is stored, and can be taken away.
    fn can_delete(&self) -> bool {
        self.chosen().is_some_and(|entry| entry.stored)
    }

    /// Takes the chosen value away, after asking.
    fn delete(&mut self) {
        if !self.can_delete() {
            return;
        }
        let Some(key) = self.chosen().map(|entry| entry.key.clone()) else {
            return;
        };
        let text = if has_default(&key) {
            tf!("Delete {key}? The system goes back to what holds while it is not set.", key = key)
        } else if let Some(common) = registry::system::common(&key) {
            tf!("Delete {key}? What {common} says holds for you again.", key = key, common = common)
        } else {
            tf!("Delete {key}? A program that reads it goes on as if it had never been set.", key = key)
        };
        let mut dialog = Dialog::confirm(tr("Delete value"), &text, &[tr("Delete"), tr("Cancel")]).warning();
        if self.ask(&mut dialog) != 0 {
            return;
        }
        // Without the dialog, should there be a question now.
        self.refresh();
        match rights::with_administrator(&said!("Delete {what}", what = Plain(&key)), || registry::remove(&key)) {
            Ok(_) => {
                self.load();
                self.fill();
                if has_default(&key) {
                    self.say(tf!("Deleted {key}: its default holds again.", key = key));
                } else {
                    self.say(tf!("Deleted {key}.", key = key));
                }
            }
            Err(Error::Cancelled) => self.say_wrong(tr(NOBODY_ALLOWED)),
            Err(error) => self.say_wrong(tf!("Not deleted: {why}.", why = lang::shown(&error))),
        }
    }

    /// Asks for a new value in the current folder, as `name = value`, the
    /// way `reg set` takes one, and stores it.
    fn new_value(&mut self) {
        let folder = self.current_folder();
        let text = tf!(
            "A new value in {folder}, written as name = value. The value is a text, a number, yes or no, or a list in [ ].",
            folder = folder
        );
        let mut dialog = Dialog::prompt(tr("New value"), &text, "", tr("Create"));
        if self.ask(&mut dialog) != 0 {
            return;
        }
        let typed = dialog.value();
        let Some((name, value)) = typed.split_once('=') else {
            self.say_wrong(tr("A new value is written as name = value."));
            return;
        };
        let name = name.trim();
        let key = match key::normalize(&format!("{folder}/{name}")) {
            Ok(key) => key,
            Err(error) => {
                self.say_wrong(tf!("\"{name}\" cannot be a name: {why}.", name = name, why = lang::shown(&error)));
                return;
            }
        };
        if let Err(error) = key::place(&key) {
            self.say_wrong(tf!("{key} cannot be a key: {why}.", key = key, why = lang::shown(&error)));
            return;
        }
        let value = match Value::parse(value) {
            Ok(value) => value,
            Err(error) => {
                self.say_wrong(tf!("The value cannot be kept: {why}.", why = lang::shown(&error)));
                return;
            }
        };
        if self.entries.iter().any(|entry| key::same(&entry.key, &key)) {
            self.say_wrong(tf!("{key} is there already: choose it to change it.", key = key));
            return;
        }
        self.refresh();
        match rights::with_administrator(&wish_of(&key), || registry::write(&key, &value)) {
            Ok(_) => {
                self.search.set_text("");
                self.load();
                if let Some(folder) = self
                    .folders
                    .iter()
                    .position(|known| key::same(known, folder_of(&key)))
                {
                    self.choose_folder(folder);
                }
                if let Some(row) = self
                    .rows
                    .iter()
                    .position(|&entry| key::same(&self.entries[entry].key, &key))
                {
                    self.choose_row(row);
                }
                self.say(tf!("Made {name}.", name = key));
            }
            Err(Error::Cancelled) => self.say_wrong(tr(NOBODY_ALLOWED)),
            Err(error) => self.say_wrong(tf!("Not made: {why}.", why = lang::shown(&error))),
        }
    }

    /// Shows a question in the window until it is answered.
    fn ask(&mut self, dialog: &mut Dialog) -> usize {
        self.arrange();
        let own = self.window.clone();
        let answer = dialog.run(&own, &mut |canvas| self.paint(canvas));
        self.hover = Part::Nothing;
        self.pressed = Part::Nothing;
        self.folder_scroll.release();
        self.row_scroll.release();
        self.stale = true;
        answer
    }

    // --- Layout -------------------------------------------------------------------

    fn delete_rect(&self) -> Rect {
        let width = widgets::button_width(tr("Delete"));
        let height = theme::CONTROL_HEIGHT;
        Rect::new(
            self.size.0 - MARGIN - width,
            (TOOLBAR - height) / 2,
            width,
            height,
        )
    }

    fn new_rect(&self) -> Rect {
        let delete = self.delete_rect();
        let width = widgets::button_width(tr("New value"));
        Rect::new(delete.x - 8 - width, delete.y, width, delete.h)
    }

    fn search_rect(&self) -> Rect {
        let new = self.new_rect();
        let longer = (new.w + self.delete_rect().w - BUTTONS_WIDTH).max(0);
        let width = (SEARCH_WIDTH - longer).min(new.x - 12 - MARGIN - 120).max(80);
        Rect::new(new.x - 12 - width, new.y, width, new.h)
    }

    /// The top and the bottom of the two lists.
    fn lists(&self) -> (i32, i32) {
        let top = TOOLBAR + MARGIN;
        (
            top,
            (self.size.1 - STATUS - EDITOR).max(top + HEADING + ROW + 2),
        )
    }

    fn tree_rect(&self) -> Rect {
        let (top, bottom) = self.lists();
        Rect::new(MARGIN, top, TREE_WIDTH, bottom - top)
    }

    fn table_rect(&self) -> Rect {
        let (top, bottom) = self.lists();
        let left = MARGIN + TREE_WIDTH + 12;
        Rect::new(
            left,
            top,
            (self.size.0 - left - MARGIN).max(80),
            bottom - top,
        )
    }

    /// The part of the table the rows are in.
    fn body_rect(&self) -> Rect {
        let table = self.table_rect();
        Rect::new(
            table.x + 1,
            table.y + 1 + HEADING,
            table.w - 2,
            table.h - 2 - HEADING,
        )
    }

    fn visible_folders(&self) -> usize {
        ((self.tree_rect().h - 2) / ROW).max(1) as usize
    }

    fn visible_rows(&self) -> usize {
        (self.body_rect().h / ROW).max(1) as usize
    }

    fn folder_rect(&self, folder: usize) -> Rect {
        let tree = self.tree_rect();
        let bar = if self.folder_scroll.needed() {
            theme::SCROLLBAR
        } else {
            0
        };
        Rect::new(
            tree.x + 1,
            tree.y + 1 + (folder as i32 - self.folder_top as i32) * ROW,
            tree.w - 2 - bar,
            ROW,
        )
    }

    fn row_rect(&self, row: usize) -> Rect {
        let body = self.body_rect();
        let bar = if self.row_scroll.needed() {
            theme::SCROLLBAR
        } else {
            0
        };
        Rect::new(
            body.x,
            body.y + (row as i32 - self.top as i32) * ROW,
            body.w - bar,
            ROW,
        )
    }

    /// Where the columns of the table begin: the name, the kind, the value.
    fn columns(&self) -> (i32, i32, i32) {
        let body = self.body_rect();
        let kind = body.x + (body.w * 2 / 5).max(120);
        (body.x + 10, kind, kind + kind_width())
    }

    /// The part below the lists, with the chosen value.
    fn editor_rect(&self) -> Rect {
        let top = self.lists().1 + 12;
        Rect::new(
            MARGIN,
            top,
            self.size.0 - 2 * MARGIN,
            (self.size.1 - STATUS - 12 - top).max(40),
        )
    }

    fn save_rect(&self) -> Rect {
        let editor = self.editor_rect();
        let width = widgets::button_width(tr("Save"));
        Rect::new(
            editor.right() - 12 - width,
            editor.y + 32,
            width,
            theme::CONTROL_HEIGHT,
        )
    }

    fn cancel_rect(&self) -> Rect {
        let save = self.save_rect();
        let width = widgets::button_width(tr("Cancel"));
        Rect::new(save.x - 8 - width, save.y, width, save.h)
    }

    /// The field of the chosen value; a value that is yes or no has the
    /// switch at its left end instead.
    fn value_rect(&self) -> Rect {
        let editor = self.editor_rect();
        let cancel = self.cancel_rect();
        Rect::new(
            editor.x + 12,
            cancel.y,
            cancel.x - 12 - (editor.x + 12),
            cancel.h,
        )
    }

    fn switch_rect(&self) -> Rect {
        let value = self.value_rect();
        let (width, height) = widgets::SWITCH_SIZE;
        Rect::new(value.x, value.y + (value.h - height) / 2, width, height)
    }

    fn is_yes_no(&self) -> bool {
        matches!(
            self.chosen().map(|entry| &entry.value),
            Some(Value::YesNo(_))
        )
    }

    fn part_at(&self, x: i32, y: i32) -> Part {
        if self.search_rect().contains(x, y) {
            return Part::Search;
        }
        if self.new_rect().contains(x, y) {
            return Part::NewValue;
        }
        if self.delete_rect().contains(x, y) {
            return Part::Delete;
        }
        if self.folder_scroll.needed() && self.folder_scroll.contains(x, y) {
            return Part::FolderScroll;
        }
        if self.row_scroll.needed() && self.row_scroll.contains(x, y) {
            return Part::RowScroll;
        }
        if self.tree_rect().contains(x, y) {
            let folder = self.folder_top + ((y - self.tree_rect().y - 1).max(0) / ROW) as usize;
            if folder < self.folders.len() && self.folder_rect(folder).contains(x, y) {
                return Part::Folder(folder);
            }
            return Part::Nothing;
        }
        let body = self.body_rect();
        if body.contains(x, y) {
            let row = self.top + ((y - body.y) / ROW) as usize;
            if row < self.rows.len() && self.row_rect(row).contains(x, y) {
                return Part::Row(row);
            }
            return Part::Nothing;
        }
        if self.chosen().is_some() {
            if self.save_rect().contains(x, y) {
                return Part::Save;
            }
            if self.cancel_rect().contains(x, y) {
                return Part::Cancel;
            }
            let value = if self.is_yes_no() {
                self.switch_rect()
            } else {
                self.value_rect()
            };
            if value.contains(x, y) {
                return Part::Value;
            }
        }
        Part::Nothing
    }

    /// Brings the scroll bars and the fields up to date with the size of the
    /// window.
    fn arrange(&mut self) {
        let folders = self.visible_folders();
        self.folder_top = self
            .folder_top
            .min(self.folders.len().saturating_sub(folders));
        let tree = self.tree_rect();
        self.folder_scroll.set(
            Rect::new(
                tree.right() - 1 - theme::SCROLLBAR,
                tree.y + 1,
                theme::SCROLLBAR,
                tree.h - 2,
            ),
            self.folders.len(),
            folders,
            self.folder_top,
        );
        let rows = self.visible_rows();
        self.top = self.top.min(self.rows.len().saturating_sub(rows));
        let body = self.body_rect();
        self.row_scroll.set(
            Rect::new(
                body.right() - theme::SCROLLBAR,
                body.y,
                theme::SCROLLBAR,
                body.h,
            ),
            self.rows.len(),
            rows,
            self.top,
        );
        self.search.place(self.search_rect());
        self.field.place(self.value_rect());
        self.search
            .set_focused(self.focused && self.focus == Focus::Search);
        self.field
            .set_focused(self.focused && self.focus == Focus::Value && !self.is_yes_no());
    }

    /// Moves the list of folders so that the chosen one shows.
    fn show_folder(&mut self) {
        let visible = self.visible_folders();
        if self.folder < self.folder_top {
            self.folder_top = self.folder;
        } else if self.folder >= self.folder_top + visible {
            self.folder_top = self.folder + 1 - visible;
        }
    }

    /// Moves the table so that the chosen row shows.
    fn show_row(&mut self) {
        let visible = self.visible_rows();
        if self.row < self.top {
            self.top = self.row;
        } else if self.row >= self.top + visible {
            self.top = self.row + 1 - visible;
        }
    }

    // --- Painting -----------------------------------------------------------------

    /// The way to the chosen folder, at the left of the bar at the top:
    /// "Registry", then the names of the folders.
    fn paint_way(&self, painter: &mut Painter<'_, '_>) {
        let mut names: Vec<String> = Vec::from([String::from(tr("Registry"))]);
        if self.searching() {
            names.push(String::from(tr("Search")));
        } else if let Some(folder) = self.folders.get(self.folder) {
            names.extend(folder.split(key::SEPARATOR).map(String::from));
        }
        let end = self.search_rect().x - 12;
        let side = icons::SMALL as i32;
        let y = text_y(Rect::new(0, 0, self.size.0, TOOLBAR));
        let mut x = MARGIN;
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                if x + side > end {
                    break;
                }
                painter.icon(
                    Icon::ChevronRight,
                    icons::SMALL,
                    x,
                    (TOOLBAR - side) / 2,
                    theme::TEXT_MUTED,
                );
                x += side + 4;
            }
            let last = index + 1 == names.len();
            let color = if last { theme::TEXT } else { theme::TEXT_MUTED };
            let weight = if last { Weight::Bold } else { Weight::Regular };
            painter.text_fitted(x, y, name, (end - x).max(0), color, weight);
            x += font::text_width(name) + 4;
        }
    }

    fn paint_tree(&self, painter: &mut Painter<'_, '_>) {
        let tree = self.tree_rect();
        let on_list = self.focused && self.focus == Focus::Folders;
        painter.panel(
            tree,
            theme::RADIUS_CONTROL,
            theme::SURFACE,
            if on_list {
                theme::ACCENT_MARK
            } else {
                theme::BORDER
            },
        );
        let side = icons::SMALL as i32;
        for index in
            self.folder_top..(self.folder_top + self.visible_folders()).min(self.folders.len())
        {
            let area = self.folder_rect(index);
            if index == self.folder && !self.searching() {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Part::Folder(index) {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::HOVER);
            }
            let folder = &self.folders[index];
            let x = area.x + 8 + depth_of(folder) * INDENT;
            painter.icon(
                Icon::Folder,
                icons::SMALL,
                x,
                area.y + (area.h - side) / 2,
                theme::TEXT_MUTED,
            );
            let count = self.count_in(index);
            let count_text = if count > 0 {
                count.to_string()
            } else {
                String::new()
            };
            let count_x = area.right() - 8 - font::text_width(&count_text);
            let name_x = x + side + 6;
            let weight = if depth_of(folder) == 0 {
                Weight::Bold
            } else {
                Weight::Regular
            };
            painter.text_fitted(
                name_x,
                text_y(area),
                name_of(folder),
                count_x - 8 - name_x,
                theme::TEXT,
                weight,
            );
            painter.text(count_x, text_y(area), &count_text, theme::TEXT_MUTED);
        }
        if self.folder_scroll.needed() {
            self.folder_scroll
                .paint(painter, self.hover == Part::FolderScroll);
        }
    }

    fn paint_table(&self, painter: &mut Painter<'_, '_>) {
        let table = self.table_rect();
        let on_list = self.focused && self.focus == Focus::Values;
        painter.panel(
            table,
            theme::RADIUS_CONTROL,
            theme::SURFACE,
            if on_list {
                theme::ACCENT_MARK
            } else {
                theme::BORDER
            },
        );
        let heading = Rect::new(table.x + 1, table.y + 1, table.w - 2, HEADING);
        painter.round_corners(
            heading,
            theme::RADIUS_CONTROL - 1,
            theme::CHROME,
            Corners::TOP,
        );
        painter.fill(
            Rect::new(heading.x, heading.bottom() - 1, heading.w, 1),
            theme::DIVIDER,
        );
        let (name_x, kind_x, value_x) = self.columns();
        painter.text(
            name_x,
            text_y(heading),
            if self.searching() { tr("Key") } else { tr("Name") },
            theme::TEXT_MUTED,
        );
        painter.text(kind_x, text_y(heading), tr("Kind"), theme::TEXT_MUTED);
        painter.text(value_x, text_y(heading), tr("Value"), theme::TEXT_MUTED);
        if self.rows.is_empty() {
            let body = self.body_rect();
            let words = if self.searching() {
                tr("No key or value has these words.")
            } else {
                tr("No values in this folder.")
            };
            painter.text_fitted(
                name_x,
                body.y + 10,
                words,
                body.w - 20,
                theme::TEXT_MUTED,
                Weight::Regular,
            );
        }
        for index in self.top..(self.top + self.visible_rows()).min(self.rows.len()) {
            let entry = &self.entries[self.rows[index]];
            let (key, value) = (&entry.key, &entry.value);
            let area = self.row_rect(index);
            if index == self.row {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::SELECTION);
            } else if self.hover == Part::Row(index) {
                painter.round(area.inset(2), theme::RADIUS_CONTROL, theme::HOVER);
            }
            // While words are looked for, the folder follows the name, in
            // grey: the names tell the rows apart, which whole keys cut
            // short at the same place would not.
            let end = kind_x - 10;
            let after = painter.text_fitted(
                name_x,
                text_y(area),
                name_of(key),
                end - name_x,
                theme::TEXT,
                Weight::Regular,
            );
            if self.searching() && after + 8 < end {
                painter.text_fitted(
                    after + 8,
                    text_y(area),
                    folder_of(key),
                    end - after - 8,
                    theme::TEXT_MUTED,
                    Weight::Regular,
                );
            }
            painter.text(kind_x, text_y(area), tr(kind_words(value)), theme::TEXT_MUTED);
            // A default is what the system uses while nothing is stored.
            let (words, color) = if entry.stored {
                (shown(value), theme::TEXT)
            } else {
                (tf!("{value} (default)", value = shown(value)), theme::TEXT_MUTED)
            };
            painter.text_fitted(
                value_x,
                text_y(area),
                &words,
                area.right() - 10 - value_x,
                color,
                Weight::Regular,
            );
        }
        if self.row_scroll.needed() {
            self.row_scroll
                .paint(painter, self.hover == Part::RowScroll);
        }
    }

    fn paint_editor(&self, painter: &mut Painter<'_, '_>) {
        let editor = self.editor_rect();
        painter.round(editor, theme::RADIUS_PANEL, theme::CHROME);
        let touch = |part: Part, focus: Focus| {
            Touch::new(self.hover == part, self.pressed == part)
                .focused(self.focused && self.focus == focus)
        };
        let Some(entry) = self.chosen() else {
            // Red is only what is said to be wrong, and no longer what stands
            // here after it is gone.
            let (words, color) = match (self.said.as_str(), self.wrong) {
                ("", _) => (tr("No value is chosen."), theme::TEXT_MUTED),
                (said, true) => (said, theme::DANGER),
                (said, false) => (said, theme::TEXT_MUTED),
            };
            painter.text_fitted(
                editor.x + 12,
                editor.y + 10,
                words,
                editor.w - 24,
                color,
                Weight::Regular,
            );
            return;
        };
        let (key, value) = (&entry.key, &entry.value);
        let kind = tr(kind_words(value));
        let kind_x = editor.right() - 12 - font::text_width(kind);
        painter.text_fitted(
            editor.x + 12,
            editor.y + 10,
            key,
            kind_x - 12 - (editor.x + 12),
            theme::TEXT,
            Weight::Bold,
        );
        painter.text(kind_x, editor.y + 10, kind, theme::TEXT_MUTED);
        if self.is_yes_no() {
            let switch = self.switch_rect();
            widgets::switch(painter, switch, self.flag, touch(Part::Value, Focus::Value));
            let word = shown(&Value::YesNo(self.flag));
            painter.text(switch.right() + 10, text_y(switch), &word, theme::TEXT);
        } else {
            self.field.paint(painter);
        }
        let changed = self.changed();
        widgets::button(
            painter,
            self.cancel_rect(),
            tr("Cancel"),
            Look::Plain,
            touch(Part::Cancel, Focus::Cancel).disabled(!changed),
        );
        widgets::button(
            painter,
            self.save_rect(),
            tr("Save"),
            Look::Primary,
            touch(Part::Save, Focus::Save),
        );
        let own = self.own_of(key).filter(|_| self.said.is_empty());
        let (words, color) = if let Some(own) = own {
            (tf!("For you your own choice holds: {key}.", key = own), theme::TEXT_MUTED)
        } else if self.said.is_empty() && !entry.stored {
            (
                String::from(tr("Nothing is stored here: the system uses this default. Save stores it.")),
                theme::TEXT_MUTED,
            )
        } else if self.said.is_empty() {
            (hint(key), theme::TEXT_MUTED)
        } else {
            (
                self.said.clone(),
                if self.wrong {
                    theme::DANGER
                } else {
                    theme::TEXT_MUTED
                },
            )
        };
        painter.text_fitted(
            editor.x + 12,
            editor.y + 68,
            &words,
            editor.w - 24,
            color,
            Weight::Regular,
        );
    }

    fn paint(&self, canvas: &mut Canvas<'_>) {
        canvas.clear(theme::SURFACE.to_native());
        let mut painter = Painter::new(canvas);
        let (width, height) = self.size;

        // The bar at the top.
        painter.fill(Rect::new(0, TOOLBAR - 1, width, 1), theme::DIVIDER);
        self.paint_way(&mut painter);
        self.search.paint(&mut painter);
        let touch = |part: Part, focus: Focus| {
            Touch::new(self.hover == part, self.pressed == part)
                .focused(self.focused && self.focus == focus)
        };
        widgets::button(
            &mut painter,
            self.new_rect(),
            tr("New value"),
            Look::Plain,
            touch(Part::NewValue, Focus::NewValue),
        );
        widgets::button(
            &mut painter,
            self.delete_rect(),
            tr("Delete"),
            Look::Plain,
            touch(Part::Delete, Focus::Delete).disabled(!self.can_delete()),
        );

        self.paint_tree(&mut painter);
        self.paint_table(&mut painter);
        self.paint_editor(&mut painter);

        // The line at the bottom: how many values show, and where they are
        // kept.
        let status = Rect::new(0, height - STATUS, width, STATUS);
        painter.fill(status, theme::CHROME);
        painter.fill(Rect::new(0, status.y, width, 1), theme::DIVIDER);
        let count = self.rows.len();
        let folder = self.folders.get(self.folder).map_or("", String::as_str);
        let words = self.search.text();
        let left = match (self.searching(), count) {
            (true, 1) => tf!("1 value found for \"{words}\"", words = words.trim()),
            (true, count) => tf!("{count} values found for \"{words}\"", count = count, words = words.trim()),
            (false, 1) => tf!("1 value in {folder}", folder = folder),
            (false, count) => tf!("{count} values in {folder}", count = count, folder = folder),
        };
        let file = match (self.searching(), self.chosen()) {
            (true, Some(entry)) => registry::file_of(&entry.key).unwrap_or_default(),
            (true, None) => String::new(),
            (false, _) => file_of_folder(folder),
        };
        let file_x = width - MARGIN - font::text_width(&file);
        painter.text_fitted(
            MARGIN,
            text_y(status),
            &left,
            file_x - 16 - MARGIN,
            theme::TEXT_MUTED,
            Weight::Regular,
        );
        painter.text(file_x, text_y(status), &file, theme::TEXT_MUTED);
    }

    /// Looks whether the user has chosen another language, and says in it what
    /// the window keeps. Everything else is said anew whenever it is drawn.
    fn follow_language(&mut self) {
        let language = appearance::look().language;
        if language != self.language {
            self.language = language;
            self.search.set_hint(tr(SEARCH));
            // It was said in the other language, about something that is done.
            self.said.clear();
        }
    }

    /// Draws the window again if something changed.
    fn refresh(&mut self) {
        if !self.stale {
            return;
        }
        self.stale = false;
        self.follow_language();
        if !self.stops().contains(&self.focus) {
            self.focus = Focus::Folders;
        }
        self.arrange();
        self.window.draw(|canvas| {
            self.paint(canvas);
            canvas.bounds()
        });
        if env::is_test() {
            let view = if self.searching() {
                format!(
                    "search \"{}\": {} found",
                    self.search.text().trim(),
                    self.rows.len()
                )
            } else {
                format!(
                    "{}: {}",
                    self.folders.get(self.folder).map_or("", String::as_str),
                    values_words(self.rows.len())
                )
            };
            let chosen = match self.chosen() {
                Some(entry) => format!(
                    "chosen {} = {} ({}{})",
                    entry.key,
                    shown(&entry.value),
                    kind_words(&entry.value),
                    if entry.stored { "" } else { ", default" }
                ),
                None => String::from("nothing chosen"),
            };
            let said = match (self.said.is_empty(), self.wrong) {
                (true, _) => String::new(),
                (false, true) => format!("wrong: {}; ", self.said),
                (false, false) => format!("said: {}; ", self.said),
            };
            let holding = match (self.focus, self.is_yes_no()) {
                (Focus::Value, true) => {
                    format!(" switched to {}", if self.flag { "yes" } else { "no" })
                }
                (Focus::Value, false) => format!(" holding \"{}\"", self.field.text()),
                (Focus::Search, _) => format!(" holding \"{}\"", self.search.text()),
                _ => String::new(),
            };
            let told = format!(
                "{view}; {chosen}; {said}keyboard on {:?}{holding}",
                self.focus
            );
            if told != self.told {
                test_line!("regedit", "{told}");
                self.told = told;
            }
        }
    }

    // --- Keyboard and mouse ---------------------------------------------------------

    /// Where Tab goes, from the top down and from the left.
    fn stops(&self) -> Vec<Focus> {
        let mut stops = Vec::from([Focus::Search, Focus::NewValue]);
        if self.can_delete() {
            stops.push(Focus::Delete);
        }
        stops.push(Focus::Folders);
        if !self.rows.is_empty() {
            stops.push(Focus::Values);
        }
        if self.chosen().is_some() {
            stops.push(Focus::Value);
            if self.changed() {
                stops.push(Focus::Cancel);
            }
            stops.push(Focus::Save);
        }
        stops
    }

    fn step_focus(&mut self, forward: bool) {
        let stops = self.stops();
        let at = stops
            .iter()
            .position(|stop| *stop == self.focus)
            .unwrap_or(0);
        let next = if forward {
            (at + 1) % stops.len()
        } else {
            (at + stops.len() - 1) % stops.len()
        };
        self.go_to(stops[next]);
    }

    fn go_to(&mut self, focus: Focus) {
        if focus == Focus::Value && focus != self.focus && !self.is_yes_no() {
            self.field.select_all();
        }
        if focus == Focus::Search && focus != self.focus {
            self.search.select_all();
        }
        self.focus = focus;
        self.stale = true;
    }

    /// A key that moves in a list of `count` rows, from `at`, with
    /// `page` rows showing: where it leads.
    fn moved(key: Key, at: usize, count: usize, page: usize) -> Option<usize> {
        let last = count.saturating_sub(1);
        Some(match key {
            Key::Up => at.saturating_sub(1),
            Key::Down => (at + 1).min(last),
            Key::PageUp => at.saturating_sub(page),
            Key::PageDown => (at + page).min(last),
            Key::Home => 0,
            Key::End => last,
            _ => return None,
        })
    }

    fn key(&mut self, key: KeyEvent) {
        let activate = matches!(key.key, Key::Enter | Key::Character(' '));
        if key.key == Key::Tab {
            self.step_focus(!key.modifiers.shift);
            return;
        }
        if key.is_ctrl('f') {
            self.go_to(Focus::Search);
            return;
        }
        match self.focus {
            Focus::Search => match key.key {
                Key::Escape => {
                    self.search.set_text("");
                    self.list_rows();
                    self.choose_row(0);
                }
                Key::Enter | Key::Down if !self.rows.is_empty() => self.go_to(Focus::Values),
                _ => {
                    if self.search.key(&key) == Edited::Text {
                        self.list_rows();
                        self.top = 0;
                        self.row = usize::MAX;
                        self.choose_row(0);
                    }
                    self.stale = true;
                }
            },
            Focus::Folders => {
                if let Some(folder) = Self::moved(
                    key.key,
                    self.folder,
                    self.folders.len(),
                    self.visible_folders(),
                ) {
                    if self.searching() {
                        self.search.set_text("");
                    }
                    self.choose_folder(folder);
                } else if matches!(key.key, Key::Right | Key::Enter) && !self.rows.is_empty() {
                    self.go_to(Focus::Values);
                }
            }
            Focus::Values => {
                if let Some(row) =
                    Self::moved(key.key, self.row, self.rows.len(), self.visible_rows())
                {
                    self.choose_row(row);
                } else {
                    match key.key {
                        Key::Left if !self.searching() => self.go_to(Focus::Folders),
                        Key::Enter if self.chosen().is_some() => self.go_to(Focus::Value),
                        Key::Delete => self.delete(),
                        _ => {}
                    }
                }
            }
            Focus::Value if self.is_yes_no() => match key.key {
                Key::Character(' ') => {
                    self.flag = !self.flag;
                    self.said.clear();
                    self.stale = true;
                }
                Key::Enter => self.save(),
                Key::Escape => self.cancel(),
                _ => {}
            },
            Focus::Value => match key.key {
                Key::Enter => self.save(),
                Key::Escape => self.cancel(),
                _ => {
                    if self.field.key(&key) == Edited::Text {
                        self.said.clear();
                    }
                    self.stale = true;
                }
            },
            Focus::NewValue if activate => self.new_value(),
            Focus::Delete if activate => self.delete(),
            Focus::Cancel if activate => self.cancel(),
            Focus::Save if activate => self.save(),
            Focus::NewValue | Focus::Delete | Focus::Cancel | Focus::Save => {}
        }
        self.stale = true;
    }

    fn mouse_down(&mut self, x: i32, y: i32, clicks: u8, shift: bool) {
        let part = self.part_at(x, y);
        self.pressed = part;
        self.stale = true;
        match part {
            Part::Folder(folder) => {
                self.go_to(Focus::Folders);
                if self.searching() {
                    self.search.set_text("");
                }
                self.choose_folder(folder);
            }
            Part::Row(row) => {
                self.go_to(Focus::Values);
                self.choose_row(row);
                if clicks == 2 {
                    self.go_to(Focus::Value);
                }
            }
            Part::FolderScroll => {
                if let Some(top) = self.folder_scroll.press(x, y) {
                    self.folder_top = top;
                }
            }
            Part::RowScroll => {
                if let Some(top) = self.row_scroll.press(x, y) {
                    self.top = top;
                }
            }
            Part::Search => {
                self.focus = Focus::Search;
                self.search.set_focused(true);
                self.search.press(x, clicks, shift);
            }
            Part::Value if self.is_yes_no() => {
                self.focus = Focus::Value;
                self.flag = !self.flag;
                self.said.clear();
            }
            Part::Value => {
                self.focus = Focus::Value;
                self.field.set_focused(true);
                self.field.press(x, clicks, shift);
            }
            Part::NewValue => self.focus = Focus::NewValue,
            Part::Delete if self.can_delete() => self.focus = Focus::Delete,
            Part::Cancel if self.changed() => self.focus = Focus::Cancel,
            Part::Save => self.focus = Focus::Save,
            Part::Delete | Part::Cancel | Part::Nothing => {}
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        if self.folder_scroll.dragging() {
            if let Some(top) = self.folder_scroll.drag(x, y) {
                self.folder_top = top;
                self.stale = true;
            }
            return;
        }
        if self.row_scroll.dragging() {
            if let Some(top) = self.row_scroll.drag(x, y) {
                self.top = top;
                self.stale = true;
            }
            return;
        }
        if self.search.is_selecting() {
            self.search.drag(x);
            self.stale = true;
            return;
        }
        if self.field.is_selecting() {
            self.field.drag(x);
            self.stale = true;
            return;
        }
        let part = self.part_at(x, y);
        if part != self.hover {
            self.hover = part;
            self.stale = true;
        }
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        let pressed = core::mem::replace(&mut self.pressed, Part::Nothing);
        self.folder_scroll.release();
        self.row_scroll.release();
        self.search.release();
        self.field.release();
        self.stale = true;
        match (pressed, self.part_at(x, y)) {
            (Part::NewValue, Part::NewValue) => self.new_value(),
            (Part::Delete, Part::Delete) => self.delete(),
            (Part::Cancel, Part::Cancel) => self.cancel(),
            (Part::Save, Part::Save) => self.save(),
            _ => {}
        }
    }

    fn wheel(&mut self, x: i32, y: i32, delta: i32) {
        let notches = delta as isize * WHEEL_ROWS;
        if self.tree_rect().contains(x, y) {
            let last = self.folders.len().saturating_sub(self.visible_folders());
            self.folder_top = self.folder_top.saturating_add_signed(notches).min(last);
        } else if self.table_rect().contains(x, y) {
            let last = self.rows.len().saturating_sub(self.visible_rows());
            self.top = self.top.saturating_add_signed(notches).min(last);
        }
        self.stale = true;
    }

    fn handle(&mut self, event: WindowEvent) -> Flow {
        match event {
            WindowEvent::Close | WindowEvent::CloseRequest => return Flow::End,
            WindowEvent::Resized => {
                let (width, height) = self.window.size();
                self.size = (width as i32, height as i32);
                self.stale = true;
            }
            WindowEvent::Focus(focused) => {
                self.focused = focused;
                self.stale = true;
            }
            WindowEvent::Key(key) if key.pressed => self.key(key),
            WindowEvent::Key(_) => {}
            WindowEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                clicks,
                modifiers,
            } => self.mouse_down(x, y, clicks, modifiers.shift),
            WindowEvent::MouseDown { .. } => {}
            WindowEvent::MouseMove { x, y } => self.mouse_move(x, y),
            WindowEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            } => self.mouse_up(x, y),
            WindowEvent::MouseUp { .. } => {}
            WindowEvent::MouseLeave => {
                if self.hover != Part::Nothing {
                    self.hover = Part::Nothing;
                    self.stale = true;
                }
            }
            WindowEvent::Wheel { x, y, delta } => self.wheel(x, y, delta),
            // Nothing that is carried is taken here: the system shows that
            // by itself, as long as the window says nothing else.
            WindowEvent::DragOver { .. }
            | WindowEvent::DragLeave
            | WindowEvent::Drop { .. }
            | WindowEvent::DragEnd { .. } => {}
            WindowEvent::Menu(_) => {}
            // Asked for again: the window came to the front, and there is
            // nothing it could be asked to open.
            WindowEvent::Again => {}
            // The window has asked already how things are to look, and says
            // `Resized` in its place.
            WindowEvent::Appearance => {}
            // No thread of this program posts anything.
            WindowEvent::Posted(_) => {}
            // The keys for music are for a program that plays something.
            WindowEvent::Media(_) => {}
        }
        Flow::Go
    }
}

/// The program: shows the window and lets the user work in it until it is
/// closed. Twice a second it looks whether the registry changed.
fn run(window: Rc<Window>) {
    let mut editor = Editor::new(window);
    let mut next = time::uptime_ms() + LOOK_MS;
    loop {
        editor.refresh();
        let now = time::uptime_ms();
        if now >= next {
            if let Some(watch) = &mut editor.watch
                && watch.wait(0) == Ok(true)
            {
                editor.look_again();
            }
            next = now + LOOK_MS;
            continue;
        }
        let Some(mut event) = editor.window.next_event_timeout(next - now) else {
            continue;
        };
        // Everything that has piled up, before the window is drawn again.
        loop {
            if editor.handle(event) == Flow::End {
                return;
            }
            match editor.window.poll_event() {
                Some(next) => event = next,
                None => break,
            }
        }
    }
}

/// Where the program begins: with its window.
fn main() -> i32 {
    let Some(window) = Window::open() else {
        println!(
            "{}",
            tr(
                "The Registry Editor shows itself in a window, and the system has given it none. \"reg\" at the prompt does the same."
            )
        );
        return 1;
    };
    run(window);
    0
}
